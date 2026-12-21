use std::fs;
use std::path::PathBuf;

use anyhow::{ensure, Context, Result};
use kq_edit::{texture_convert, write_to_file};
use kq_format::ResType;

use crate::{container, exit, parse_ref, read, Ctx};

#[derive(Clone, Copy, clap::ValueEnum)]
enum OutputFormat {
    Tga,
    Tpc,
    Dds,
    BiowareDds,
    Txi,
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub(super) enum Compression {
    Bc1,
    Bc3,
}

impl From<Compression> for texture_convert::BlockCompression {
    fn from(compression: Compression) -> Self {
        match compression {
            Compression::Bc1 => Self::Bc1,
            Compression::Bc3 => Self::Bc3,
        }
    }
}

#[derive(clap::Args)]
pub struct Args {
    /// A TGA, TPC or DDS file path or indexed texture resource.
    input: PathBuf,

    /// Read the indexed texture from this container.
    #[arg(long)]
    from: Option<String>,

    /// Output format. TXI extracts metadata from a native TPC.
    #[arg(long, value_enum)]
    to: OutputFormat,

    /// Output file path.
    #[arg(short = 'o', long)]
    output: PathBuf,

    /// Embed a TXI sidecar in a 2D TPC output.
    #[arg(long)]
    txi: Option<PathBuf>,

    /// Compress a TGA source for TPC or DDS output.
    #[arg(long, value_enum, conflicts_with_all = ["face", "frame", "sheet", "cube_strip", "level"])]
    compression: Option<Compression>,

    /// Generate every level through 1×1 from the TGA source.
    #[arg(long, requires = "compression")]
    mipmaps: bool,

    /// Export one TPC cubemap face in native file order (0 through 5).
    #[arg(long)]
    face: Option<usize>,

    /// Export one TPC flipbook frame, numbered from zero in file order.
    #[arg(long, conflicts_with = "face")]
    frame: Option<usize>,

    /// Export every flipbook frame as a top-origin TGA sheet.
    #[arg(long, conflicts_with_all = ["frame", "face"])]
    sheet: bool,

    /// Export every cubemap face as a native-order vertical TGA strip.
    #[arg(long, conflicts_with_all = ["face", "frame", "sheet"])]
    cube_strip: bool,

    /// Recover a missing fps value from the legacy TXI spelling fp.
    #[arg(long)]
    compatible: bool,

    /// Source mip level to export as TGA, numbered from zero.
    #[arg(long)]
    level: Option<usize>,

    /// Preview the conversion without writing.
    #[arg(long)]
    dry_run: bool,

