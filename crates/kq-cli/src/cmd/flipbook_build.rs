use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{ensure, Context, Result};
use kq_edit::{texture_convert, write_to_file};
use odyssey_formats::txi::TxiFile;
use serde_json::json;

use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Compressed DDS frames in playback order, with complete mip chains.
    #[arg(required = true, value_name = "DDS")]
    frames: Vec<PathBuf>,

    /// Number of frame columns in the animation grid.
    #[arg(long)]
    columns: u16,

    /// Number of frame rows in the animation grid.
    #[arg(long)]
    rows: u16,

    /// Frames per second.
    #[arg(long)]
    fps: f32,

    /// Override the DDS frame alpha-test values.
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

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    ensure!(
        args.output
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("tpc")),
        "flipbook output must have a .tpc extension"
    );
    ensure!(
        args.columns > 0 && args.rows > 0,
        "grid dimensions must be positive"
    );
    let frame_count = usize::from(args.columns) * usize::from(args.rows);
    ensure!(
        args.frames.len() == frame_count,
        "expected {frame_count} DDS frames for a {} by {} grid, got {}",
        args.columns,
        args.rows,
        args.frames.len()
    );
    ensure!(
        args.fps.is_finite() && args.fps > 0.0,
        "frame rate must be finite and positive"
    );
    let mut inputs = args.frames.iter();
    let first = load_frame(inputs.next().context("supply at least one DDS frame")?)?;
    let (width, height, format) = (first.width, first.height, first.format);
    let alpha_test = args.alpha_test.unwrap_or(first.alpha_test);
    let mut frames = Vec::with_capacity(frame_count);
    frames.push(first.levels);
    for path in inputs {
        let frame = load_frame(path)?;
        ensure!(
            (frame.width, frame.height, frame.format) == (width, height, format),
            "{} does not match the first frame's size and compression",
            path.display()
        );
        ensure!(
            args.alpha_test.is_some() || frame.alpha_test.to_bits() == alpha_test.to_bits(),
            "{} has a different alpha-test value; supply --alpha-test to choose one value",
            path.display()
        );
        frames.push(frame.levels);
    }

    let mut flipbook =
        texture_convert::Flipbook::new(width, height, format, frames, build_txi(&args)?);
    flipbook.alpha_test = alpha_test;
    let bytes = flipbook
        .to_bytes()
        .context("encoding flipbook; every frame must contain a complete native mip chain")?;
    let backup = if args.dry_run {
        None
    } else {
        write_to_file(&args.output, &bytes, args.no_backup)?.backup
    };

    if ctx.out.text {
        let action = if args.dry_run { "Would write" } else { "Wrote" };
        println!(
            "{action} {frame_count} frames at {} fps to {}",
            args.fps,
            args.output.display()
        );
        if let Some(backup) = backup {
            println!("Backup at {}", backup.display());
        }
    } else {
        ctx.out.json_value(&json!({
            "output": args.output,
            "backup": backup,
            "dry_run": args.dry_run,
            "bytes": bytes.len(),
            "frames": frame_count,
            "frame_grid": { "columns": args.columns, "rows": args.rows, "frames_per_second": args.fps },
            "mip_levels": flipbook.frames[0].len(),
        }))?;
    }
    Ok(exit::OK)
}

fn load_frame(path: &Path) -> Result<texture_convert::Texture> {
    let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let (frame, trailing) = texture_convert::from_dds(&bytes)
        .with_context(|| format!("reading compressed DDS frame {}", path.display()))?;
    ensure!(
        trailing.is_empty(),
        "{} has trailing data that cannot be stored in a TPC frame",
        path.display()
    );
    Ok(frame)
}

fn build_txi(args: &Args) -> Result<Vec<u8>> {
    let source = args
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
    txi.set_scalar("proceduretype", "cycle")?;
    txi.set_scalar("numx", &args.columns.to_string())?;
    txi.set_scalar("numy", &args.rows.to_string())?;
    txi.set_scalar("fps", &args.fps.to_string())?;
    let mut bytes = txi.to_bytes();
    bytes.extend_from_slice(&source[len..]);
    Ok(bytes)
}
