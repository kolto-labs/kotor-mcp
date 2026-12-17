use std::{fs, io, path::PathBuf};

use anyhow::{Context, Result};
use kq_edit::{ltr, write_to_file};

use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Existing KotOR LTR file.
    input: PathBuf,
    /// Probability edits as a JSON array, @FILE, or - for stdin.
    #[arg(value_name = "JSON|@FILE|-")]
    edits: String,
    /// Destination LTR file.
    #[arg(short = 'o', long)]
    output: PathBuf,
    /// Validate the edits and report the original values without writing.
    #[arg(long)]
    dry_run: bool,
    /// Skip backing up the destination if it exists.
    #[arg(long)]
    no_backup: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let source =
        fs::read(&args.input).with_context(|| format!("reading {}", args.input.display()))?;
    let edits = if args.edits == "-" {
        io::read_to_string(io::stdin().lock()).context("reading LTR edits from stdin")?
    } else if let Some(path) = args.edits.strip_prefix('@') {
        fs::read_to_string(path).with_context(|| format!("reading {path}"))?
    } else {
        args.edits
    };
    let edits: Vec<_> = serde_json::from_str(&edits).context("parsing LTR edits")?;
    let (encoded, changes) = ltr::edit_probabilities(&source, &edits)?;
    let backup = if args.dry_run {
        None
    } else {
        write_to_file(&args.output, &encoded, args.no_backup)?.backup
    };
    if ctx.out.text {
        println!(
            "{} {} probabilities in {}",
            if args.dry_run { "Would set" } else { "Set" },
            changes.len(),
            args.output.display()
        );
        for change in changes {
            println!(
                "  {:?} {:?} {}: {} -> {}",
                change.context,
                change.position,
                change.letter,
                f32::from_bits(change.before_bits),
                change.chance
            );
        }
        if let Some(backup) = backup {
            println!("Backup at {}", backup.display());
        }
    } else {
        ctx.out.json_value(&serde_json::json!({
            "dry_run": args.dry_run,
            "output": args.output,
            "backup": backup,
            "changes": changes,
        }))?;
    }
    Ok(exit::OK)
}