    /// Skip backing up existing output.
    #[arg(long)]
    no_backup: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    ensure!(
        args.txi.is_none() || matches!(args.to, OutputFormat::Tpc),
        "--txi requires a TPC destination"
    );
    ensure!(
        !args.compatible || args.frame.is_some() || args.sheet,
        "--compatible applies only to flipbook frame and sheet exports"
    );
    let (input, is_dds) = load(ctx, &args)?;
    let microsoft_dds = input.starts_with(b"DDS ");
    if matches!(args.to, OutputFormat::Txi) {
        ensure!(
            !is_dds
                && !microsoft_dds
                && args.compression.is_none()
                && args.face.is_none()
                && args.frame.is_none()
                && !args.sheet
                && !args.cube_strip
                && args.level.is_none(),
            "TXI export requires a native TPC without a face, frame, sheet, strip, or mip selection"
        );
        let (bytes, mip_levels) = texture_convert::embedded_txi(&input)?;
        ensure!(!bytes.is_empty(), "the source TPC has no embedded TXI");
        let info = ConversionInfo {
            level: None,
            mip_levels,
            txi_bytes: bytes.len(),
            embedded_txi_bytes: None,
            frame_grid: None,
        };
        return write_conversion(ctx, args, bytes, info);
    }
    if args.sheet {
        ensure!(
            !is_dds && !microsoft_dds && matches!(args.to, OutputFormat::Tga),
            "--sheet requires a native TPC flipbook source and a TGA destination"
        );
        let texture = read_flipbook(&input, args.compatible)?;
        let level = args.level.unwrap_or(0);
        let bytes = texture_convert::flipbook_sheet_to_tga(&texture, level)?;
        let info = ConversionInfo {
            level: Some(level),
            mip_levels: texture.frames[0].len(),
            txi_bytes: texture.txi.len(),
            embedded_txi_bytes: None,
            frame_grid: Some(texture.grid()?),
        };
        return write_conversion(ctx, args, bytes, info);
    }
    if args.cube_strip {
        ensure!(
            !is_dds && !microsoft_dds && matches!(args.to, OutputFormat::Tga),
            "--cube-strip requires a native TPC cubemap source and a TGA destination"
        );
        let texture = texture_convert::Cubemap::parse(&input)?;
        let level = args.level.unwrap_or(0);
        let bytes = texture_convert::cubemap_strip_to_tga(&texture, level)?;
        let info = ConversionInfo {
            level: Some(level),
            mip_levels: texture.faces[0].len(),
            txi_bytes: texture.txi.len(),
            embedded_txi_bytes: None,
            frame_grid: None,
        };
        return write_conversion(ctx, args, bytes, info);
    }
    let mut frame_grid = None;
    let (mut texture, trailing, dx10) = if let Some(compression) = args.compression {
        ensure!(
            !is_dds && !microsoft_dds && !matches!(args.to, OutputFormat::Tga),
            "--compression requires a TGA source and a TPC or DDS destination"
        );
        (
            texture_convert::compress_tga(&input, compression.into(), args.mipmaps)?,
            &[][..],
            None,
        )
    } else if args.face.is_some() || args.frame.is_some() {
        ensure!(
            !is_dds && !microsoft_dds && !matches!(args.to, OutputFormat::Tpc),
            "--face and --frame require a native TPC source and a TGA or DDS destination"
        );
        let (width, height, format, alpha_test, txi, levels) = if let Some(frame) = args.frame {
            let texture = read_flipbook(&input, args.compatible)?;
            let grid = texture.grid()?;
            let count = texture.frames.len();
            let levels = texture.frames.into_iter().nth(frame).with_context(|| {
                format!("flipbook frame {frame} is outside the {count}-frame animation")
            })?;
            frame_grid = Some(grid);
            (
                texture.frame_width,
                texture.frame_height,
                texture.format,
                texture.alpha_test,
                texture.txi,
                levels,
            )
        } else {
            let face = args.face.context("select a cubemap face")?;
            let texture = texture_convert::Cubemap::parse(&input)?;
            let levels = texture
                .faces
                .into_iter()
                .nth(face)
                .context("cubemap face must be between 0 and 5")?;
            (
                texture.side,
                texture.side,
                texture.format,
                texture.alpha_test,
                texture.txi,
                levels,
            )
        };
        let mut texture = texture_convert::Texture::new(width, height, format, Vec::new());
        texture.levels = levels;
        texture.alpha_test = alpha_test;
        texture.txi = txi;
        (texture, &[][..], None)
    } else if is_dds || microsoft_dds {
        let source = texture_convert::read_dds(&input)?;
        if !matches!(args.to, OutputFormat::Dds) {
            source.check_alpha_for_conversion()?;
        }
        (source.texture, source.trailing, source.dx10)
    } else if matches!(args.to, OutputFormat::Tpc) {
        (texture_convert::from_tga(&input)?, &[][..], None)
    } else {
        (texture_convert::Texture::parse(&input)?, &[][..], None)
    };

