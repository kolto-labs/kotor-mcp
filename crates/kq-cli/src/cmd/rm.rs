//! `kq rm` — remove a resource from `Override` or from an archive container (`.mod`, `.erf`, `.rim`, `.sav`).

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Result};
use kq_edit::{remove_from_override, to_typed_json, write_to_file, write_to_install, Dest, Doc};

use crate::edit_target::{emit_dry_run, print_write_report, valid_resref_filename};
use crate::{exit, resolve, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Resource `<resref>.<ext>` to remove.
    #[arg(value_name = "RESREF")]
    resref: String,

    /// Container label (e.g. `testmod.mod`), archive file path, or `override`.
    #[arg(long, value_name = "CONTAINER|override")]
    from: String,

    /// Preview removal without modifying disk.
    #[arg(long)]
    dry_run: bool,

    /// Skip automatic backup before removing/updating.
    #[arg(long)]
    no_backup: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let (filename, _) = valid_resref_filename(&args.resref)?;

    if args.from.eq_ignore_ascii_case("override") {
        let root = match resolve::resolve_target(ctx.install.as_ref())? {
            resolve::Target::Install(r) => r,
            resolve::Target::Standalone(p) => {
                bail!("{} is not a KotOR installation root", p.display());
            }
        };
        if args.dry_run {
            let install = kq_index::discover::open(&root)?;
            let exists = install
                .override_dir
                .as_deref()
                .and_then(|d| kq_index::discover::child(d, &filename))
                .is_some();
            if !exists {
                bail!("Override/{filename} not found");
            }
            let report = serde_json::json!({
                "schema": "kq-delta-1",
                "dry_run": true,
                "action": "remove",
                "target": format!("Override/{filename}"),
                "equal": false,
                "changes": 1,
                "ops": [{ "op": "remove", "path": format!("/{filename}") }],
            });
            if ctx.out.text {
                println!("dry-run: would remove Override/{filename}");
            } else {
                ctx.out.json_value(&report)?;
            }
            return Ok(exit::OK);
        }

        let (removed, backup) = remove_from_override(&root, &filename, args.no_backup)?;
        let report = serde_json::json!({
            "removed": removed,
            "backup": backup,
        });
        if ctx.out.text {
            println!("removed {}", removed.display());
        } else {
            ctx.out.json_value(&report)?;
        }
        return Ok(exit::OK);
    }

    // Container / archive file removal.
    let (archive_path, install_root) = resolve_writable_archive(ctx, &args.from)?;
    let raw = fs::read(&archive_path)?;
    let mut doc = Doc::parse(&raw, "mod", &archive_path.to_string_lossy())?;
    let before = to_typed_json(&doc);
    doc.remove_archive_member(&filename)?;
    let after = to_typed_json(&doc);

    if args.dry_run {
        emit_dry_run(ctx, &archive_path.display().to_string(), &before, &after)?;
        return Ok(exit::OK);
    }

    let encoded = doc.encode()?;
    let report = if let Some(root) = install_root {
        write_to_install(
            &root,
            &Dest::File(archive_path.clone()),
            &filename,
            &encoded,
            args.no_backup,
            None,
        )?
    } else {
        write_to_file(&archive_path, &encoded, args.no_backup)?
    };
    print_write_report(ctx, &report)?;
    Ok(exit::OK)
}

fn resolve_writable_archive(ctx: &Ctx, from: &str) -> Result<(PathBuf, Option<PathBuf>)> {
    let p = Path::new(from);
    if p.is_file() {
        let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("");
        if ext.eq_ignore_ascii_case("bif") || ext.eq_ignore_ascii_case("key") {
            bail!("refusing to mutate read-only `{}` archive", p.display());
        }
        let install_root = match resolve::resolve_target(ctx.install.as_ref()) {
            Ok(resolve::Target::Install(r)) => Some(r),
            _ => None,
        };
        return Ok((p.to_path_buf(), install_root));
    }

    let install_root = match resolve::resolve_target(ctx.install.as_ref()) {
        Ok(resolve::Target::Install(r)) => Some(r),
        _ => None,
    };
    let index = ctx.index()?;
    let norm = from.replace('\\', "/");
    let source = index
        .sources
        .iter()
        .find(|s| {
            s.label.eq_ignore_ascii_case(&norm)
                || Path::new(&s.label)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case(&norm))
        })
        .ok_or_else(|| anyhow::anyhow!("container `{from}` not found"))?;

    if matches!(
        source.kind,
        kq_index::SourceKind::Chitin | kq_index::SourceKind::TalkTable
    ) {
        bail!(
            "cannot remove resources from read-only container `{}`",
            source.label
        );
    }
    for r in &index.resources {
        if index.source(r).label == source.label {
            return Ok((index.file(r).to_path_buf(), install_root));
        }
    }
    bail!("container `{from}` has no writable backing file");
}
