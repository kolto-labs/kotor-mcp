//! Build a TSLPatcher package for selected effective resources.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
};

use anyhow::{bail, ensure, Context, Result};
use kotor_diff::changes::{install::InstallFile, ChangesIni};
use kq_edit::{install::publish_new_directory, Doc};
use kq_index::{Index, Resource, SourceKind};
use odyssey_formats::{
    gff::{FieldValue, GffStruct},
    tlk::TlkFile,
};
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
    /// Compare resources inside this .mod archive in both installations. Repeat for more archives.
    #[arg(long)]
    module: Vec<String>,
    /// Discover resources in both installations within the selected scope.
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

    let mut seen_modules = BTreeSet::new();
    let mut modules = Vec::new();
    for name in &args.module {
        ensure!(
            seen_modules.insert(name.to_ascii_lowercase()),
            "{name} was selected twice"
        );
        modules.push(module_resources(&base, &modified, name)?);
    }
    let mut selected = Vec::new();
    if modules.is_empty() {
        let resources = if args.scan {
            discover_loose_resources(&base, &modified)?
        } else {
            args.resource.clone()
        };
        selected.extend(resources.into_iter().map(|file| (None, file)));
    } else {
        for (index, (_, before, after)) in modules.iter().enumerate() {
            let resources = if args.scan {
                before
                    .keys()
                    .chain(after.keys())
                    .cloned()
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect()
            } else {
                args.resource.clone()
            };
            selected.extend(resources.into_iter().map(|file| (Some(index), file)));
        }
    }
    let mut compared = BTreeSet::new();
    let mut changed = BTreeSet::new();
    let mut copies = Vec::new();
    let mut module_copies: BTreeMap<usize, Vec<(InstallFile, Vec<u8>)>> = BTreeMap::new();
    let mut changes = ChangesIni::new();
    let mut append = TlkFile::new_file();
    for (module, spec) in &selected {
        if let Some(scope) = *module {
            let (destination, before, after) = &modules[scope];
            let file = spec.to_ascii_lowercase();
            let (label, section_name) = if modules.len() == 1 {
                (file.clone(), file.clone())
            } else {
                (
                    format!("{destination}\\{file}"),
                    format!("mod-{scope}-{file}"),
                )
            };
            ensure!(compared.insert(label.clone()), "{label} was selected twice");
            let (earlier, later) = match (before.get(&file), after.get(&file)) {
                (Some(earlier), Some(later)) => (*earlier, *later),
                (None, Some(later)) => {
                    later.restype.extension().with_context(|| {
                        format!("{file}: unknown resource type in {destination}")
                    })?;
                    module_copies
                        .entry(scope)
                        .or_default()
                        .push((InstallFile::keep(file), read::read(&modified, later)?));
                    changed.insert(label);
                    continue;
                }
                (Some(_), None) => {
                    bail!("{file}: removing a resource from {destination} is not supported")
                }
                (None, None) => {
                    bail!("{file}: resource is absent from {destination} in both installations")
                }
            };
            let older = read::read(&base, earlier)?;
            let newer = read::read(&modified, later)?;
            if older == newer {
                continue;
            }
            let extension = later
                .restype
                .extension()
                .with_context(|| format!("{file}: unknown resource type in {destination}"))?;
            if is_model_asset(extension) {
                module_copies
                    .entry(scope)
                    .or_default()
                    .push((InstallFile::replace(file), newer));
                changed.insert(label);
                continue;
            }
            let (Doc::Gff(before), Doc::Gff(after)) = (
                Doc::parse(&older, extension, &file)?,
                Doc::parse(&newer, extension, &file)?,
            ) else {
                bail!("{file}: only GFF edits and model or texture replacements are supported inside {destination}");
            };
            ensure!(
                before.file_type == after.file_type && before.file_version == after.file_version,
                "{file}: a TSLPatcher edit cannot change the GFF header"
            );
            validate_module_edit(&before.root, &after.root, &label)?;
            changes.add_gff(&section_name, &before, &after);
            if let Some(section) = changes
                .sections_mut()
                .iter_mut()
                .find(|section| section.name == section_name)
            {
                section
                    .entries
                    .insert(0, ("!Destination".into(), destination.clone()));
                if modules.len() > 1 {
                    section
                        .entries
                        .insert(1, ("!SourceFile".into(), file.clone()));
                    section.entries.insert(2, ("!SaveAs".into(), file));
                }
                changed.insert(label);
            }
            continue;
        }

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
            copies.push((InstallFile::keep(file), newer));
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
        if source == SourceKind::Override && is_model_asset(ext) {
            changed.insert(file.clone());
            copies.push((InstallFile::replace(file), newer));
            continue;
        }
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
    let files: Vec<_> = copies.iter().map(|(file, _)| file.clone()).collect();
    changes.add_install("override", &files);
    for (scope, copies) in &module_copies {
        let source_folder = format!("module-{scope}");
        let files: Vec<_> = copies.iter().map(|(file, _)| file.clone()).collect();
        let section_index = changes.sections_mut().len();
        changes.add_install(&modules[*scope].0, &files);
        // Each module gets its own sources, even when another module adds the same ResRef.
        changes.sections_mut()[section_index]
            .entries
            .insert(0, ("!SourceFolder".into(), source_folder));
    }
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
            fs::write(data.join(&file.name), bytes)?;
        }
        for (scope, copies) in &module_copies {
            let source = data.join(format!("module-{scope}"));
            fs::create_dir(&source)?;
            for (file, bytes) in copies {
                fs::write(source.join(&file.name), bytes)?;
            }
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

fn is_model_asset(extension: &str) -> bool {
    matches!(extension, "mdl" | "mdx" | "tga" | "tpc" | "txi")
}

// The shared diff reports deleted fields and list entries. Existing field
// types, struct IDs and localized substring removals need checking too.
fn validate_module_edit(before: &GffStruct, after: &GffStruct, path: &str) -> Result<()> {
    ensure!(
        before.type_id == after.type_id,
        "{path}: a TSLPatcher edit cannot change an existing struct ID"
    );
    for field in before.fields() {
        let label = field.label();
        let Some(updated) = after.field(&label) else {
            continue;
        };
        let field_path = format!("{path}/{label}");
        ensure!(
            field.type_code() == updated.type_code(),
            "{field_path}: a TSLPatcher edit cannot change an existing field type"
        );
        match (&field.value, &updated.value) {
            (FieldValue::Struct(before), FieldValue::Struct(after)) => {
                validate_module_edit(before, after, &field_path)?;
            }
            (FieldValue::List(before), FieldValue::List(after)) => {
                for (index, (before, after)) in before.iter().zip(after).enumerate() {
                    validate_module_edit(before, after, &format!("{field_path}/{index}"))?;
                }
            }
            (FieldValue::ExoLocString(before), FieldValue::ExoLocString(after)) => ensure!(
                before.substrings.iter().all(|old| after
                    .substrings
                    .iter()
                    .any(|new| old.string_id == new.string_id)),
                "{field_path}: a TSLPatcher edit cannot remove a localized substring"
            ),
            _ => {}
        }
    }
    Ok(())
}

type ArchiveResources<'a> = BTreeMap<String, &'a Resource>;

fn module_resources<'a>(
    base: &'a Index,
    modified: &'a Index,
    name: &str,
) -> Result<(String, ArchiveResources<'a>, ArchiveResources<'a>)> {
    ensure!(
        name.to_ascii_lowercase().ends_with(".mod")
            && !name.starts_with('.')
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte)),
        "select a module archive by filename, such as study.mod"
    );

    fn collect<'a>(index: &'a Index, name: &str) -> Result<(&'a str, ArchiveResources<'a>)> {
        let mut matching = index.sources.iter().enumerate().filter(|(_, source)| {
            source.kind == SourceKind::ModuleMod && source.label.eq_ignore_ascii_case(name)
        });
        let (source_id, source) = matching.next().with_context(|| {
            format!("no module archive named {name} in {}", index.root.display())
        })?;
        ensure!(
            matching.next().is_none(),
            "{} contains multiple module archives named {name}",
            index.root.display()
        );
        let mut resources = BTreeMap::new();
        for resource in index
            .resources
            .iter()
            .filter(|entry| entry.source as usize == source_id)
        {
            let file = resource.filename().to_ascii_lowercase();
            ensure!(
                !file.starts_with('.')
                    && file
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte)),
                "unsupported resource filename {file} inside {name}"
            );
            ensure!(
                resources.insert(file.clone(), resource).is_none(),
                "{} contains multiple copies of {file} inside {name}",
                index.root.display()
            );
        }
        Ok((&source.label, resources))
    }

    let (base_name, before) = collect(base, name)?;
    let (_, after) = collect(modified, name)?;
    Ok((format!("Modules\\{base_name}"), before, after))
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