    let level = if matches!(args.to, OutputFormat::Tga) {
        Some(args.level.unwrap_or(0))
    } else {
        ensure!(
            args.level.is_none(),
            "--level applies only when exporting to TGA"
        );
        None
    };
    let source_txi_bytes = texture.txi.len();
    let embedded_txi_bytes = if let Some(path) = &args.txi {
        texture.txi =
            fs::read(path).with_context(|| format!("cannot read TXI {}", path.display()))?;
        Some(texture.txi.len())
    } else {
        None
    };
    let bytes = match args.to {
        OutputFormat::Tga => {
            // Standard DDS rows start at the top. TPC and compact DDS use the
            // existing Odyssey bottom-origin projection.
            texture_convert::to_tga_with_origin(&texture, level.unwrap_or(0), microsoft_dds)?
        }
        OutputFormat::Tpc => {
            ensure!(
                trailing.is_empty(),
                "TPC cannot retain the source's opaque DDS suffix"
            );
            texture.to_bytes()?
        }
        OutputFormat::Dds => texture_convert::to_dds(&texture, trailing, dx10)?,
        OutputFormat::BiowareDds => texture_convert::to_bioware_dds(&texture, trailing)?,
        OutputFormat::Txi => unreachable!("TXI export handled before reading pixels"),
    };
    let info = ConversionInfo {
        level,
        mip_levels: texture.levels.len(),
        txi_bytes: source_txi_bytes,
        embedded_txi_bytes,
        frame_grid,
    };
    write_conversion(ctx, args, bytes, info)
}

fn read_flipbook(input: &[u8], compatible: bool) -> Result<texture_convert::Flipbook> {
    Ok(if compatible {
        texture_convert::Flipbook::parse_compatible(input)?
    } else {
        texture_convert::Flipbook::parse(input)?
    })
}

struct ConversionInfo {
    level: Option<usize>,
    mip_levels: usize,
    txi_bytes: usize,
    embedded_txi_bytes: Option<usize>,
    frame_grid: Option<texture_convert::FrameGrid>,
}

fn write_conversion(ctx: &Ctx, args: Args, bytes: Vec<u8>, info: ConversionInfo) -> Result<i32> {
    let backup = if args.dry_run {
        None
    } else {
        write_to_file(&args.output, &bytes, args.no_backup)?.backup
    };
    if ctx.out.text {
        let action = if args.dry_run { "Would write" } else { "Wrote" };
        println!(
            "{action} {} bytes to {}",
            bytes.len(),
            args.output.display()
        );
        if let Some(backup) = backup {
            println!("Backup at {}", backup.display());
        }
        if args.compression.is_some() {
            println!("Encoded {} mip levels from TGA.", info.mip_levels);
        }
        if let Some(face) = args.face {
            println!("Source cubemap face {face} in native file order.");
        }
        if args.cube_strip {
            println!("Source cubemap strip contains six faces in native file order.");
        }
        if let Some(bytes) = info.embedded_txi_bytes {
            println!("TXI sidecar contains {bytes} bytes.");
        }
        if let Some(grid) = info.frame_grid {
            let output = match args.frame {
                Some(frame) => format!("frame {frame}"),
                None => "sheet".to_owned(),
            };
            println!(
                "Source flipbook {output} has a {} by {} grid at {} frames per second.",
                grid.columns, grid.rows, grid.frames_per_second
            );
            if grid.uses_legacy_rate {
                println!("Recovered the frame rate from the legacy TXI spelling fp.");
            }
        }
        if let Some(level) = info.level {
            println!(
                "Source mip level {level}. The source contains {} levels and {} bytes of TXI metadata.",
                info.mip_levels,
                info.txi_bytes
            );
        }
    } else {
        let mut report = serde_json::json!({
            "dry_run": args.dry_run,
            "output": args.output,
            "backup": backup,
            "bytes": bytes.len(),
            "source_mip_levels": info.mip_levels,
            "source_txi_bytes": info.txi_bytes,
            "exported_level": info.level
        });
        if let Some(bytes) = info.embedded_txi_bytes {
            report["embedded_txi_bytes"] = bytes.into();
        }
        if args.compression.is_some() {
            report["source_mip_levels"] = 1.into();
            report["generated_mip_levels"] = info.mip_levels.into();
        }
        if let Some(face) = args.face {
            report["exported_face"] = face.into();
        }
        if let Some(frame) = args.frame {
            report["exported_frame"] = frame.into();
        }
        if args.sheet {
            report["exported_sheet"] = true.into();
        }
        if args.cube_strip {
            report["exported_cube_strip"] = true.into();
        }
        if let Some(grid) = info.frame_grid {
            report["source_frame_grid"] = serde_json::json!({
                "columns": grid.columns,
                "rows": grid.rows,
                "frames_per_second": grid.frames_per_second,
            });
            if grid.uses_legacy_rate {
                report["source_frame_grid"]["uses_legacy_rate"] = true.into();
            }
        }
        ctx.out.json_value(&report)?;
    }
    Ok(exit::OK)
}

fn load(ctx: &Ctx, args: &Args) -> Result<(Vec<u8>, bool)> {
    if args.from.is_none() && (args.input.exists() || args.input.components().count() > 1) {
        let is_dds = args
            .input
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("dds"));
        let bytes = fs::read(&args.input)
            .with_context(|| format!("cannot read {}", args.input.display()))?;
        return Ok((bytes, is_dds));
    }

    let target = args
        .input
        .to_str()
        .context("indexed resource names must be UTF-8")?;
    let default_extension = if args.compression.is_some() || matches!(args.to, OutputFormat::Tpc) {
        "tga"
    } else {
        "tpc"
    };
    let default_kind = ResType::from_extension(default_extension).expect("texture resource type");
    let dds_kind = ResType::from_extension("dds").expect("DDS resource type");
    let (name, resource_type) = parse_ref(target, None)?;
    let kind = resource_type.unwrap_or(default_kind);
    ensure!(
        kind == default_kind || kind == dds_kind,
        "expected an indexed {default_extension} or DDS resource"
    );
    let expected = if kind == dds_kind {
        "dds"
    } else {
        default_extension
    };
    let index = ctx.index()?;
    let entry = match args.from.as_deref() {
        Some(label) => container::find(&index, &name, Some(kind), "--from", label)
            .map_err(anyhow::Error::msg)?,
        None => index
            .resolve(&name, Some(kind))
            .with_context(|| format!("{name}.{expected} was not found"))?,
    };
    Ok((read::read(&index, entry)?, kind == dds_kind))
}
