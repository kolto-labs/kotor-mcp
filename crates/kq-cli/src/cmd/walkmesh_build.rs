use std::fs::File;
use std::io::{stdin, BufReader};
use std::path::PathBuf;

use anyhow::{ensure, Context, Result};
use kq_edit::{walkmesh::WalkmeshSource, write_to_file};

use crate::{edit_target::print_write_report, exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Walkmesh source JSON file (`-` reads stdin).
    #[arg(value_name = "FILE")]
    file: String,

    /// Output area walkmesh path (.wok).
    #[arg(short = 'o', long, value_name = "WOK")]
    output: PathBuf,

    /// Validate and report the encoded size without writing.
    #[arg(long)]
    dry_run: bool,

    /// Do not create a backup copy before overwriting an existing walkmesh.
    #[arg(long)]
    no_backup: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    ensure!(
        args.output
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("wok")),
        "walkmesh output must have a .wok extension"
    );
    let source: WalkmeshSource = if args.file == "-" {
        serde_json::from_reader(stdin().lock()).context("parsing walkmesh JSON from stdin")?
    } else {
        let file = File::open(&args.file).with_context(|| format!("cannot read {}", args.file))?;
        serde_json::from_reader(BufReader::new(file))
            .with_context(|| format!("parsing walkmesh JSON from {}", args.file))?
    };
    let bytes = source.encode()?;
    if args.dry_run {
        let vertices = source.vertices.len();
        let triangles = source.triangles.len();
        if ctx.out.text {
            println!(
                "dry-run: would write {vertices} vertices and {triangles} triangles to {} ({} bytes)",
                args.output.display(),
                bytes.len()
            );
        } else {
            ctx.out.json_value(&serde_json::json!({
                "dry_run": true,
                "output": args.output,
                "vertices": vertices,
                "triangles": triangles,
                "bytes": bytes.len()
            }))?;
        }
    } else {
        let report = write_to_file(&args.output, &bytes, args.no_backup)?;
        print_write_report(ctx, &report)?;
    }
    Ok(exit::OK)
}
