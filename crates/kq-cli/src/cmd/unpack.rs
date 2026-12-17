//! `kq unpack` — extract resources from an ERF, MOD, RIM, SAV, or BIF archive to a directory.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

use crate::{exit, glob, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Archive path (`.mod`, `.erf`, `.rim`, `.sav`, `.bif`) or container filename in the install.
    #[arg(value_name = "ARCHIVE")]
    archive: String,

    /// Output directory to extract resources into.
    #[arg(short = 'o', long, value_name = "DIR")]
    output: PathBuf,

    /// Match member ResRefs or filenames (case-insensitive; * and ? are wildcards).
    #[arg(long, value_name = "PATTERN")]
    filter: Option<String>,

    /// List entries that would be extracted without writing files.
    #[arg(long)]
    dry_run: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let archive_path = resolve_archive_path(ctx, &args.archive)?;
    let bytes = fs::read(&archive_path)
        .with_context(|| format!("cannot read {}", archive_path.display()))?;
    let entries = kq_format::read_container_entries(&bytes, &archive_path)?;

    if !args.dry_run && args.filter.is_none() {
        fs::create_dir_all(&args.output)
            .with_context(|| format!("cannot create {}", args.output.display()))?;
    }

    let mut extracted = Vec::with_capacity(entries.len());
    for entry in &entries {
        let ext = match entry.restype.extension() {
            Some(e) => e.to_string(),
            None => format!("type{}", entry.restype.0),
        };
        let file_name = format!("{}.{ext}", entry.resref);
        if args.filter.as_ref().is_some_and(|pattern| {
            !glob::matches(pattern, &entry.resref) && !glob::matches(pattern, &file_name)
        }) {
            continue;
        }
        let start = entry.offset as usize;
        let end = start + entry.size as usize;
        if end > bytes.len() {
            bail!(
                "corrupt entry `{file_name}` in {}: range {start}..{end} exceeds {} bytes",
                archive_path.display(),
                bytes.len()
            );
        }
        if !args.dry_run {
            if args.filter.is_some() && extracted.is_empty() {
                fs::create_dir_all(&args.output)
                    .with_context(|| format!("cannot create {}", args.output.display()))?;
            }
            let dest = args.output.join(&file_name);
            fs::write(&dest, &bytes[start..end])
                .with_context(|| format!("writing {}", dest.display()))?;
        }
        extracted.push(file_name);
    }

    let report = serde_json::json!({
        "dry_run": args.dry_run,
        "archive": archive_path,
        "output_dir": args.output,
        "count": extracted.len(),
        "files": extracted,
    });
    if ctx.out.text {
        println!(
            "{} {} resource(s) from {} to {}",
            if args.dry_run {
                "would unpack"
            } else {
                "unpacked"
            },
            extracted.len(),
            archive_path.display(),
            args.output.display()
        );
    } else {
        ctx.out.json_value(&report)?;
    }
    Ok(if args.filter.is_some() && extracted.is_empty() {
        exit::NO_MATCH
    } else {
        exit::OK
    })
}

fn resolve_archive_path(ctx: &Ctx, spec: &str) -> Result<PathBuf> {
    let p = Path::new(spec);
    if p.is_file() {
        return Ok(p.to_path_buf());
    }
    let index = ctx.index()?;
    let norm = spec.replace('\\', "/");
    let found = index.sources.iter().find(|s| {
        s.label.eq_ignore_ascii_case(&norm)
            || Path::new(&s.label)
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(&norm))
    });
    if let Some(source) = found {
        for r in &index.resources {
            if index.source(r).label == source.label {
                return Ok(index.file(r).to_path_buf());
            }
        }
    }
    bail!("archive `{spec}` not found on disk or in install");
}
