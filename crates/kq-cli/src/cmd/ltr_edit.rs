use std::{fs, io, path::PathBuf};

use anyhow::{Context, Result};
use kq_edit::{ltr, write_resource_to_install, write_to_file};

use crate::{
    edit_target::{parse_dest, require_install_root, valid_resref_filename, TargetOrigin},
    exit,
    read::read_named,
    Ctx,
};

#[derive(clap::Args)]
pub struct Args {
    /// A KotOR LTR path or resource name in the install.
    input: PathBuf,
    /// Read the LTR from this indexed container.
    #[arg(long)]
    from: Option<String>,
    /// Probability edits as a JSON array, @FILE, or - for stdin.
    #[arg(value_name = "JSON|@FILE|-")]
    edits: String,
    /// Destination LTR file.
    #[arg(
        short = 'o',
        long,
        required_unless_present = "to",
        conflicts_with = "to"
    )]
    output: Option<PathBuf>,
    /// Install destination: `override` or `module:<name>`.
    #[arg(long)]
    to: Option<String>,
    /// Validate the edits and report the original values without writing.
    #[arg(long)]
    dry_run: bool,
    /// Skip backing up the destination if it exists.
    #[arg(long)]
    no_backup: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let (source, bytes) =
        if args.from.is_none() && (args.input.is_file() || args.input.components().count() > 1) {
            let bytes = fs::read(&args.input)
                .with_context(|| format!("reading {}", args.input.display()))?;
            (args.input.display().to_string(), bytes)
        } else {
            let target = args
                .input
                .to_str()
                .context("indexed resource names must be UTF-8")?;
            read_named(ctx, target, args.from.as_deref(), "ltr")?
        };
    let edits = if args.edits == "-" {
        io::read_to_string(io::stdin().lock()).context("reading LTR edits from stdin")?
    } else if let Some(path) = args.edits.strip_prefix('@') {
        fs::read_to_string(path).with_context(|| format!("reading {path}"))?
    } else {
        args.edits
    };
    let edits: Vec<_> = serde_json::from_str(&edits).context("parsing LTR edits")?;
    let (encoded, changes) = ltr::edit_probabilities(&bytes, &edits)?;
    let (output, backup) = if let Some(destination) = &args.to {
        let dest = parse_dest(destination)?;
        let root = require_install_root(ctx, &TargetOrigin::Indexed { install_root: None })?;
        let stem = args
            .input
            .file_stem()
            .and_then(|name| name.to_str())
            .context("install resource names must be UTF-8")?;
        let (filename, _) = valid_resref_filename(&format!("{stem}.ltr"))?;
        if args.dry_run {
            (PathBuf::from(format!("{destination}/{filename}")), None)
        } else {
            let report = write_resource_to_install(
                &root,
                &dest,
                &filename,
                &encoded,
                args.no_backup,
                false,
            )?;
            if let Some(shadow) = &report.shadowed_by {
                crate::output::warn(&format!("{filename} is shadowed by {shadow}"));
            }
            (report.written, report.backup)
        }
    } else {
        let output = args.output.context("specify --output or --to")?;
        let backup = if args.dry_run {
            None
        } else {
            write_to_file(&output, &encoded, args.no_backup)?.backup
        };
        (output, backup)
    };
    if ctx.out.text {
        println!(
            "{} {} probabilities in {}",
            if args.dry_run { "Would set" } else { "Set" },
            changes.len(),
            output.display()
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
            "source": source,
            "dry_run": args.dry_run,
            "output": output,
            "backup": backup,
            "changes": changes,
        }))?;
    }
    Ok(exit::OK)
}
