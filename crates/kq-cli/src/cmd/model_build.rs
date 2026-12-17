use crate::{exit, Ctx};
use anyhow::{Context, Result};
use kq_edit::model_build::{model_build, StaticMesh};
use kq_index::Game;
use std::{fs::File, io::BufReader, path::PathBuf};

#[derive(clap::Args)]
pub struct Args {
    /// PC Odyssey edition.
    #[arg(long, value_parser = ["k1", "k2"])]
    game: String,
    /// JSON file with name, texture, vertices (position, normal, uv) and triangles.
    #[arg(long, value_name = "JSON")]
    input: PathBuf,
    /// New directory for the MDL and MDX, under an existing parent.
    #[arg(long, value_name = "DIR")]
    output: PathBuf,
    /// Encode and report both resources without publishing them.
    #[arg(long)]
    dry_run: bool,
    /// Accepted for compatibility with MCP write tools.
    #[arg(long)]
    no_backup: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let game = Game::parse(&args.game).context("unknown game edition")?;
    let mesh: StaticMesh = serde_json::from_reader(BufReader::new(
        File::open(&args.input).with_context(|| format!("opening {}", args.input.display()))?,
    ))
    .with_context(|| format!("reading mesh JSON from {}", args.input.display()))?;
    let report = model_build(game, &mesh, &args.output, args.dry_run)?;
    if ctx.out.text {
        println!(
            "{} {} ({} bytes) and {} ({} bytes) in {}",
            if args.dry_run {
                "Previewing"
            } else {
                "Created"
            },
            report.mdl,
            report.mdl_bytes,
            report.mdx,
            report.mdx_bytes,
            report.output.display()
        );
    } else {
        ctx.out.json_value(&report)?;
    }
    Ok(exit::OK)
}
