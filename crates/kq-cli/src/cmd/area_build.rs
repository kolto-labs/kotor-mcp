//! `kq area-build` — build a standalone native K1 or K2 `ARE ` resource.

use std::fs;
use std::io::{self, Read};
use std::path::PathBuf;

use anyhow::{Context, Result};
use kq_edit::area_build::{build_area, AreaSpec};
use kq_edit::write_to_file;
use serde_json::json;

use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Area JSON spec path, inline JSON object, `@FILE`, or `-` for stdin.
    #[arg(value_name = "FILE|JSON|@FILE|-")]
    input: String,
    /// Destination `.are` file path.
    #[arg(short = 'o', long)]
    output: PathBuf,
    /// Validate and report output size without writing to disk.
    #[arg(long)]
    dry_run: bool,
    /// Skip creating a backup when replacing an existing file.
    #[arg(long)]
    no_backup: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let raw = if args.input == "-" {
        let mut buf = Vec::new();
        io::stdin()
            .read_to_end(&mut buf)
            .context("reading area spec from stdin")?;
        buf
    } else if let Some(path) = args.input.strip_prefix('@') {
        fs::read(path).with_context(|| format!("reading {path}"))?
    } else if args.input.trim_start().starts_with('{') {
        args.input.as_bytes().to_vec()
    } else {
        fs::read(&args.input).with_context(|| format!("reading {}", args.input))?
    };
    let spec: AreaSpec = serde_json::from_slice(&raw).context("parsing area JSON spec")?;
    let gff = build_area(&spec).context("building area ARE")?;
    let bytes = gff.to_bytes().context("encoding area ARE")?;

    if !args.dry_run {
        write_to_file(&args.output, &bytes, args.no_backup)
            .with_context(|| format!("writing {}", args.output.display()))?;
    }

    if ctx.out.text {
        let action = if args.dry_run { "Would build" } else { "Built" };
        println!(
            "{action} {} area {:?} ({} bytes) at {}",
            spec.game.as_str(),
            spec.tag,
            bytes.len(),
            args.output.display()
        );
    } else {
        ctx.out.json_value(&json!({
            "output": args.output,
            "game": spec.game,
            "tag": spec.tag,
            "rooms": spec.rooms,
            "bytes": bytes.len(),
            "dry_run": args.dry_run,
        }))?;
    }
    Ok(exit::OK)
}
