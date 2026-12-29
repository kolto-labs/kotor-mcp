//! Project an installation index into names-only template inputs.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::Path;

use kq_index::{index::native_capsule_entries, read_resource, Game, Index, RootKind, SourceKind};
use odyssey_formats::gff::{FieldValue, GffFile, GffParseOptions};
use odyssey_formats::lyt::LytFile;
use odyssey_formats::tlk::TlkFile;
use odyssey_formats::twoda::TwoDaFile;
use odyssey_formats::vis::VisFile;
use serde::Serialize;
use serde_json::Value as JsonValue;

use crate::{EditError, Result};

use super::retail_layout::{
    portable_member, portable_segment, GffFieldCardinality, ResourceCardinality, TableShape,
    TalkTableShape, EMPTY_ROOM,
};
use super::{camera_model, STARTER_CURSOR_BIF, STARTER_MODULE};

/// The names-only subset accepted by `init-game --layout`.
#[derive(Debug, Serialize)]
pub struct IndexedLayout {
    pub game: Game,
    pub files: Vec<String>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub riff_mp3_files: BTreeSet<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub loose_camera_models: BTreeMap<String, Vec<String>>,
    /// Sorted physical directory entries, retaining repeated names.
    pub capsule_members: BTreeMap<String, Vec<String>>,
    /// Sorted KEY entries associated with each BIF, retaining repeated names.
    pub bif_members: BTreeMap<String, Vec<String>>,
    /// Exact structural counts and integer fields for every indexed GFF
    /// resource. These are compared by the clean-room template verifier so a
    /// names-only projection cannot silently change the shape of a resource.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub resource_cardinalities: BTreeMap<String, ResourceCardinality>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub bif_table_shapes: BTreeMap<String, TableShape>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub bif_room_layouts: BTreeMap<String, Vec<String>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub bif_visibility_rooms: BTreeMap<String, Vec<String>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub loose_room_shapes: BTreeMap<String, Vec<String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bif_missing_room_resources: Vec<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub capsule_area_rooms: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub capsule_room_layouts: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub capsule_visibility_rooms: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dialog_tlk: Option<TalkTableShape>,
}

/// Capture indexed file paths and physical archive members. No payloads are read.
pub fn capture_indexed_layout(index: &Index) -> Result<IndexedLayout> {
    if index.kind != RootKind::Install {
        return Err(EditError::Schema(
            "install-layout requires a KotOR installation".into(),
        ));
    }
    let install = kq_index::discover::open(&index.root)?;
    let mut files = BTreeMap::new();
    let mut capsule_members = BTreeMap::<String, Vec<String>>::new();
    let mut bif_members = BTreeMap::<String, Vec<String>>::new();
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

    let chitin = install
        .chitin
        .strip_prefix(&install.root)
        .map_err(|_| invalid("chitin.key", "KEY path is outside the installation"))?;
    record_path(&mut files, &portable_path(chitin)?)?;
    for path in &paths {
        record_path(&mut files, path)?;
    }

    for resource in &index.resources {
        if index.source(resource).kind != SourceKind::Chitin {
            continue;
        }
        populated_bifs.insert(resource.source as usize);
        let member = inventory_member(resource.filename(), &resource.resref, true)?;
        bif_members
            .entry(paths[resource.file as usize].clone())
            .or_default()
            .push(member);
    }

    for (id, source) in index.sources.iter().enumerate() {
        if source.kind == SourceKind::Chitin && !populated_bifs.contains(&id) {
            let label = source.label.replace('\\', "/");
            let path = portable_path(Path::new(&label))?;
            record_path(&mut files, &path)?;
            bif_members.entry(path).or_default();
        }
    }

    for members in bif_members.values_mut() {
        members.sort_unstable();
    }

    // Discover physical capsules directly so valid empty archives and
    // root-level capsules such as patch.erf are included in the layout.
    for folder in [
        Some(install.root.as_path()),
        install.modules.as_deref(),
        install.lips.as_deref(),
        install.texturepacks.as_deref(),
        install.rims.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        for entry in fs::read_dir(folder)? {
            let path = entry?.path();
            let extension = path.extension().and_then(|extension| extension.to_str());
            if extension.is_none_or(|extension| {
                crate::doc::archive_kind(&extension.to_ascii_lowercase()).is_none()
            }) || !path.is_file()
            {
                continue;
            }
            let relative = path.strip_prefix(&install.root).map_err(|_| {
                invalid(
                    &path.display().to_string(),
                    "capsule is outside the installation",
                )
            })?;
            let relative = portable_path(relative)?;
            record_path(&mut files, &relative)?;
            capsule_members.insert(relative, capture_capsule(&path)?);
        }
    }

    Ok(IndexedLayout {
        game: index.game,
        files: files.into_values().collect(),
        riff_mp3_files: BTreeSet::new(),
        loose_camera_models: BTreeMap::new(),
        capsule_members,
        bif_members,
        resource_cardinalities: capture_resource_cardinalities(index)?,
        bif_table_shapes: BTreeMap::new(),
        bif_room_layouts: BTreeMap::new(),
        bif_visibility_rooms: BTreeMap::new(),
        loose_room_shapes: BTreeMap::new(),
        bif_missing_room_resources: Vec::new(),
        capsule_area_rooms: BTreeMap::new(),
        capsule_room_layouts: BTreeMap::new(),
        capsule_visibility_rooms: BTreeMap::new(),
        dialog_tlk: None,
    })
}

