//! Project an installation index into names-only template inputs.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use kq_index::{index::build_capsule, read_resource, Game, Index, Resource, RootKind, SourceKind};
use odyssey_formats::twoda::TwoDaFile;
use serde::Serialize;

use crate::{EditError, Result};

use super::retail_layout::{portable_member, portable_segment, TableShape};
use super::STARTER_CURSOR_BIF;

/// The names-only subset accepted by `init-game --layout`.
#[derive(Debug, Serialize)]
pub struct IndexedLayout {
    pub game: Game,
    pub files: Vec<String>,
    pub capsule_members: BTreeMap<String, BTreeSet<String>>,
    pub bif_members: BTreeMap<String, BTreeSet<String>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub bif_table_shapes: BTreeMap<String, TableShape>,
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
        let member = inventory_member(resource, kind == SourceKind::Chitin)?;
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

    // Root-level capsules such as patch.erf are physical install inputs even
    // when they are outside the game's normal resource resolution index.
    for entry in fs::read_dir(&index.root)? {
        let entry = entry?;
        let filename = entry.file_name();
        let path = Path::new(&filename);
        let extension = path.extension().and_then(|extension| extension.to_str());
        if !entry.file_type()?.is_file()
            || extension.is_none_or(|extension| {
                crate::doc::archive_kind(&extension.to_ascii_lowercase()).is_none()
            })
        {
            continue;
        }
        let relative = portable_path(path)?;
        record_path(&mut files, &relative)?;
        let capsule = build_capsule(&entry.path())?;
        let members = capsule_members.entry(relative).or_default();
        for resource in &capsule.resources {
            members.insert(inventory_member(resource, false)?);
        }
    }

    Ok(IndexedLayout {
        game: index.game,
        files: files.into_values().collect(),
        capsule_members,
        bif_members,
        bif_table_shapes: BTreeMap::new(),
    })
}

fn inventory_member(resource: &Resource, is_bif: bool) -> Result<String> {
    let member = resource.filename();
    if !portable_member(&member, &resource.resref, is_bif) {
        return Err(invalid(
            &member,
            "expected a portable Odyssey resource name",
        ));
    }
    Ok(member)
}

/// Capture physical KEY/BIF 2DA headers and row labels without exporting cells.
pub fn capture_indexed_layout_with_table_shapes(index: &Index) -> Result<IndexedLayout> {
    let mut layout = capture_indexed_layout(index)?;
    for resource in &index.resources {
        if index.source(resource).kind != SourceKind::Chitin
            || resource.restype.extension() != Some("2da")
            || index
                .rel_file(resource)
                .eq_ignore_ascii_case(STARTER_CURSOR_BIF)
        {
            continue;
        }
        let name = resource.filename();
        let locator = index.virt_path(resource);
        let bytes = read_resource(index, resource)?;
        let tabbed = kq_format::twoda::nul_separators_as_tabs(&bytes);
        let table = TwoDaFile::parse(tabbed.as_deref().unwrap_or(&bytes), &locator)?;
        let shape = TableShape {
            columns: (0..table.column_count())
                .map(|i| table.column_label(i).map(str::to_owned))
                .collect::<std::result::Result<_, _>>()?,
            row_labels: (0..table.row_count())
                .map(|i| table.row_label(i).map(str::to_owned))
                .collect::<std::result::Result<_, _>>()?,
            cells: Vec::new(),
        };
        shape.validate(&locator)?;
        if layout.bif_table_shapes.insert(name, shape).is_some() {
            return Err(invalid(&locator, "duplicate KEY/BIF 2DA identity"));
        }
    }
    Ok(layout)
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
