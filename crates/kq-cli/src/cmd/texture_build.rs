use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{ensure, Context, Result};
use kq_edit::{texture_convert, write_to_file};
use odyssey_formats::txi::TxiFile;
use serde_json::json;

use super::texture_convert::Compression;
use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct FlipbookArgs {
    /// DDS frames with complete mip chains, or TGA frames with --compression, in playback order.
    #[arg(required_unless_present = "sheet", value_name = "FRAME")]
    frames: Vec<PathBuf>,

    /// Read frames from a TGA sheet, starting at the top left.
    #[arg(long, conflicts_with_all = ["frames", "trim_mip_tail"])]
    sheet: Option<PathBuf>,

    /// Compress TGA frames as BC1 or BC3 (sheet default: BC3).
    #[arg(long, value_enum)]
    compression: Option<Compression>,

    /// Number of frame columns in the animation grid.
    #[arg(long)]
    columns: u16,

    /// Number of frame rows in the animation grid.
    #[arg(long)]
    rows: u16,

    /// Frames per second.
    #[arg(long)]
    fps: f32,

    /// Omit DDS tail mips that Odyssey cannot store in rectangular frames.
    #[arg(long, conflicts_with = "compression")]
    trim_mip_tail: bool,

    #[command(flatten)]
    build: BuildOptions,
}

#[derive(clap::Args)]
pub struct CubemapArgs {
    /// Six compressed DDS faces, or six TGA faces with --compression, in Odyssey file order.
    #[arg(required_unless_present = "sheet", num_args = 6, value_name = "FACE")]
    faces: Vec<PathBuf>,

    /// Read six square TGA faces in a single horizontal or vertical strip.
    #[arg(long, conflicts_with = "faces")]
    sheet: Option<PathBuf>,

    /// Encode TGA faces as BC1 or BC3 and generate their mip chains (sheet default: BC3).
    #[arg(long, value_enum)]
    compression: Option<Compression>,

    #[command(flatten)]
    build: BuildOptions,
}

#[derive(clap::Args)]
struct BuildOptions {
    /// Override the shared alpha-test value.
    #[arg(long, allow_negative_numbers = true)]
    alpha_test: Option<f32>,

    /// Optional TXI sidecar for other texture settings.
    #[arg(long)]
    txi: Option<PathBuf>,

    /// Destination TPC file.
    #[arg(short = 'o', long)]
    output: PathBuf,

    /// Preview without writing.
    #[arg(long)]
    dry_run: bool,

    /// Skip backing up an existing destination.
    #[arg(long)]
    no_backup: bool,
}

pub fn flipbook(ctx: &Ctx, args: FlipbookArgs) -> Result<i32> {
    args.build.validate_output()?;
    ensure!(
        args.columns > 0 && args.rows > 0,
        "grid dimensions must be positive"
    );
    let frame_count = usize::from(args.columns) * usize::from(args.rows);
    ensure!(
        args.fps.is_finite() && args.fps > 0.0,
        "frame rate must be finite and positive"
    );
    let txi = args.build.txi_with(&[
        ("proceduretype", "cycle".to_owned()),
        ("numx", args.columns.to_string()),
        ("numy", args.rows.to_string()),
        ("fps", args.fps.to_string()),
    ])?;
    let (flipbook, omitted_mip_levels) = if let Some(path) = &args.sheet {
        let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let mut flipbook = texture_convert::flipbook_from_tga_sheet(
            &bytes,
            args.columns,
            args.rows,
            args.compression.unwrap_or(Compression::Bc3).into(),
            txi,
        )
        .with_context(|| format!("encoding TGA sheet {}", path.display()))?;
        if let Some(alpha_test) = args.build.alpha_test {
            flipbook.alpha_test = alpha_test;
        }
        (flipbook, 0)
    } else {
        flipbook_from_files(&args, txi, frame_count)?
    };
    let mip_count =
        texture_convert::Flipbook::frame_mip_count(flipbook.frame_width, flipbook.frame_height);
    let bytes = flipbook
        .to_bytes()
        .context("encoding flipbook; every frame must contain a complete native mip chain")?;
    let mut label = format!("{frame_count} frames at {} fps", args.fps);
    let mut details = json!({
        "frames": frame_count,
        "frame_grid": { "columns": args.columns, "rows": args.rows, "frames_per_second": args.fps },
        "mip_levels": mip_count,
    });
    if args.trim_mip_tail {
        details["omitted_mip_levels"] = json!(omitted_mip_levels);
    }
    if omitted_mip_levels > 0 {
        label.push_str(&format!(" (omitting {omitted_mip_levels} DDS tail levels)"));
    }
    args.build.report(ctx, &bytes, &label, details)
}