/// Capture the structural portions of indexed GFF resources without retaining
/// their payloads. Paths use a stable JSON-style notation such as
/// `/Root/FileList[0]/ResRef`, and resource keys use the install-relative
/// virtual path that also names archive members in the layout projection.
fn capture_resource_cardinalities(index: &Index) -> Result<BTreeMap<String, ResourceCardinality>> {
    let mut result = BTreeMap::new();
    for resource in &index.resources {
        let bytes = read_resource(index, resource)?;
        if !looks_like_gff(&bytes) {
            continue;
        }
        let locator = index.virt_path(resource);
        let file = GffFile::parse_with(&bytes, &locator, GffParseOptions::lenient())?;
        let mut cardinality = ResourceCardinality {
            gff_lists: BTreeMap::new(),
            gff_fields: BTreeMap::new(),
        };
        capture_gff_struct(&file.root, "/Root", &mut cardinality);
        if result.insert(locator.clone(), cardinality).is_some() {
            return Err(invalid(&locator, "duplicate GFF resource identity"));
        }
    }
    Ok(result)
}

fn looks_like_gff(bytes: &[u8]) -> bool {
    bytes.len() >= 8 && matches!(&bytes[4..8], b"V3.2" | b"V3.3")
}

fn capture_gff_struct(
    structure: &odyssey_formats::gff::GffStruct,
    path: &str,
    cardinality: &mut ResourceCardinality,
) {
    for field in structure.fields() {
        let field_path = format!("{path}/{}", field.label());
        match &field.value {
            FieldValue::List(rows) => {
                cardinality.gff_lists.insert(field_path.clone(), rows.len());
                for (index, row) in rows.iter().enumerate() {
                    capture_gff_struct(row, &format!("{field_path}[{index}]"), cardinality);
                }
            }
            FieldValue::Struct(child) => capture_gff_struct(child, &field_path, cardinality),
            value => {
                if let Some(field_type) = integer_field_type(value) {
                    cardinality.gff_fields.insert(
                        field_path,
                        GffFieldCardinality {
                            field_type: field_type.to_string(),
                            value: integer_field_value(value),
                        },
                    );
                }
            }
        }
    }
}

fn integer_field_type(value: &FieldValue) -> Option<&'static str> {
    Some(match value {
        FieldValue::Byte(_) => "Byte",
        FieldValue::Char(_) => "Char",
        FieldValue::Word(_) => "Word",
        FieldValue::Short(_) => "Short",
        FieldValue::Dword(_) => "Dword",
        FieldValue::Int(_) => "Int",
        FieldValue::Dword64(_) => "Dword64",
        FieldValue::Int64(_) => "Int64",
        FieldValue::StrRef { .. } => "StrRef",
        _ => return None,
    })
}

