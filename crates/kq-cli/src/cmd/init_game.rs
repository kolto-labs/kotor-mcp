use std::path::PathBuf;

use anyhow::Result;
use kq_edit::template::{init_game_with_layout, GameRootOptions, RetailLayout};
use kq_index::Game;

use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Odyssey edition for the scene.
    #[arg(long, value_parser = ["k1","k2"])]
    game: String,
    /// New root directory in an existing parent.
    #[arg(long, value_name = "DIR")]
    output: PathBuf,
    /// Add an original title screen for compatible runtimes.
    #[arg(long)]
    menu: bool,
    /// Names-only JSON with the retail edition and relative file paths.
    #[arg(long, value_name = "JSON")]
    layout: Option<PathBuf>,
    /// List the paths that would be created.
    #[arg(long)]
    dry_run: bool,
    /// Accepted for write-tool compatibility. A fresh directory requires no backup.
    #[arg(long)]
    no_backup: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let game = Game::parse(&args.game).ok_or_else(|| anyhow::anyhow!("unknown game edition"))?;
    let layout: Option<RetailLayout> = args
        .layout
        .as_deref()
        .map(|path| -> Result<RetailLayout> {
            Ok(serde_json::from_reader(std::io::BufReader::new(
                std::fs::File::open(path)?,
            ))?)
        })
        .transpose()?;
    let report = init_game_with_layout(
        game,
        &args.output,
        &GameRootOptions {
            menu: args.menu,
            dry_run: args.dry_run,
        },
        layout.as_ref(),
    )?;
    if ctx.out.text {
        println!(
            "{} {} Sky Study root at {}",
            if args.dry_run {
                "Previewing"
            } else {
                "Created"
            },
            game.as_str(),
            report.output.display()
        );
        println!(
            "Entry module: {}\n{}",
            report.entry_module, report.capability
        );
        if let Some(layout) = &report.retail_layout {
            println!(
                "Retail layout: {} starter, {} generated, {} unsupported",
                layout.starter_files.len(),
                layout.generated_files.len(),
                layout.unsupported_files.len()
            );
        }
        for dir in &report.directories {
            println!("{dir}/");
        }
        for file in &report.files {
            println!("{file}");
        }
    } else {
        ctx.out.json_value(&report)?;
    }
    Ok(exit::OK)
}
