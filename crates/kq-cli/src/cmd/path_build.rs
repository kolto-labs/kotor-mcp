use std::fs::File;
use std::io::{stdin, BufReader};
use std::path::PathBuf;

use anyhow::{ensure, Context, Result};
use kq_edit::{path_graph::PathSource, write_to_file};

use crate::{edit_target::print_write_report, exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Path graph JSON file (`-` reads stdin).
    #[arg(value_name = "FILE")]
    file: String,

    /// Output path resource (.pth).
    #[arg(short = 'o', long, value_name = "PTH")]
    output: PathBuf,

    /// Validate and report the encoded size without writing.
    #[arg(long)]
    dry_run: bool,

    /// Skip backing up an existing path resource.
    #[arg(long)]
    no_backup: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    ensure!(
        args.output
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("pth")),
        "path output must have a .pth extension"
    );
    let source: PathSource = if args.file == "-" {
        serde_json::from_reader(stdin().lock()).context("parsing path graph JSON from stdin")?
    } else {
        let file = File::open(&args.file).with_context(|| format!("cannot read {}", args.file))?;
        serde_json::from_reader(BufReader::new(file))
            .with_context(|| format!("parsing path graph JSON from {}", args.file))?
    };
    let graph = kq_edit::path_graph::PathGraph::from(source);
    let bytes = graph.to_bytes()?;
    if args.dry_run {
        let points = graph.points.len();
        let connections: usize = graph
            .points
            .iter()
            .map(|point| point.destinations.len())
            .sum();
        if ctx.out.text {
            println!(
                "dry-run: would write {points} points and {connections} connections to {} ({} bytes)",
                args.output.display(),
                bytes.len()
            );
        } else {
            ctx.out.json_value(&serde_json::json!({
                "dry_run": true,
                "output": args.output,
                "points": points,
                "connections": connections,
                "bytes": bytes.len()
            }))?;
        }
    } else {
        let report = write_to_file(&args.output, &bytes, args.no_backup)?;
        print_write_report(ctx, &report)?;
    }
    Ok(exit::OK)
}
