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
}

#[derive(clap::Args)]
pub struct Args {
    /// A TGA or TPC file path or indexed texture resource.
    input: PathBuf,

    /// Read the indexed texture from this container.
    #[arg(long)]
    from: Option<String>,

    /// Convert TGA to TPC or export one TPC level to an uncompressed TGA.
    #[arg(long, value_enum)]
    to: OutputFormat,

    /// Output file path.
    #[arg(short = 'o', long)]
    output: PathBuf,

    /// TPC mip level to export, numbered from zero.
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
    let input = load(ctx, &args)?;
    let (texture, bytes, level) = match args.to {
        OutputFormat::Tga => {
            let texture = texture_convert::Texture::parse(&input)?;
            let level = args.level.unwrap_or(0);
            let bytes = texture_convert::to_tga(&texture, level)?;
            (texture, bytes, Some(level))
        }
        OutputFormat::Tpc => {
            ensure!(
                args.level.is_none(),
                "--level applies only when exporting to TGA"
            );
            let texture = texture_convert::from_tga(&input)?;
            let bytes = texture.to_bytes()?;
            (texture, bytes, None)
        }
    };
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
        if let Some(level) = level {
            println!(
                "Source mip level {level}. The source contains {} levels and {} bytes of TXI metadata.",
                texture.levels.len(),
                texture.txi.len()
            );
        }
    } else {
        ctx.out.json_value(&serde_json::json!({
            "dry_run": args.dry_run,
            "output": args.output,
            "backup": backup,
            "bytes": bytes.len(),
            "source_mip_levels": texture.levels.len(),
            "source_txi_bytes": texture.txi.len(),
            "exported_level": level
        }))?;
    }
    Ok(exit::OK)
}

fn load(ctx: &Ctx, args: &Args) -> Result<Vec<u8>> {
    if args.from.is_none() && (args.input.exists() || args.input.components().count() > 1) {
        return fs::read(&args.input)
            .with_context(|| format!("cannot read {}", args.input.display()));
    }

    let target = args
        .input
        .to_str()
        .context("indexed resource names must be UTF-8")?;
    let expected = match args.to {
        OutputFormat::Tga => "tpc",
        OutputFormat::Tpc => "tga",
    };
    let kind = ResType::from_extension(expected).expect("texture resource type");
    let (name, resource_type) = parse_ref(target, None)?;
    ensure!(
        resource_type.is_none_or(|value| value == kind),
        "expected an indexed {expected} resource"
    );
    let index = ctx.index()?;
    let entry = match args.from.as_deref() {
        Some(label) => container::find(&index, &name, Some(kind), "--from", label)
            .map_err(anyhow::Error::msg)?,
        None => index
            .resolve(&name, Some(kind))
            .with_context(|| format!("{name}.{expected} was not found"))?,
    };
    read::read(&index, entry)
}
