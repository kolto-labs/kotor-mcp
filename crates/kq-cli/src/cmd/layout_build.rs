use crate::{exit, Ctx};
use anyhow::{Context, Result};
use std::{
    io::{self, Read},
    path::PathBuf,
};

#[derive(clap::Args)]
pub struct Args {
    /// Layout description as JSON, @FILE, or - for stdin.
    #[arg(value_name = "JSON|@FILE|-")]
    source: String,
    /// New destination directory in an existing parent.
    #[arg(short = 'o', long, value_name = "DIR")]
    output: PathBuf,
    /// Validate and report sizes without creating files.
    #[arg(long)]
    dry_run: bool,
    /// Accepted for compatibility. The destination must be new.
    #[arg(long)]
    no_backup: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let input = if args.source == "-" {
        let mut text = String::new();
        io::stdin().read_to_string(&mut text)?;
        text
    } else if let Some(path) = args.source.strip_prefix('@') {
        std::fs::read_to_string(path).with_context(|| format!("reading {path}"))?
    } else {
        args.source
    };
    let source = serde_json::from_str(&input).context("parsing layout description")?;
    let report = kq_edit::layout_build::layout_build(source, &args.output, args.dry_run)?;
    if ctx.out.text {
        println!(
            "{} {}/{}.lyt and {}.vis ({} rooms, {} visibility edges)",
            if report.dry_run {
                "Previewing"
            } else {
                "Created"
            },
            report.output.display(),
            report.resref,
            report.resref,
            report.rooms,
            report.visibility_edges
        );
    } else {
        ctx.out.json_value(&report)?;
    }
    Ok(exit::OK)
}