fn flipbook_from_files(
    args: &FlipbookArgs,
    txi: Vec<u8>,
    frame_count: usize,
) -> Result<(texture_convert::Flipbook, usize)> {
    let format = if args.compression.is_some() {
        "TGA"
    } else {
        "DDS"
    };
    ensure!(
        args.frames.len() == frame_count,
        "expected {frame_count} {format} frames for a {} by {} grid, got {}",
        args.columns,
        args.rows,
        args.frames.len()
    );
    let mut images = load_images(&args.frames, args.build.alpha_test, |path| {
        if let Some(compression) = args.compression {
            load_tga(path, |bytes| {
                texture_convert::compress_flipbook_frame(bytes, compression.into())
            })
        } else {
            load_dds(path)
        }
    })?;
    let mip_count = texture_convert::Flipbook::frame_mip_count(images.width, images.height);
    let mut omitted_mip_levels = 0;
    for (path, levels) in args.frames.iter().zip(&mut images.levels) {
        let count = levels.len();
        ensure!(
            count >= mip_count,
            "{} has {count} mip levels but requires {mip_count} for a native flipbook",
            path.display()
        );
        ensure!(
            count == mip_count || args.trim_mip_tail,
            "{} has {count} mip levels but Odyssey stores {mip_count} per frame; use --trim-mip-tail to omit the extra levels",
            path.display()
        );
        omitted_mip_levels += count - mip_count;
        levels.truncate(mip_count);
    }
    let mut flipbook = texture_convert::Flipbook::new(
        images.width,
        images.height,
        images.format,
        images.levels,
        txi,
    );
    flipbook.alpha_test = images.alpha_test;
    Ok((flipbook, omitted_mip_levels))
}

pub fn cubemap(ctx: &Ctx, args: CubemapArgs) -> Result<i32> {
    args.build.validate_output()?;
    let mut cubemap = if let Some(path) = &args.sheet {
        let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let mut cubemap = texture_convert::cubemap_from_tga_strip(
            &bytes,
            args.compression.unwrap_or(Compression::Bc3).into(),
        )
        .with_context(|| format!("encoding TGA strip {}", path.display()))?;
        if let Some(alpha_test) = args.build.alpha_test {
            cubemap.alpha_test = alpha_test;
        }
        cubemap
    } else {
        cubemap_from_faces(&args)?
    };
    cubemap.txi = args.build.txi_with(&[("cube", "1".to_owned())])?;
    let bytes = cubemap
        .to_bytes()
        .context("encoding cubemap; all face mip chains must match")?;
    args.build.report(
        ctx,
        &bytes,
        "six cubemap faces",
        json!({
            "faces": 6, "side": cubemap.side, "mip_levels": cubemap.faces[0].len(),
        }),
    )
}

fn cubemap_from_faces(args: &CubemapArgs) -> Result<texture_convert::Cubemap> {
    let images = load_images(&args.faces, args.build.alpha_test, |path| {
        if let Some(compression) = args.compression {
            load_tga(path, |bytes| {
                texture_convert::compress_tga(bytes, compression.into(), true)
            })
        } else {
            load_dds(path)
        }
    })?;
    ensure!(
        images.width == images.height,
        "cubemap faces must be square"
    );
    let faces = images
        .levels
        .try_into()
        .map_err(|_| anyhow::anyhow!("supply exactly six cubemap faces"))?;
    let mut cubemap = texture_convert::Cubemap::new(images.width, images.format, faces);
    cubemap.alpha_test = images.alpha_test;
    Ok(cubemap)
}

