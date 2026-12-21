//! `kq pack` — pack a directory of resource files into a `.mod`, `.erf`, `.rim`, `.sav`, or `.hak` archive.

use std::path::PathBuf;

use anyhow::Result;
use kq_edit::{archive_kind, pack_directory_with_names, write_to_file, ArchiveKind};

use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Directory containing resource files to pack.
    #[arg(value_name = "DIR")]
    dir: PathBuf,

    /// Output archive path (`OUT.mod`, `OUT.erf`, `OUT.rim`, `OUT.sav`).
    #[arg(short = 'o', long, value_name = "OUT")]
    output: PathBuf,

    /// Archive kind to write regardless of the output extension.
    #[arg(long, value_parser = parse_kind, value_name = "erf|mod|sav|hak|rim")]
    kind: Option<ArchiveKind>,

    /// Store each valid resource filename stem as its exact archive name.
    #[arg(long)]
    preserve_names: bool,

    /// Preview what would be packed without writing the archive.
    #[arg(long)]
    dry_run: bool,

    /// Do not create a backup copy before overwriting an existing archive.
    #[arg(long)]
    no_backup: bool,
}

fn parse_kind(name: &str) -> Result<ArchiveKind, String> {
    archive_kind(name).ok_or_else(|| format!("expected erf, mod, sav, hak, or rim (got {name})"))
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let (bytes, count, warnings) =
        pack_directory_with_names(&args.dir, &args.output, args.kind, args.preserve_names)?;
    for w in &warnings {
        crate::output::warn(w);
    }

    if args.dry_run {
        let report = serde_json::json!({
            "dry_run": true,
            "archive": args.output,
            "count": count,
            "bytes": bytes.len(),
            "warnings": warnings,
        });
        if ctx.out.text {
            println!(
                "dry-run: would pack {count} resource(s) into {} ({} bytes)",
                args.output.display(),
                bytes.len()
            );
        } else {
            ctx.out.json_value(&report)?;
        }
        return Ok(exit::OK);
    }

    let write_report = write_to_file(&args.output, &bytes, args.no_backup)?;
    let report = serde_json::json!({
        "written": write_report.written,
        "backup": write_report.backup,
        "count": count,
        "warnings": warnings,
    });
    if ctx.out.text {
        println!(
            "packed {count} resource(s) into {}",
            write_report.written.display()
        );
    } else {
        ctx.out.json_value(&report)?;
    }
    Ok(exit::OK)
}
