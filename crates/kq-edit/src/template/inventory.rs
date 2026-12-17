//! Project an installation index into names-only template inputs.
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use kq_index::{Game, Index, RootKind, SourceKind};
use serde::Serialize;

use crate::{EditError, Result};

use super::retail_layout::{portable_member, portable_segment};

/// The names-only subset accepted by `init-game --layout`.
#[derive(Debug, Serialize)]
pub struct IndexedLayout {
    pub game: Game,
    pub files: Vec<String>,
    pub capsule_members: BTreeMap<String, BTreeSet<String>>,
    pub bif_members: BTreeMap<String, BTreeSet<String>>,
}

/// Capture indexed file paths and physical archive members. No payloads are read.
pub fn capture_indexed_layout(index: &Index) -> Result<IndexedLayout> {
    if index.kind != RootKind::Install {
        return Err(EditError::Schema(
            "install-layout requires a KotOR installation".into(),
        ));
    }
    let mut files = BTreeMap::new();
    let mut capsule_members = BTreeMap::<String, BTreeSet<String>>::new();
    let mut bif_members = BTreeMap::<String, BTreeSet<String>>::new();
    let mut populated_bifs = BTreeSet::new();
    let paths: Vec<String> = index
        .files
        .iter()
        .map(|file| {
            let relative = file.strip_prefix(&index.root).map_err(|_| {
                invalid(
                    &file.display().to_string(),
                    "indexed path is outside the installation",
                )
            })?;
            portable_path(relative)
        })
        .collect::<Result<_>>()?;

    record_path(&mut files, "chitin.key")?;
    for path in &paths {
        record_path(&mut files, path)?;
    }

    for resource in &index.resources {
        let kind = index.source(resource).kind;
        let members = match kind {
            SourceKind::Chitin => {
                populated_bifs.insert(resource.source as usize);
                &mut bif_members
            }
            SourceKind::ModuleMod
            | SourceKind::ModuleRim
            | SourceKind::Lips
            | SourceKind::TexturePack
            | SourceKind::Rims => &mut capsule_members,
            _ => continue,
        };
        let member = resource.filename();
        if !portable_member(&member, &resource.resref, kind == SourceKind::Chitin) {
            return Err(invalid(
                &member,
                "expected a portable Odyssey resource name",
            ));
        }
        members
            .entry(paths[resource.file as usize].clone())
            .or_default()
            .insert(member);
    }

    for (id, source) in index.sources.iter().enumerate() {
        if source.kind == SourceKind::Chitin && !populated_bifs.contains(&id) {
            let label = source.label.replace('\\', "/");
            let path = portable_path(Path::new(&label))?;
            record_path(&mut files, &path)?;
            bif_members.entry(path).or_default();
        }
    }

    Ok(IndexedLayout {
        game: index.game,
        files: files.into_values().collect(),
        capsule_members,
        bif_members,
    })
}

fn portable_path(path: &Path) -> Result<String> {
    let invalid_path = || {
        invalid(
            &path.display().to_string(),
            "expected a portable root-relative file path",
        )
    };
    let mut parts = Vec::new();
    for component in path.components() {
        let std::path::Component::Normal(part) = component else {
            return Err(invalid_path());
        };
        parts.push(
            part.to_str()
                .filter(|part| portable_segment(part))
                .ok_or_else(invalid_path)?,
        );
    }
    let relative = parts.join("/");
    if relative.is_empty() || relative.len() > 240 {
        return Err(invalid_path());
    }
    Ok(relative)
}

fn record_path(files: &mut BTreeMap<String, String>, path: &str) -> Result<()> {
    let existing = files
        .entry(path.to_ascii_lowercase())
        .or_insert_with(|| path.to_owned());
    if existing != path {
        return Err(invalid(path, "path differs from another file only by case"));
    }
    Ok(())
}

fn invalid(path: &str, message: &str) -> EditError {
    EditError::InvalidPath {
        path: path.into(),
        message: message.into(),
    }
}
