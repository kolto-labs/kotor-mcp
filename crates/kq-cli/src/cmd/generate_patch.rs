//! Build a TSLPatcher package for selected effective resources.

use std::{collections::BTreeSet, fs, path::PathBuf};

use anyhow::{bail, ensure, Context, Result};
use kotor_diff::changes::{install::InstallFile, ChangesIni};
use kq_edit::{install::publish_new_directory, Doc};
use kq_index::{Index, SourceKind};
use odyssey_formats::tlk::TlkFile;
use serde_json::json;

use crate::{exit, parse_ref, read, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Original installation root.
    base: PathBuf,
    /// Modified installation root for the same game.
    modified: PathBuf,
    /// New directory that will contain tslpatchdata.
    #[arg(short, long)]
    output: PathBuf,
    /// Resource to compare. Include its extension. Repeat for more resources.
    #[arg(long, required_unless_present = "scan", conflicts_with = "scan")]
    resource: Vec<String>,
    /// Discover indexed Override resources and root talk tables in both installations.
    #[arg(long)]
    scan: bool,
    /// Describe the package without writing to disk.
    #[arg(long)]
    dry_run: bool,
    /// Accepted for write-tool compatibility. A fresh package needs no backup.
    #[arg(long)]
    no_backup: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let (_, base, _) = kq_index::open(&args.base, false, false)?;
    let (_, modified, _) = kq_index::open(&args.modified, false, false)?;
    ensure!(
        base.game == modified.game,
        "the installations must use the same game"
    );

    let selected = if args.scan {
        discover_loose_resources(&base, &modified)?
    } else {
        args.resource
    };
    let mut compared = BTreeSet::new();
    let mut changed = BTreeSet::new();
    let mut copies = Vec::new();
    let mut changes = ChangesIni::new();
    let mut append = TlkFile::new_file();
    for spec in &selected {
        let (name, kind) = parse_ref(spec, None)?;
        let kind = kind.with_context(|| format!("include a resource extension for {spec}"))?;
        let after = modified
            .resolve(&name, Some(kind))
            .with_context(|| format!("{spec} is absent from the modified installation"))?;
        let file = after.filename();
        ensure!(
            file.bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
                && !file.starts_with('.'),
            "unsupported resource filename {file}"
        );
        ensure!(compared.insert(file.clone()), "{file} was selected twice");
        let source = modified.source(after).kind;
        ensure!(
            matches!(
                source,
                SourceKind::Override | SourceKind::Chitin | SourceKind::TalkTable
            ),
            "{file}: module, texture pack and stream destinations require explicit placement"
        );

        let before = base.resolve(&name, Some(kind));
        let old_source = before.map(|resource| base.source(resource).kind);
        ensure!(
            !matches!(
                old_source,
                Some(SourceKind::Override | SourceKind::TalkTable)
            ) || old_source == Some(source),
            "{file}: removing or moving an existing loose resource is not supported"
        );

        let newer = read::read(&modified, after)?;
        let stock_shadow = source == SourceKind::Override && old_source == Some(SourceKind::Chitin);
        let Some(before) = before.filter(|_| !stock_shadow) else {
            ensure!(
                source == SourceKind::Override,
                "{file}: new files must be in Override"
            );
            ensure!(
                !matches!(file.as_str(), "changes.ini" | "append.tlk"),
                "{file}: reserved package filename"
            );
            changed.insert(file.clone());
            copies.push((file, newer));
            continue;
        };
        let old_source = base.source(before).kind;
        ensure!(
            matches!(
                old_source,
                SourceKind::Override | SourceKind::Chitin | SourceKind::TalkTable
            ),
            "{file}: the base resource must be global"
        );
        let older = read::read(&base, before)?;
        if older == newer {
            continue;
        }

        ensure!(
            (old_source == SourceKind::Override && source == SourceKind::Override)
                || (old_source == SourceKind::TalkTable && source == SourceKind::TalkTable),
            "{file}: changed assets must exist in Override in both installations or be dialog.tlk"
        );
        let ext = kind.extension().context("unknown resource extension")?;
        match (
            Doc::parse(&older, ext, &file)?,
            Doc::parse(&newer, ext, &file)?,
        ) {
            (Doc::Gff(before), Doc::Gff(after)) => changes.add_gff(&file, &before, &after),
            (Doc::TwoDa(before), Doc::TwoDa(after)) => changes.add_twoda(&file, &before, &after),
            (Doc::Ssf(before), Doc::Ssf(after)) => changes.add_ssf(&file, &before, &after),
            (Doc::Tlk(before), Doc::Tlk(after))
                if file == "dialog.tlk" && source == SourceKind::TalkTable =>
            {
                ensure!(
                    before.language_id == after.language_id,
                    "dialog.tlk: TSLPatcher cannot change the table language"
                );
                append.language_id = after.language_id;
                for entry in changes.add_tlk(&before, &after) {
                    append.add_entry(entry)?;
                }
            }
            _ => bail!("{file}: change cannot be emitted as a TSLPatcher resource edit"),
        }
        changed.insert(file);
    }

    ensure!(
        changes.warnings().is_empty(),
        "changes cannot be reproduced:\n{}",
        changes.warnings().join("\n")
    );
    let files: Vec<_> = copies
        .iter()
        .map(|(file, _)| InstallFile::keep(file))
        .collect();
    changes.add_install("override", &files);
    ensure!(
        !changes.is_empty() || append.count() != 0,
        "the selected resources have no patchable changes"
    );

    if !args.dry_run {
        let parent = args
            .output
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."));
        let staging = tempfile::tempdir_in(parent)?;
        let root = staging.path().join("patch");
        let data = root.join("tslpatchdata");
        fs::create_dir_all(&data)?;
        fs::write(data.join("changes.ini"), changes.render())?;
        if append.count() != 0 {
            fs::write(data.join("append.tlk"), append.to_bytes()?)?;
        }
        for (file, bytes) in &copies {
            fs::write(data.join(file), bytes)?;
        }
        publish_new_directory(&root, &args.output)
            .with_context(|| format!("publishing package to {}", args.output.display()))?;
    }
    if ctx.out.text {
        if args.dry_run {
            print!("{}", changes.render());
        } else {
            println!("Wrote package to {}", args.output.display());
        }
    } else {
        ctx.out.json_value(&json!({
            "output": args.output,
            "compared": compared,
            "changed": changed,
            "append_entries": append.count(),
            "changes_ini": changes.render(),
            "dry_run": args.dry_run,
        }))?;
    }
    Ok(exit::OK)
}

fn discover_loose_resources(base: &Index, modified: &Index) -> Result<Vec<String>> {
    let mut candidates = BTreeSet::new();
    for index in [base, modified] {
        let mut names = BTreeSet::new();
        for resource in &index.resources {
            if matches!(
                index.source(resource).kind,
                SourceKind::Override | SourceKind::TalkTable
            ) {
                let name = resource.filename();
                ensure!(
                    names.insert(name.clone()),
                    "{} contains multiple loose copies of {name}",
                    index.root.display()
                );
            }
        }
        candidates.extend(names);
    }
    Ok(candidates.into_iter().collect())
}