fn integer_field_value(value: &FieldValue) -> JsonValue {
    match value {
        FieldValue::Byte(value) => serde_json::json!(*value),
        FieldValue::Char(value) => serde_json::json!(*value),
        FieldValue::Word(value) => serde_json::json!(*value),
        FieldValue::Short(value) => serde_json::json!(*value),
        FieldValue::Dword(value) => serde_json::json!(*value),
        FieldValue::Int(value) => serde_json::json!(*value),
        FieldValue::Dword64(value) => serde_json::json!(u64::from_le_bytes(*value)),
        FieldValue::Int64(value) => serde_json::json!(*value),
        FieldValue::StrRef { value, .. } => serde_json::json!(*value),
        _ => unreachable!("integer_field_value called for non-integer GFF field"),
    }
}

/// Include regular files that the resource index does not track.
pub fn capture_all_file_paths(index: &Index, layout: &mut IndexedLayout) -> Result<()> {
    let mut files = BTreeMap::new();
    for path in &layout.files {
        record_path(&mut files, path)?;
    }
    let mut pending = vec![index.root.clone()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let path = entry.path();
            let kind = entry.file_type()?;
            if kind.is_dir() {
                pending.push(path);
                continue;
            }
            let relative = path.strip_prefix(&index.root).map_err(|_| {
                invalid(
                    &path.display().to_string(),
                    "path is outside the installation",
                )
            })?;
            let portable = portable_path(relative)?;
            if !kind.is_file() {
                return Err(invalid(
                    &portable,
                    "the full file inventory requires regular files and directories",
                ));
            }
            record_path(&mut files, &portable)?;
        }
    }
    layout.files = files.into_values().collect();
    Ok(())
}

/// Find listed MP3 files whose MPEG frames are wrapped in RIFF/WAVE.
pub fn capture_audio_shapes(index: &Index, layout: &mut IndexedLayout) -> Result<()> {
    const WAVE_FORMAT_MPEGLAYER3: u16 = 0x0055;

    for path in &layout.files {
        let relative = Path::new(path);
        if !relative
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("mp3"))
        {
            continue;
        }
        let absolute = index.root.join(relative);
        let mut file = fs::File::open(&absolute)?;
        let mut bytes = Vec::with_capacity(12);
        (&mut file).take(12).read_to_end(&mut bytes)?;
        if !bytes.starts_with(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
            continue;
        }
        file.read_to_end(&mut bytes)?;
        let info = kq_format::wav::read(&bytes, &absolute)
            .map_err(|error| invalid(path, &error.to_string()))?;
        if info.encoding == Some(WAVE_FORMAT_MPEGLAYER3) {
            layout.riff_mp3_files.insert(path.clone());
        }
    }
    Ok(())
}

/// Capture only the entry count of the installation's master talk table.
pub fn capture_talk_table_shape(index: &Index, layout: &mut IndexedLayout) -> Result<()> {
    let path = kq_index::discover::child(&index.root, "dialog.tlk").ok_or_else(|| {
        invalid(
            "dialog.tlk",
            "master talk table is missing from the installation root",
        )
    })?;
    let table = TlkFile::parse(&fs::read(&path)?, &path.to_string_lossy())?;
    let shape = TalkTableShape {
        entry_count: u32::try_from(table.entries().len())
            .map_err(|_| invalid("dialog.tlk", "entry count exceeds the native limit"))?,
        entries: Vec::new(),
    };
    shape.plan()?;
    layout.dialog_tlk = Some(shape);
    Ok(())
}

fn capture_capsule(path: &Path) -> Result<Vec<String>> {
    let mut members = native_capsule_entries(path)?
        .into_iter()
        .map(|entry| inventory_member(entry.filename(), &entry.resref, false))
        .collect::<Result<Vec<_>>>()?;
    members.sort_unstable();
    Ok(members)
}

