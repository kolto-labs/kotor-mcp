//! `kq module-build` — scaffold a native K1 or K2 module (`IFO`, `ARE`, `GIT`, `LYT`, `VIS`).

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use anyhow::{ensure, Context, Result};
use kq_edit::module_build::{build_module_files, ModuleSpec};
use kq_edit::{archive_kind, pack_directory_as, write_to_file};
use serde_json::json;

use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Module JSON spec path, inline JSON object, `@FILE`, or `-` for stdin.
    #[arg(value_name = "FILE|JSON|@FILE|-")]
    input: String,
    /// Destination `.mod`/`.erf`/`.rim` archive or loose resource directory.
    #[arg(short = 'o', long)]
    output: PathBuf,
    /// Validate and report generated resources without writing to disk.
    #[arg(long)]
    dry_run: bool,
    /// Skip creating a backup when replacing an existing file.
    #[arg(long)]
    no_backup: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let raw = if args.input == "-" {
        let mut buf = Vec::new();
        io::stdin()
            .read_to_end(&mut buf)
            .context("reading module spec from stdin")?;
        buf
    } else if let Some(path) = args.input.strip_prefix('@') {
        fs::read(path).with_context(|| format!("reading {path}"))?
    } else if args.input.trim_start().starts_with('{') {
        args.input.as_bytes().to_vec()
    } else {
        fs::read(&args.input).with_context(|| format!("reading {}", args.input))?
    };
    let spec: ModuleSpec = serde_json::from_slice(&raw).context("parsing module JSON spec")?;
    let files = build_module_files(&spec).context("building module resources")?;

    let ext = args
        .output
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase);
    let target_archive = ext.as_deref().and_then(archive_kind);
    let format = if target_archive.is_some() {
        "erf"
    } else {
        "directory"
    };

    let entries = files.entries();
    let entry_names: Vec<&str> = entries.iter().map(|(name, _)| name.as_str()).collect();
    let mut written_bytes = None;

    if let Some(kind) = target_archive {
        ensure!(
            matches!(ext.as_deref(), Some("mod" | "erf" | "rim" | "sav" | "hak")),
            "unsupported archive extension for {}",
            args.output.display()
        );
        let parent = args
            .output
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        ensure!(
            parent.is_dir(),
            "output parent directory does not exist: {}",
            parent.display()
        );
        if !args.dry_run {
            let staging = tempfile::tempdir_in(parent).context("creating staging directory")?;
            for (name, bytes) in &entries {
                fs::write(staging.path().join(name), bytes)
                    .with_context(|| format!("staging {name}"))?;
            }
            let (archive_bytes, count, warnings) =
                pack_directory_as(staging.path(), &args.output, kind)
                    .context("packing module archive")?;
            ensure!(
                count == entries.len() && warnings.is_empty(),
                "expected {} packed module resources, got {count} ({warnings:?})",
                entries.len()
            );
            written_bytes = Some(archive_bytes.len());
            write_to_file(&args.output, &archive_bytes, args.no_backup)
                .with_context(|| format!("writing {}", args.output.display()))?;
        }
    } else if !args.dry_run {
        fs::create_dir_all(&args.output)
            .with_context(|| format!("creating {}", args.output.display()))?;
        for (name, bytes) in &entries {
            let dest = args.output.join(name);
            write_to_file(&dest, bytes, args.no_backup)
                .with_context(|| format!("writing {}", dest.display()))?;
        }
    }

    if ctx.out.text {
        let action = if args.dry_run { "Would build" } else { "Built" };
        println!(
            "{action} {} module {} ({} rooms) at {}",
            files.game.as_str(),
            files.area,
            files.rooms.len(),
            args.output.display()
        );
    } else {
        let file_sizes: Vec<_> = entries
            .iter()
            .map(|(name, bytes)| json!({ "name": name, "bytes": bytes.len() }))
            .collect();
        ctx.out.json_value(&json!({
            "output": args.output,
            "format": format,
            "game": files.game,
            "area": files.area,
            "rooms": files.rooms,
            "files": entry_names,
            "sizes": file_sizes,
            "archive_bytes": written_bytes,
            "dry_run": args.dry_run,
        }))?;
    }
    Ok(exit::OK)
}
