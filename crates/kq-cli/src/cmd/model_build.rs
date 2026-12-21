use crate::{exit, Ctx};
use anyhow::{Context, Result};
use kq_edit::model_build::{model_build, model_build_ascii, StaticMesh};
use kq_index::Game;
use std::{fs, path::PathBuf};

#[derive(clap::Args)]
pub struct Args {
    /// PC Odyssey edition.
    #[arg(long, value_parser = ["k1", "k2"])]
    game: String,
    /// Mesh JSON or an ASCII MDL.
    #[arg(long, value_name = "FILE")]
    input: PathBuf,
    /// Input format. ASCII supports static dummy groups and flat tile clips with linear or Bézier transform keys.
    #[arg(long, value_enum, default_value = "json")]
    input_format: InputFormat,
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

#[derive(Clone, Copy, clap::ValueEnum)]
enum InputFormat {
    Json,
    Ascii,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let game = Game::parse(&args.game).context("unknown game edition")?;
    let bytes =
        fs::read(&args.input).with_context(|| format!("opening {}", args.input.display()))?;
    let report = match args.input_format {
        InputFormat::Json => {
            let mesh: StaticMesh = serde_json::from_slice(&bytes)
                .with_context(|| format!("reading mesh JSON from {}", args.input.display()))?;
            model_build(game, &mesh, &args.output, args.dry_run)?
        }
        InputFormat::Ascii => model_build_ascii(
            game,
            std::str::from_utf8(&bytes)?,
            &args.output,
            args.dry_run,
        )
        .with_context(|| format!("compiling ASCII MDL from {}", args.input.display()))?,
    };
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