fn inventory_member(member: String, resref: &str, is_bif: bool) -> Result<String> {
    if !portable_member(&member, resref, is_bif) {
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

/// Capture room names and ordering without coordinates, hooks, visibility edges, or area settings.
pub fn capture_room_shapes(index: &Index, layout: &mut IndexedLayout) -> Result<()> {
    for resource in &index.resources {
        let extension = resource.restype.extension();
        let source = index.source(resource).kind;
        let locator = || index.virt_path(resource);
        let invalid_format =
            |error: odyssey_formats::error::PatchError| invalid(&locator(), &error.to_string());
        let (directory, names) = match (source, extension) {
            (SourceKind::Chitin | SourceKind::Override, Some(ext @ ("lyt" | "vis"))) => {
                let bytes = read_resource(index, resource)?;
                let names = if ext == "lyt" {
                    let (lyt, _) = LytFile::parse_compatible(&bytes).map_err(invalid_format)?;
                    lyt.rooms.into_iter().map(|room| room.model).collect()
                } else {
                    let (vis, _) = VisFile::parse_compatible(&bytes).map_err(invalid_format)?;
                    vis.rooms.into_keys().collect()
                };
                if source == SourceKind::Override {
                    let relative =
                        index
                            .file(resource)
                            .strip_prefix(&index.root)
                            .map_err(|_| {
                                invalid(&locator(), "room file is outside the installation")
                            })?;
                    let path = portable_path(relative)?;
                    if layout.loose_room_shapes.insert(path, names).is_some() {
                        return Err(invalid(&locator(), "duplicate loose room shape"));
                    }
                    continue;
                }
                let directory = if ext == "lyt" {
                    &mut layout.bif_room_layouts
                } else {
                    &mut layout.bif_visibility_rooms
                };
                (directory, names)
            }
            (SourceKind::ModuleRim | SourceKind::ModuleMod, Some("lyt" | "vis")) => {
                let relative = index
                    .file(resource)
                    .strip_prefix(&index.root)
                    .map_err(|_| invalid(&locator(), "room archive is outside the installation"))?;
                let path = portable_path(relative)?;
                if path.eq_ignore_ascii_case(STARTER_MODULE) {
                    continue;
                }
                let bytes = read_resource(index, resource)?;
                let (shapes, names) = if extension == Some("lyt") {
                    let (lyt, _) = LytFile::parse_compatible(&bytes).map_err(invalid_format)?;
                    (
                        &mut layout.capsule_room_layouts,
                        lyt.rooms.into_iter().map(|room| room.model).collect(),
                    )
                } else {
                    let (vis, _) = VisFile::parse_compatible(&bytes).map_err(invalid_format)?;
                    (
                        &mut layout.capsule_visibility_rooms,
                        vis.rooms.into_keys().collect(),
                    )
                };
                if shapes
                    .entry(path)
                    .or_default()
                    .insert(resource.filename(), names)
                    .is_some()
                {
                    return Err(invalid(&locator(), "duplicate capsule room shape"));
                }
                continue;
            }
            (SourceKind::ModuleRim | SourceKind::ModuleMod, Some("are")) => {
                let relative = index
                    .file(resource)
                    .strip_prefix(&index.root)
                    .map_err(|_| invalid(&locator(), "area archive is outside the installation"))?;
                let path = portable_path(relative)?;
                if path.eq_ignore_ascii_case(STARTER_MODULE) {
                    continue;
                }
                let label = locator();
                let bytes = read_resource(index, resource)?;
                let area = GffFile::parse_with(&bytes, &label, GffParseOptions::lenient())?;
                if area.type_name().trim() != "ARE" {
                    return Err(invalid(&label, "expected a native ARE"));
                }
                let rooms = match area.root.field("Rooms").map(|field| &field.value) {
                    Some(FieldValue::List(rooms)) => rooms.as_slice(),
                    None => &[],
                    _ => return Err(invalid(&label, "expected an ARE Rooms list")),
                };
                let names = rooms
                    .iter()
                    .map(
                        |room| match room.field("RoomName").map(|field| &field.value) {
                            Some(FieldValue::ExoString(name)) => Ok(name.clone()),
                            _ => Err(invalid(
                                &label,
                                "expected a room name in the ARE Rooms list",
                            )),
                        },
                    )
                    .collect::<Result<_>>()?;
                if layout
                    .capsule_area_rooms
                    .entry(path)
                    .or_default()
                    .insert(resource.filename(), names)
                    .is_some()
                {
                    return Err(invalid(&label, "duplicate ARE room shape"));
                }
                continue;
            }
            _ => continue,
        };
        if directory.insert(resource.resref.clone(), names).is_some() {
            return Err(invalid(&locator(), "duplicate KEY/BIF room shape"));
        }
    }
    let listed: BTreeSet<_> = layout
        .bif_members
        .values()
        .flatten()
        .map(|name| name.to_ascii_lowercase())
        .collect();
    let missing: BTreeSet<_> = layout
        .bif_room_layouts
        .values()
        .flatten()
        .filter(|room| room.as_str() != EMPTY_ROOM)
        .flat_map(|room| {
            let name = room.to_ascii_lowercase();
            ["mdl", "mdx", "wok"].map(|ext| format!("{name}.{ext}"))
        })
        .filter(|name| !listed.contains(name))
        .collect();
    layout.bif_missing_room_resources = missing.into_iter().collect();
    Ok(())
}

/// Capture clip names from camera models with no indexed MDX companion.
pub fn capture_camera_model_shapes(index: &Index, layout: &mut IndexedLayout) -> Result<()> {
    let companions: BTreeSet<_> = index
        .resources
        .iter()
        .filter(|resource| resource.restype.extension() == Some("mdx"))
        .map(|resource| resource.resref.to_ascii_lowercase())
        .collect();
    for resource in &index.resources {
        if index.source(resource).kind != SourceKind::Override
            || resource.restype.extension() != Some("mdl")
            || companions.contains(&resource.resref.to_ascii_lowercase())
        {
            continue;
        }
        let file = index.file(resource);
        let relative = file.strip_prefix(&index.root).map_err(|_| {
            invalid(
                &index.virt_path(resource),
                "model is outside the installation",
            )
        })?;
        let path = portable_path(relative)?;
        let Some(name) = super::retail_layout::override_model_name(&path) else {
            continue;
        };
        let bytes = read_resource(index, resource)?;
        if let Some(clips) = camera_model::capture(&bytes, file, name) {
            layout.loose_camera_models.insert(path, clips);
        }
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_capsule_retains_repeated_physical_entries() {
        let fixture = tempfile::tempdir().unwrap();
        let path = fixture.path().join("repeated.rim");
        let names = ["sound", "Sound", "sound"];
        let restype = kq_format::restype::ResType::from_extension("uts").unwrap();
        let directory_start = 120_u32;
        let payload_start = directory_start + 32 * names.len() as u32;
        let mut rim = Vec::from(&b"RIM V1.0"[..]);
        rim.extend(0_u32.to_le_bytes());
        rim.extend((names.len() as u32).to_le_bytes());
        rim.extend(directory_start.to_le_bytes());
        rim.resize(directory_start as usize, 0);
        for (index, name) in names.into_iter().enumerate() {
            let mut resref = [0; 16];
            resref[..name.len()].copy_from_slice(name.as_bytes());
            rim.extend(resref);
            rim.extend(u32::from(restype.0).to_le_bytes());
            rim.extend((index as u32).to_le_bytes());
            rim.extend((payload_start + index as u32).to_le_bytes());
            rim.extend(1_u32.to_le_bytes());
        }
        rim.extend([0; 3]);
        fs::write(&path, rim).unwrap();

        assert_eq!(
            capture_capsule(&path).unwrap(),
            ["Sound.uts", "sound.uts", "sound.uts"]
        );
    }

    #[test]
    fn resource_cardinality_json_uses_stable_contract() {
        let mut gff_fields = BTreeMap::new();
        gff_fields.insert(
            "/Root/FileN".to_string(),
            GffFieldCardinality {
                field_type: "Int".to_string(),
                value: serde_json::json!(3),
            },
        );
        let mut resource_cardinalities = BTreeMap::new();
        resource_cardinalities.insert(
            "modules/study.mod/module.ifo".to_string(),
            ResourceCardinality {
                gff_lists: BTreeMap::from([(String::from("/Root/FileList"), 3)]),
                gff_fields,
            },
        );

        let encoded = serde_json::to_value(&resource_cardinalities).unwrap();
        assert_eq!(
            encoded["modules/study.mod/module.ifo"]["gff_lists"]["/Root/FileList"],
            serde_json::json!(3)
        );
        assert_eq!(
            encoded["modules/study.mod/module.ifo"]["gff_fields"]["/Root/FileN"],
            serde_json::json!({"type": "Int", "value": 3})
        );
    }
}