struct Images {
    width: u16,
    height: u16,
    format: texture_convert::PixelFormat,
    alpha_test: f32,
    levels: Vec<Vec<Vec<u8>>>,
}

fn load_images(
    paths: &[PathBuf],
    override_alpha: Option<f32>,
    load: impl Fn(&Path) -> Result<texture_convert::Texture>,
) -> Result<Images> {
    let mut inputs = paths.iter();
    let first = load(inputs.next().context("supply at least one image")?)?;
    let (width, height, format) = (first.width, first.height, first.format);
    let alpha_test = override_alpha.unwrap_or(first.alpha_test);
    let mut frames = Vec::with_capacity(paths.len());
    frames.push(first.levels);
    for path in inputs {
        let frame = load(path)?;
        ensure!(
            (frame.width, frame.height, frame.format) == (width, height, format),
            "{} does not match the first image's size and compression",
            path.display()
        );
        ensure!(
            override_alpha.is_some() || frame.alpha_test.to_bits() == alpha_test.to_bits(),
            "{} has a different alpha-test value; supply --alpha-test to choose one value",
            path.display()
        );
        frames.push(frame.levels);
    }

    Ok(Images {
        width,
        height,
        format,
        alpha_test,
        levels: frames,
    })
}

fn load_tga(
    path: &Path,
    compress: impl FnOnce(&[u8]) -> Result<texture_convert::Texture>,
) -> Result<texture_convert::Texture> {
    let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    compress(&bytes).with_context(|| format!("compressing TGA image {}", path.display()))
}

fn load_dds(path: &Path) -> Result<texture_convert::Texture> {
    let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let (frame, trailing) = texture_convert::from_dds(&bytes)
        .with_context(|| format!("reading compressed DDS image {}", path.display()))?;
    ensure!(
        trailing.is_empty(),
        "{} has trailing data that cannot be stored in a TPC image",
        path.display()
    );
    Ok(frame)
}

impl BuildOptions {
    fn validate_output(&self) -> Result<()> {
        ensure!(
            self.output
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("tpc")),
            "texture output must have a .tpc extension"
        );
        Ok(())
    }

    fn report(
        &self,
        ctx: &Ctx,
        bytes: &[u8],
        label: &str,
        mut details: serde_json::Value,
    ) -> Result<i32> {
        let backup = if self.dry_run {
            None
        } else {
            write_to_file(&self.output, bytes, self.no_backup)?.backup
        };
        if ctx.out.text {
            let action = if self.dry_run { "Would write" } else { "Wrote" };
            println!("{action} {label} to {}", self.output.display());
            if let Some(backup) = backup {
                println!("Backup at {}", backup.display());
            }
        } else {
            details["output"] = json!(self.output);
            details["backup"] = json!(backup);
            details["dry_run"] = json!(self.dry_run);
            details["bytes"] = json!(bytes.len());
            ctx.out.json_value(&details)?;
        }
        Ok(exit::OK)
    }

    fn txi_with(&self, settings: &[(&str, String)]) -> Result<Vec<u8>> {
        let source = self
            .txi
            .as_ref()
            .map(|path| fs::read(path).with_context(|| format!("reading {}", path.display())))
            .transpose()?
            .unwrap_or_default();
        let len = source
            .iter()
            .rposition(|&byte| byte != 0)
            .map_or(0, |pos| pos + 1);
        let mut txi = TxiFile::parse(&source[..len])?;
        for (key, value) in settings {
            txi.set_scalar(key, value)?;
        }
        let mut bytes = txi.to_bytes();
        bytes.extend_from_slice(&source[len..]);
        Ok(bytes)
    }
}
