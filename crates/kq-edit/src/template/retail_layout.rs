//! Materialize original resources from an edition-specific list of stock paths.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use kq_format::ltr::LETTERS;
use kq_format::ResType;
use odyssey_formats::erf::{ErfFile, Resource};
use odyssey_formats::gff::{FieldValue, GffFile, GffParseOptions, GffStruct};
use odyssey_formats::{
    lip::{Keyframe, LipFile, Shape},
    ltr::{Alphabet, Context, LtrFile, Position},
    lyt::{LytFile, Placement},
    text::string_to_resref,
    twoda,
    vis::VisFile,
};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use super::{encounter, fixture_files, gui, menu, scene, Game};
use crate::{dialogue::DialogueShape, new_doc, EditError, Result};

/// Names only. The generator never opens a retail installation.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetailLayout {
    pub game: Game,
    pub files: Vec<String>,
    #[serde(default)]
    pub loose_camera_models: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub bmp_sizes: BTreeMap<String, [u16; 2]>,
    #[serde(default)]
    pub riff_mp3_files: BTreeSet<String>,
    #[serde(default)]
    pub capsule_members: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub capsule_area_rooms: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    #[serde(default)]
    pub capsule_room_layouts: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    #[serde(default)]
    pub capsule_visibility_rooms: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    #[serde(default)]
    pub capsule_git_instances: BTreeMap<String, BTreeMap<String, GitInstances>>,
    #[serde(default)]
    pub capsule_dialogues: BTreeMap<String, BTreeMap<String, DialogueShape>>,
    #[serde(default)]
    pub bif_dialogues: BTreeMap<String, DialogueShape>,
    #[serde(default)]
    pub bif_members: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub resource_cardinalities: BTreeMap<String, ResourceCardinality>,
    #[serde(default)]
    pub bif_table_shapes: BTreeMap<String, TableShape>,
    #[serde(default)]
    pub bif_room_layouts: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub bif_visibility_rooms: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub loose_room_shapes: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub bif_missing_room_resources: Vec<String>,
    #[serde(default)]
    pub dialog_tlk: Option<TalkTableShape>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ResourceCardinality {
    pub gff_lists: BTreeMap<String, usize>,
    pub gff_fields: BTreeMap<String, GffFieldCardinality>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct GffFieldCardinality {
    #[serde(rename = "type")]
    pub field_type: String,
    pub value: JsonValue,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TableShape {
    pub columns: Vec<String>,
    pub row_labels: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cells: Vec<TableCell>,
}

/// One authored value at a zero-based row index and a named column.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TableCell {
    pub row: usize,
    pub column: String,
    pub value: String,
}

impl TableShape {
    fn fill_starter_row(&mut self, row: usize, fields: &[(&str, &str)]) {
        for &(column, value) in fields {
            if !self
                .columns
                .iter()
                .any(|key| key.eq_ignore_ascii_case(column))
            {
                self.columns.push(column.into());
            }
            if !self
                .cells
                .iter()
                .any(|cell| cell.row == row && cell.column.eq_ignore_ascii_case(column))
            {
                self.cells.push(TableCell {
                    row,
                    column: column.into(),
                    value: value.into(),
                });
            }
        }
    }

    pub(super) fn validate(&self, name: &str) -> Result<()> {
        if self.columns.is_empty()
            || self.columns.iter().any(|column| {
                column.is_empty() || column.bytes().any(|b| b.is_ascii_control() || b == b' ')
            })
            || self
                .row_labels
                .iter()
                .any(|label| label.bytes().any(|b| b.is_ascii_control()))
        {
            return Err(invalid(name, "invalid 2DA column or row labels"));
        }
        Ok(())
    }

    fn encode(&self, name: &str) -> Result<Vec<u8>> {
        let columns: Vec<_> = self.columns.iter().map(String::as_str).collect();
        let rows: Vec<_> = self
            .row_labels
            .iter()
            .map(|label| (label.as_str(), vec![twoda::default_cell(); columns.len()]))
            .collect();
        let mut table = twoda::build(&columns, &rows);
        let mut seen = BTreeSet::new();
        for cell in &self.cells {
            let mut matching = columns
                .iter()
                .enumerate()
                .filter(|(_, column)| column.eq_ignore_ascii_case(&cell.column));
            let (Some((column, _)), None) = (matching.next(), matching.next()) else {
                return Err(invalid(
                    name,
                    &format!("expected a unique 2DA column: {}", cell.column),
                ));
            };
            if cell.row >= rows.len() || cell.value.contains('\0') {
                return Err(invalid(
                    name,
                    "2DA cell has an out-of-range row or a NUL value",
                ));
            }
            if !seen.insert((cell.row, column)) {
                return Err(invalid(name, "duplicate authored 2DA cell"));
            }
            table.set_cell(cell.row, column, &cell.value)?;
        }
        Ok(table.to_bytes()?)
    }
}

/// Preserve the original fixture strings and pad to the requested TLK length.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TalkTableShape {
    pub entry_count: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<TalkTableText>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TalkTableText {
    pub strref: u32,
    pub text: String,
}

impl TalkTableShape {
    pub(super) fn plan(&self) -> Result<BTreeMap<u32, String>> {
        let mut byte_count = 20u64 + 40u64 * u64::from(self.entry_count);
        let starter_count = super::STARTER_TALK_TEXT.len() as u32;
        if self.entry_count < starter_count {
            return Err(invalid(
                "dialog.tlk",
                "entry count must include the starter strings",
            ));
        }
        byte_count += super::STARTER_TALK_TEXT
            .iter()
            .map(|text| text.len() as u64)
            .sum::<u64>();
        let mut entries = BTreeMap::new();
        for entry in &self.entries {
            if !(starter_count..self.entry_count).contains(&entry.strref) {
                return Err(invalid(
                    "dialog.tlk",
                    "authored string reference is outside the padded entries",
                ));
            }
            if entry.text.chars().any(|ch| ch == '\0' || ch > '\u{ff}') {
                return Err(invalid(
                    "dialog.tlk",
                    "authored text must use non-NUL Latin-1",
                ));
            }
            if entries.insert(entry.strref, entry.text.clone()).is_some() {
                return Err(invalid("dialog.tlk", "duplicate authored string reference"));
            }
            byte_count += entry.text.chars().count() as u64;
        }
        if byte_count > u64::from(u32::MAX) {
            return Err(invalid(
                "dialog.tlk",
                "talk table exceeds the 32-bit file layout",
            ));
        }
        Ok(entries)
    }
}

/// Ordered template references for the most common placed GIT objects.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GitInstances {
    pub creatures: Vec<String>,
    pub doors: Vec<String>,
    pub placeables: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct RetailLayoutReport {
    pub starter_files: Vec<String>,
    pub generated_files: Vec<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub loose_camera_models: BTreeMap<String, Vec<String>>,
    pub unsupported_files: Vec<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub bmp_sizes: BTreeMap<String, [u16; 2]>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub riff_mp3_files: BTreeSet<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub generated_members: BTreeMap<String, Vec<String>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub resource_cardinalities: BTreeMap<String, ResourceCardinality>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub capsule_area_rooms: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub capsule_room_layouts: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub capsule_visibility_rooms: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    #[serde(skip)]
    capsule_git_instances: BTreeMap<String, BTreeMap<String, GitInstances>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub shaped_capsule_gits: BTreeMap<String, Vec<String>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub shaped_capsule_dialogues: BTreeMap<String, Vec<String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shaped_bif_dialogues: Vec<String>,
    #[serde(skip)]
    capsule_dialogues: BTreeMap<String, BTreeMap<String, Vec<u8>>>,
    #[serde(skip)]
    bif_dialogues: BTreeMap<String, Vec<u8>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub unsupported_members: BTreeMap<String, Vec<String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shaped_bif_tables: Vec<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub bif_room_layouts: BTreeMap<String, Vec<String>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub bif_visibility_rooms: BTreeMap<String, Vec<String>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub loose_room_shapes: BTreeMap<String, Vec<String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bif_missing_room_resources: Vec<String>,
    #[serde(skip)]
    table_shapes: BTreeMap<String, TableShape>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dialog_tlk_entry_count: Option<u32>,
    #[serde(skip)]
    pub(super) dialog_tlk_text: BTreeMap<u32, String>,
}

pub(super) enum StarterRow<'a> {
    First { fallback_label: &'a str },
    Label(&'a str),
}

/// Keep the indexed table shape and return the generated row's physical index.
pub(super) fn starter_table(
    report: Option<&RetailLayoutReport>,
    name: &str,
    target: StarterRow<'_>,
    fields: &[(&str, &str)],
) -> Result<(Vec<u8>, i32)> {
    let mut shape = report
        .and_then(|report| report.table_shapes.get(name))
        .cloned()
        .unwrap_or_default();
    let (label, existing) = match target {
        StarterRow::First { fallback_label } => {
            (fallback_label, (!shape.row_labels.is_empty()).then_some(0))
        }
        StarterRow::Label(label) => (
            label,
            shape
                .row_labels
                .iter()
                .position(|candidate| candidate == label),
        ),
    };
    let row = existing.unwrap_or_else(|| {
        shape.row_labels.push(label.into());
        shape.row_labels.len() - 1
    });
    shape.fill_starter_row(row, fields);
    let row_index =
        i32::try_from(row).map_err(|_| invalid(name, "starter row index exceeds i32"))?;
    Ok((shape.encode(name)?, row_index))
}

pub(super) fn is_k1_global_rim(path: &str) -> bool {
    path.eq_ignore_ascii_case("rims/global.rim") || path.eq_ignore_ascii_case("rims/miniglobal.rim")
}

/// Keep the patcher's append index and reserve a row for the original script variable.
pub(super) fn global_catalog(report: Option<&RetailLayoutReport>) -> Result<Vec<u8>> {
    const NAME: &str = "globalcat.2da";
    const GATE: &str = "STUDY_GATE";
    let mut shape = report
        .and_then(|report| report.table_shapes.get(NAME))
        .cloned()
        .unwrap_or_default();
    let gate = shape.cells.iter().find(|cell| {
        cell.column.eq_ignore_ascii_case("Name") && cell.value.eq_ignore_ascii_case(GATE)
    });
    let row = if let Some(gate) = gate {
        if shape.cells.iter().any(|cell| {
            cell.row == gate.row
                && cell.column.eq_ignore_ascii_case("Type")
                && !cell.value.eq_ignore_ascii_case("Boolean")
        }) {
            return Err(invalid(NAME, "STUDY_GATE must have Boolean type"));
        }
        gate.row
    } else {
        let occupied: BTreeSet<_> = shape.cells.iter().map(|cell| cell.row).collect();
        (0..shape.row_labels.len())
            .find(|row| !occupied.contains(row))
            .unwrap_or_else(|| {
                let labels: BTreeSet<_> = shape.row_labels.iter().collect();
                let row = shape.row_labels.len();
                let label = (row..)
                    .map(|index| index.to_string())
                    .find(|label| !labels.contains(label))
                    .unwrap();
                shape.row_labels.push(label);
                row
            })
    };
    shape.fill_starter_row(row, &[("Name", GATE), ("Type", "Boolean")]);
    shape.encode(NAME)
}

fn invalid(path: &str, message: &str) -> EditError {
    EditError::InvalidPath {
        path: path.into(),
        message: message.into(),
    }
}

fn model_name(name: &str) -> bool {
    (1..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

pub(super) const EMPTY_ROOM: &str = "****";

pub(super) fn override_model_name(path: &str) -> Option<&str> {
    override_model_part(path).and_then(|(name, is_mdl)| is_mdl.then_some(name))
}

fn override_model_part(path: &str) -> Option<(&str, bool)> {
    let (directory, filename) = path.split_once('/')?;
    let (name, ext) = filename.rsplit_once('.')?;
    if !directory.eq_ignore_ascii_case("override") || !model_name(name) {
        return None;
    }
    if ext.eq_ignore_ascii_case("mdl") {
        Some((name, true))
    } else if ext.eq_ignore_ascii_case("mdx") {
        Some((name, false))
    } else {
        None
    }
}

pub(super) fn portable_segment(segment: &str) -> bool {
    let base = segment.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved_device = matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && matches!(base.as_bytes()[3], b'1'..=b'9'));
    !segment.is_empty()
        && !segment.ends_with([' ', '.'])
        && !reserved_device
        && segment
            .bytes()
            .all(|b| (32..127).contains(&b) && !b"<>:\"\\|?*".contains(&b))
}

pub(super) fn portable_member(member: &str, resref: &str, is_bif: bool) -> bool {
    portable_segment(member)
        && !member.contains('/')
        && member.trim() == member
        && !resref.is_empty()
        && resref.len() <= 16
        && (!is_bif || string_to_resref(resref) == resref)
}

fn extension(path: &str) -> String {
    Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn has_capsule_room_shape(
    shapes: &BTreeMap<String, BTreeMap<String, Vec<String>>>,
    archive: &str,
    member: &str,
) -> bool {
    shapes.iter().any(|(path, entries)| {
        path.eq_ignore_ascii_case(archive)
            && entries.keys().any(|name| name.eq_ignore_ascii_case(member))
    })
}

fn capsule_plans<T: Clone>(
    requested: &BTreeMap<String, BTreeMap<String, T>>,
    generated: &BTreeMap<String, &String>,
    generated_members: &BTreeMap<String, Vec<String>>,
    ext: &str,
) -> Result<BTreeMap<String, BTreeMap<String, T>>> {
    let mut plans = BTreeMap::new();
    for (archive, entries) in requested {
        let Some(path) = generated.get(&archive.to_ascii_lowercase()) else {
            return Err(invalid(archive, "expected a generated capsule in files"));
        };
        let Some(members) = generated_members
            .get(*path)
            .filter(|_| crate::doc::archive_kind(&extension(path)).is_some())
        else {
            return Err(invalid(
                archive,
                "expected a capsule with generated members",
            ));
        };
        let mut normalized = BTreeMap::new();
        for (member, entry) in entries {
            let name = member.to_ascii_lowercase();
            if extension(&name) != ext
                || !members
                    .iter()
                    .any(|candidate| candidate.eq_ignore_ascii_case(&name))
            {
                return Err(invalid(
                    member,
                    &format!("expected a generated {ext} member in this capsule"),
                ));
            }
            if normalized.insert(name, entry.clone()).is_some() {
                return Err(invalid(member, "duplicate capsule member plan"));
            }
        }
        if plans.insert((*path).clone(), normalized).is_some() {
            return Err(invalid(archive, "duplicate capsule plan"));
        }
    }
    Ok(plans)
}

/// Check the complete path tree before producing any output.
pub(super) fn plan(
    layout: &RetailLayout,
    game: Game,
    directories: &[String],
    files: &[&str],
) -> Result<RetailLayoutReport> {
    if layout.game != game {
        return Err(EditError::Schema(
            "retail layout edition differs from the requested edition".into(),
        ));
    }
    let mut tree = BTreeMap::<String, (String, bool)>::new();
    for (path, is_file) in directories
        .iter()
        .map(|p| (p.as_str(), false))
        .chain(files.iter().map(|p| (*p, true)))
    {
        tree.insert(path.to_ascii_lowercase(), (path.into(), is_file));
    }
    let mut requested = BTreeMap::new();
    for path in &layout.files {
        if path.len() > 240 || !path.split('/').all(portable_segment) {
            return Err(invalid(path, "expected a portable root-relative file path"));
        }
        if requested.insert(path.to_ascii_lowercase(), path).is_some() {
            return Err(invalid(path, "duplicate file path in the retail layout"));
        }
    }

    let mut report = RetailLayoutReport {
        starter_files: Vec::new(),
        generated_files: Vec::new(),
        loose_camera_models: BTreeMap::new(),
        unsupported_files: Vec::new(),
        bmp_sizes: BTreeMap::new(),
        riff_mp3_files: BTreeSet::new(),
        generated_members: BTreeMap::new(),
        resource_cardinalities: layout.resource_cardinalities.clone(),
        capsule_area_rooms: BTreeMap::new(),
        capsule_room_layouts: BTreeMap::new(),
        capsule_visibility_rooms: BTreeMap::new(),
        capsule_git_instances: BTreeMap::new(),
        shaped_capsule_gits: BTreeMap::new(),
        shaped_capsule_dialogues: BTreeMap::new(),
        shaped_bif_dialogues: Vec::new(),
        capsule_dialogues: BTreeMap::new(),
        bif_dialogues: BTreeMap::new(),
        unsupported_members: BTreeMap::new(),
        shaped_bif_tables: Vec::new(),
        bif_room_layouts: BTreeMap::new(),
        bif_visibility_rooms: BTreeMap::new(),
        loose_room_shapes: BTreeMap::new(),
        bif_missing_room_resources: Vec::new(),
        table_shapes: BTreeMap::new(),
        dialog_tlk_entry_count: layout.dialog_tlk.as_ref().map(|shape| shape.entry_count),
        dialog_tlk_text: layout
            .dialog_tlk
            .as_ref()
            .map(TalkTableShape::plan)
            .transpose()?
            .unwrap_or_default(),
    };
    let mut loose_room_shapes = BTreeMap::new();
    for (path, rooms) in &layout.loose_room_shapes {
        let key = path.to_ascii_lowercase();
        let kind = extension(path);
        if !key.starts_with("override/")
            || !matches!(kind.as_str(), "lyt" | "vis")
            || !requested.contains_key(&key)
            || tree.get(&key).is_some_and(|(_, is_file)| *is_file)
        {
            return Err(invalid(path, "expected a listed loose Override LYT or VIS"));
        }
        let mut observers = BTreeSet::new();
        for room in rooms {
            if room != EMPTY_ROOM && !model_name(room) {
                return Err(invalid(room, "expected a room model name"));
            }
            if kind == "vis" && !observers.insert(room.to_ascii_lowercase()) {
                return Err(invalid(room, "expected a unique visibility observer name"));
            }
        }
        let names = if kind == "vis" {
            observers.into_iter().collect()
        } else {
            rooms.clone()
        };
        if loose_room_shapes.insert(key, names).is_some() {
            return Err(invalid(path, "duplicate loose room shape"));
        }
    }
    let bif_model_parts: BTreeSet<_> = layout
        .bif_members
        .values()
        .flatten()
        .filter(|name| matches!(extension(name).as_str(), "mdl" | "mdx"))
        .map(|name| name.to_ascii_lowercase())
        .collect();
    let mut loose_camera_models = BTreeMap::new();
    for (path, clips) in &layout.loose_camera_models {
        let key = path.to_ascii_lowercase();
        let Some(name) = override_model_name(&key) else {
            return Err(invalid(path, "expected an Override MDL path"));
        };
        let mdx = format!("{name}.mdx");
        if !requested.contains_key(&key)
            || tree.get(&key).is_some_and(|(_, is_file)| *is_file)
            || requested.contains_key(&format!("override/{mdx}"))
            || bif_model_parts.contains(&mdx)
            || layout
                .capsule_members
                .values()
                .flatten()
                .any(|member| member.eq_ignore_ascii_case(&mdx))
            || !super::camera_model::valid_clips(clips)
        {
            return Err(invalid(
                path,
                "expected a listed standalone camera MDL with distinct clip names",
            ));
        }
        if loose_camera_models.insert(key, clips.clone()).is_some() {
            return Err(invalid(path, "duplicate standalone camera model"));
        }
    }
    for (key, path) in &requested {
        if let Some((actual, true)) = tree.get(key) {
            report.starter_files.push(actual.clone());
            continue;
        }
        let mut actual = String::new();
        let mut prefix = String::new();
        let mut parts = path.split('/').peekable();
        while let Some(part) = parts.next() {
            if !prefix.is_empty() {
                prefix.push('/');
                actual.push('/');
            }
            prefix.push_str(&part.to_ascii_lowercase());
            let is_file = parts.peek().is_none();
            if let Some((existing, existing_file)) = tree.get(&prefix) {
                if *existing_file != is_file {
                    return Err(invalid(path, "a file and directory occupy the same path"));
                }
                actual.clone_from(existing);
            } else {
                actual.push_str(part);
                tree.insert(prefix.clone(), (actual.clone(), is_file));
            }
        }
        if let Some(clips) = loose_camera_models.remove(key) {
            report.loose_camera_models.insert(actual.clone(), clips);
            report.generated_files.push(actual);
            continue;
        }
        let paired_override = override_model_part(&actual).is_some_and(|(name, is_mdl)| {
            let name = name.to_ascii_lowercase();
            let companion = if is_mdl { "mdx" } else { "mdl" };
            requested.contains_key(&format!("override/{name}.{companion}"))
                || (bif_model_parts.contains(&format!("{name}.mdl"))
                    && bif_model_parts.contains(&format!("{name}.mdx")))
        });
        if let Some(rooms) = loose_room_shapes.remove(key) {
            report.loose_room_shapes.insert(actual.clone(), rooms);
            report.generated_files.push(actual);
        } else if extension(&actual) == "bif" || paired_override || resource(&actual)?.is_some() {
            report.generated_files.push(actual);
        } else {
            report.unsupported_files.push(actual);
        }
    }
    let generated: BTreeMap<_, _> = report
        .generated_files
        .iter()
        .map(|path| (path.to_ascii_lowercase(), path))
        .collect();
    for path in &layout.riff_mp3_files {
        let Some(actual) = generated
            .get(&path.to_ascii_lowercase())
            .filter(|path| extension(path) == "mp3")
        else {
            return Err(invalid(
                path,
                "expected a listed MP3 file for RIFF wrapping",
            ));
        };
        if !report.riff_mp3_files.insert((*actual).clone()) {
            return Err(invalid(path, "duplicate RIFF MP3 file"));
        }
    }
    for (bitmap, size) in &layout.bmp_sizes {
        let Some(path) = generated
            .get(&bitmap.to_ascii_lowercase())
            .filter(|path| extension(path) == "bmp")
        else {
            return Err(invalid(bitmap, "expected a listed BMP file"));
        };
        if !size
            .iter()
            .all(|&value| (1..=fixture_files::MAX_BMP_DIMENSION).contains(&value))
        {
            return Err(invalid(
                bitmap,
                "expected BMP dimensions from 1 to 4096 pixels",
            ));
        }
        if report.bmp_sizes.insert((*path).clone(), *size).is_some() {
            return Err(invalid(bitmap, "duplicate BMP dimensions"));
        }
    }
    for (area, rooms) in &layout.bif_room_layouts {
        if !model_name(area) {
            return Err(invalid(area, "expected an area name"));
        }
        let normalized = rooms
            .iter()
            .map(|room| {
                if room != EMPTY_ROOM && !model_name(room) {
                    return Err(invalid(room, "expected a room model name"));
                }
                Ok(room.to_ascii_lowercase())
            })
            .collect::<Result<Vec<_>>>()?;
        if report
            .bif_room_layouts
            .insert(area.to_ascii_lowercase(), normalized)
            .is_some()
        {
            return Err(invalid(area, "duplicate area room layout"));
        }
    }
    for (area, observers) in &layout.bif_visibility_rooms {
        if !model_name(area) {
            return Err(invalid(area, "expected a visibility resource name"));
        }
        let mut normalized = BTreeSet::new();
        for observer in observers {
            if (observer != EMPTY_ROOM && !model_name(observer))
                || !normalized.insert(observer.to_ascii_lowercase())
            {
                return Err(invalid(
                    observer,
                    "expected a unique visibility observer name",
                ));
            }
        }
        if report
            .bif_visibility_rooms
            .insert(area.to_ascii_lowercase(), normalized.into_iter().collect())
            .is_some()
        {
            return Err(invalid(area, "duplicate visibility resource"));
        }
    }
    let starters: BTreeMap<_, _> = report
        .starter_files
        .iter()
        .map(|path| (path.to_ascii_lowercase(), path))
        .collect();
    let mut seen_bif_members = BTreeSet::new();
    let mut generated_bif_names = BTreeSet::new();
    let mut bif_tables = BTreeSet::new();
    let archives = layout
        .capsule_members
        .iter()
        .map(|(path, members)| (path, members, false))
        .chain(
            layout
                .bif_members
                .iter()
                .map(|(path, members)| (path, members, true)),
        );
    for (archive, members, is_bif) in archives {
        let key = archive.to_ascii_lowercase();
        let starter = starters.get(&key);
        let Some(path) = starter.or_else(|| generated.get(&key)) else {
            return Err(invalid(archive, "expected an archive listed in files"));
        };
        let ext = extension(path);
        if is_bif && ext != "bif" {
            return Err(invalid(archive, "expected a BIF archive"));
        }
        if !is_bif && crate::doc::archive_kind(&ext).is_none() {
            return Err(invalid(archive, "expected an ERF-family or RIM archive"));
        }
        let mut seen = BTreeSet::new();
        let mut supported = Vec::new();
        let mut unsupported = Vec::new();
        for member in members {
            let name = member.to_ascii_lowercase();
            let (resref, ext) = crate::doc::split_resref_ext(&name)?;
            if !portable_member(member, resref, is_bif) {
                return Err(invalid(member, "expected a flat Odyssey resource name"));
            }
            let kind = ResType::from_extension(ext);
            if !seen.insert((
                resref.to_string(),
                kind.map(|t| t.0),
                kind.is_none().then_some(ext.to_string()),
            )) {
                return Err(invalid(member, "duplicate archive resource"));
            }
            if starter.is_some() {
                continue;
            }
            if !is_bif && resref.ends_with([' ', '.']) {
                unsupported.push(name);
                continue;
            }
            let companion = match ext {
                "mdl" => Some("mdx"),
                "mdx" => Some("mdl"),
                _ => None,
            };
            let model = model_name(resref)
                && companion.is_some_and(|ext| {
                    !is_bif || bif_model_parts.contains(&format!("{resref}.{ext}"))
                });
            let room_layout = match (is_bif, ext) {
                (true, "lyt") => report.bif_room_layouts.contains_key(resref),
                (true, "vis") => {
                    report.bif_visibility_rooms.contains_key(resref)
                        || report.bif_room_layouts.contains_key(resref)
                }
                (false, "lyt") => {
                    has_capsule_room_shape(&layout.capsule_room_layouts, archive, &name)
                }
                (false, "vis") => {
                    has_capsule_room_shape(&layout.capsule_visibility_rooms, archive, &name)
                }
                _ => false,
            };
            if let (Some(kind), true) = (kind, model || room_layout || resource(&name)?.is_some()) {
                if is_bif && !seen_bif_members.insert((resref.to_string(), kind.0)) {
                    return Err(invalid(
                        member,
                        "duplicate resource across KEY/BIF archives",
                    ));
                }
                if is_bif && ext == "2da" {
                    bif_tables.insert(name.clone());
                }
                if is_bif {
                    generated_bif_names.insert(name.clone());
                }
                if is_bif {
                    supported.push(name);
                } else {
                    let (native_resref, _) = crate::doc::split_resref_ext(member)?;
                    supported.push(format!("{native_resref}.{ext}"));
                }
            } else {
                unsupported.push(name);
            }
        }
        if starter.is_some() {
            continue;
        }
        supported.sort_by_cached_key(|name| name.to_ascii_lowercase());
        unsupported.sort();
        if report
            .generated_members
            .insert((*path).clone(), supported)
            .is_some()
        {
            return Err(invalid(archive, "duplicate archive plan"));
        }
        if !unsupported.is_empty() {
            report
                .unsupported_members
                .insert((*path).clone(), unsupported);
        }
    }
    report.capsule_room_layouts = capsule_plans(
        &layout.capsule_room_layouts,
        &generated,
        &report.generated_members,
        "lyt",
    )?;
    report.capsule_visibility_rooms = capsule_plans(
        &layout.capsule_visibility_rooms,
        &generated,
        &report.generated_members,
        "vis",
    )?;
    for (plans, unique) in [
        (&mut report.capsule_room_layouts, false),
        (&mut report.capsule_visibility_rooms, true),
    ] {
        for shapes in plans.values_mut() {
            for names in shapes.values_mut() {
                let mut seen = BTreeSet::new();
                for name in names {
                    if name != EMPTY_ROOM && !model_name(name) {
                        return Err(invalid(name, "expected a room model name"));
                    }
                    name.make_ascii_lowercase();
                    if unique && !seen.insert(name.clone()) {
                        return Err(invalid(name, "expected a unique visibility observer name"));
                    }
                }
            }
        }
    }
    report.capsule_area_rooms = capsule_plans(
        &layout.capsule_area_rooms,
        &generated,
        &report.generated_members,
        "are",
    )?;
    for areas in report.capsule_area_rooms.values() {
        for (area, rooms) in areas {
            // RoomName is an ExoString. It can contain markers such as a
            // leading asterisk that would be invalid in a BIF model name.
            if rooms
                .iter()
                .any(|room| room.is_empty() || room.chars().any(|c| c.is_control() || c > '\u{ff}'))
            {
                return Err(invalid(area, "expected printable Latin-1 room names"));
            }
        }
    }
    report.capsule_git_instances = capsule_plans(
        &layout.capsule_git_instances,
        &generated,
        &report.generated_members,
        "git",
    )?;
    for (path, areas) in &report.capsule_git_instances {
        for (area, instances) in areas {
            if instances
                .creatures
                .iter()
                .chain(&instances.doors)
                .chain(&instances.placeables)
                .any(|name| !model_name(name))
            {
                return Err(invalid(area, "expected a 1–16 character template ResRef"));
            }
        }
        report
            .shaped_capsule_gits
            .insert(path.clone(), areas.keys().cloned().collect());
    }
    for (path, shapes) in capsule_plans(
        &layout.capsule_dialogues,
        &generated,
        &report.generated_members,
        "dlg",
    )? {
        let dialogues = shapes
            .iter()
            .map(|(name, shape)| Ok((name.clone(), fixture_dialogue(game, name, shape)?)))
            .collect::<Result<BTreeMap<_, _>>>()?;
        report
            .shaped_capsule_dialogues
            .insert(path.clone(), dialogues.keys().cloned().collect());
        report.capsule_dialogues.insert(path, dialogues);
    }
    for (name, shape) in &layout.bif_dialogues {
        let normalized = name.to_ascii_lowercase();
        if extension(&normalized) != "dlg" || !generated_bif_names.contains(&normalized) {
            return Err(invalid(name, "expected a generated BIF DLG resource"));
        }
        if report
            .bif_dialogues
            .insert(normalized, fixture_dialogue(game, name, shape)?)
            .is_some()
        {
            return Err(invalid(name, "duplicate BIF dialogue shape"));
        }
    }
    report.shaped_bif_dialogues = report.bif_dialogues.keys().cloned().collect();
    for area in report.bif_visibility_rooms.keys() {
        if !generated_bif_names.contains(&format!("{area}.vis")) {
            return Err(invalid(area, "expected a listed BIF VIS resource"));
        }
    }
    let mut allowed_missing = BTreeSet::new();
    for name in &layout.bif_missing_room_resources {
        if !allowed_missing.insert(name.to_ascii_lowercase()) {
            return Err(invalid(name, "duplicate missing BIF room resource"));
        }
    }
    let mut missing = BTreeSet::new();
    for (area, rooms) in &report.bif_room_layouts {
        if !(generated_bif_names.contains(&format!("{area}.lyt"))
            || (generated_bif_names.contains(&format!("{area}.vis"))
                && !report.bif_visibility_rooms.contains_key(area)))
        {
            return Err(invalid(area, "expected a listed BIF LYT or VIS resource"));
        }
        for room in rooms.iter().filter(|room| room.as_str() != EMPTY_ROOM) {
            for ext in ["mdl", "mdx", "wok"] {
                let member = format!("{room}.{ext}");
                if !generated_bif_names.contains(&member) {
                    if !allowed_missing.contains(&member) {
                        return Err(invalid(&member, "expected a generated BIF room resource"));
                    }
                    missing.insert(member);
                }
            }
        }
    }
    if let Some(name) = allowed_missing.difference(&missing).next() {
        return Err(invalid(
            name,
            "expected an absent BIF room resource referenced by a layout",
        ));
    }
    report.bif_missing_room_resources = missing.into_iter().collect();
    for (name, shape) in &layout.bif_table_shapes {
        let normalized = name.to_ascii_lowercase();
        if !bif_tables.contains(&normalized) {
            return Err(invalid(name, "expected a generated BIF 2DA resource"));
        }
        shape.validate(name)?;
        if !shape.cells.is_empty() {
            shape.encode(name)?;
        }
        if report
            .table_shapes
            .insert(normalized, shape.clone())
            .is_some()
        {
            return Err(invalid(name, "duplicate 2DA shape"));
        }
    }
    report.shaped_bif_tables = report.table_shapes.keys().cloned().collect();
    Ok(report)
}

fn fixture_dialogue(game: Game, name: &str, shape: &DialogueShape) -> Result<Vec<u8>> {
    let (resref, _) = crate::doc::split_resref_ext(name)?;
    shape
        .fixture(resref, game)
        .map_err(|error| invalid(name, &error.to_string()))
}

fn fixture_letter_table() -> Vec<u8> {
    let alphabet = Alphabet::KnightsOfTheOldRepublic;
    let mut table = LtrFile::new(alphabet);
    let vowels = b"aeiou";
    let consonants = b"bdklmnrstv";
    let mut fill = |context, choices: &[u8]| {
        for position in [Position::Start, Position::Middle, Position::End] {
            let cumulative = table.probabilities_bits_mut(context, position).unwrap();
            let mut seen = 0;
            for (letter, threshold) in LETTERS.iter().zip(cumulative) {
                seen += usize::from(choices.contains(letter));
                *threshold = (seen as f32 / choices.len() as f32).to_bits();
            }
        }
    };
    // Alternate consonants and vowels in every history, including histories
    // that cannot arise from these starting letters.
    fill(Context::Single, consonants);
    for (previous, letter) in LETTERS.iter().enumerate() {
        let choices = if vowels.contains(letter) {
            &consonants[..]
        } else {
            &vowels[..]
        };
        fill(Context::Pair { previous }, choices);
        for first in 0..LETTERS.len() {
            fill(
                Context::Triple {
                    first,
                    second: previous,
                },
                choices,
            );
        }
    }
    table.to_bytes()
}

const FIXTURE_WAVE_MILLISECONDS: u32 = 50;

fn resource(path: &str) -> Result<Option<Vec<u8>>> {
    let filename = path.rsplit('/').next().unwrap_or(path);
    if filename.eq_ignore_ascii_case("nwscript.nss") {
        return Ok(Some(encounter::script_interface()));
    }
    if let Some(roles) = gui::fixture_panel_roles(filename) {
        return Ok(Some(gui::panel(roles)?));
    }
    let ext = extension(path);
    let image = || {
        scene::texture(8, |x, y| {
            if (x + y) % 2 == 0 {
                [52, 76, 100]
            } else {
                [96, 120, 144]
            }
        })
    };
    let bytes = match ext.as_str() {
        "wav" => menu::tone(0, FIXTURE_WAVE_MILLISECONDS),
        "bik" => include_bytes!("media/study.bik").to_vec(),
        "mp3" => include_bytes!("media/study_tone.mp3").to_vec(),
        "lip" => LipFile {
            length: menu::tone_frame_count(FIXTURE_WAVE_MILLISECONDS) as f32
                / menu::SAMPLE_RATE as f32,
            keyframes: vec![Keyframe {
                time: 0.0,
                shape: Shape(0),
            }],
        }
        .to_bytes()?,
        "bmp" => fixture_files::bmp(fixture_files::DEFAULT_BMP_SIZE),
        "pdf" => fixture_files::pdf(),
        "rtf" => fixture_files::rtf(),
        "vdf" if filename.eq_ignore_ascii_case("steam_autocloud.vdf") => {
            b"\"steam_autocloud.vdf\"\r\n{\r\n\t\"accountid\"\t\"0\"\r\n}\r\n".to_vec()
        }
        "vdf"
            if filename
                .to_ascii_lowercase()
                .strip_suffix("_install.vdf")
                .is_some_and(|id| {
                    !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit())
                }) =>
        {
            b"\"InstallScript\"\r\n{\r\n}\r\n".to_vec()
        }
        "ltr" => fixture_letter_table(),
        "bic" => scene::fixture_character()?,
        "ncs" => encounter::return_only_bytecode(),
        "nss" => b"// Original fixture source placeholder\r\n".to_vec(),
        "gui" => gui::placeholder_panel()?,
        "wok" => scene::fixture_area_walkmesh()?,
        "dwk" | "pwk" => scene::fixture_object_walkmesh()?,
        "tga" => image(),
        "dds" => crate::texture_convert::compress_tga(
            &image(),
            crate::texture_convert::BlockCompression::Bc3,
            true,
        )
        .and_then(|texture| crate::texture_convert::to_bioware_dds(&texture, &[]))
        .map_err(|error| EditError::Format(error.to_string()))?,
        "tpc" => crate::texture_convert::from_tga(&image())
            .and_then(|texture| texture.to_bytes())
            .map_err(|error| EditError::Format(error.to_string()))?,
        "ini" => b"; Original fixture configuration\r\n".to_vec(),
        "txt" => b"Original Odyssey installation fixture\r\n".to_vec(),
        "txi" => b"# Original fixture texture metadata\r\n".to_vec(),
        ext => match new_doc(ext, "fixture", None, &[]) {
            Ok(mut doc) => doc.encode()?,
            Err(EditError::Unsupported { .. }) => return Ok(None),
            Err(error) => return Err(error),
        },
    };
    Ok(Some(bytes))
}

fn resource_cardinality<'a>(
    report: &'a RetailLayoutReport,
    path: &str,
) -> Option<&'a ResourceCardinality> {
    report.resource_cardinalities.get(path).or_else(|| {
        report
            .resource_cardinalities
            .iter()
            .find(|(candidate, _)| candidate.eq_ignore_ascii_case(path))
            .map(|(_, shape)| shape)
    })
}

fn cardinality_integer(field_type: &str, value: &JsonValue) -> Option<FieldValue> {
    Some(match field_type {
        "Byte" => FieldValue::Byte(u8::try_from(value.as_u64()?).ok()?),
        "Char" => FieldValue::Char(u8::try_from(value.as_u64()?).ok()?),
        "Word" => FieldValue::Word(u16::try_from(value.as_u64()?).ok()?),
        "Short" => FieldValue::Short(i16::try_from(value.as_i64()?).ok()?),
        "Dword" => FieldValue::Dword(u32::try_from(value.as_u64()?).ok()?),
        "Int" => FieldValue::Int(i32::try_from(value.as_i64()?).ok()?),
        "Int64" => FieldValue::Int64(value.as_i64()?),
        "StrRef" => FieldValue::StrRef {
            byte_size: 4,
            value: i32::try_from(value.as_i64()?).ok()?,
        },
        _ => return None,
    })
}

#[derive(Clone, Copy)]
struct CardinalityPart<'a> {
    label: &'a str,
    index: Option<usize>,
}

fn cardinality_parts(path: &str) -> Result<Vec<CardinalityPart<'_>>> {
    let Some(path) = path.strip_prefix("/Root/") else {
        return Err(invalid(
            path,
            "resource cardinality must target the GFF root",
        ));
    };
    if path.is_empty() {
        return Err(invalid(path, "resource cardinality path is empty"));
    }
    path.split('/')
        .map(|part| {
            if let Some(open) = part.rfind('[') {
                let label = &part[..open];
                let index = part[open + 1..]
                    .strip_suffix(']')
                    .and_then(|value| value.parse().ok());
                if label.is_empty() || index.is_none() {
                    return Err(invalid(part, "invalid indexed resource cardinality path"));
                }
                Ok(CardinalityPart { label, index })
            } else {
                Ok(CardinalityPart {
                    label: part,
                    index: None,
                })
            }
        })
        .collect()
}

fn cardinality_parent<'a>(
    structure: &'a mut GffStruct,
    parts: &[CardinalityPart<'_>],
    path: &str,
    create_structs: bool,
) -> Result<&'a mut GffStruct> {
    let Some(part) = parts.first() else {
        return Ok(structure);
    };
    if create_structs && part.index.is_none() && structure.field(part.label).is_none() {
        structure.add_field(odyssey_formats::gff::GffField::new(
            part.label,
            FieldValue::Struct(GffStruct::new()),
        ));
    }
    let Some(field) = structure.field_mut(part.label) else {
        return Err(invalid(
            path,
            "generated GFF is missing the declared parent",
        ));
    };
    match (&mut field.value, part.index) {
        (FieldValue::Struct(child), None) => {
            cardinality_parent(child, &parts[1..], path, create_structs)
        }
        (FieldValue::List(rows), Some(index)) => {
            let Some(child) = rows.get_mut(index) else {
                return Err(invalid(
                    path,
                    "resource cardinality list index is out of range",
                ));
            };
            cardinality_parent(child, &parts[1..], path, create_structs)
        }
        (FieldValue::List(_), None) => Err(invalid(
            path,
            "resource cardinality must index a list before descending",
        )),
        _ => Err(invalid(
            path,
            "resource cardinality parent is not a structure",
        )),
    }
}

fn cardinality_field_mut<'a>(
    file: &'a mut GffFile,
    path: &str,
) -> Result<&'a mut odyssey_formats::gff::GffField> {
    let parts = cardinality_parts(path)?;
    let (last, parents) = parts
        .split_last()
        .ok_or_else(|| invalid(path, "resource cardinality path is empty"))?;
    if last.index.is_some() {
        return Err(invalid(
            path,
            "resource cardinality field cannot end with an index",
        ));
    }
    let parent = cardinality_parent(&mut file.root, parents, path, false)?;
    parent
        .field_mut(last.label)
        .ok_or_else(|| invalid(path, "generated GFF is missing the declared field"))
}

fn add_fixture_area_shape(root: &mut GffStruct, shape: &ResourceCardinality) -> Result<()> {
    use odyssey_formats::gff::GffField;
    if root.field("DisableTransit").is_some()
        && !shape.gff_fields.contains_key("/Root/DisableTransit")
    {
        root.delete_field("DisableTransit")?;
    }
    if root.field("MiniGame").is_none() {
        add_fixture_gff_shape(root, shape, |path| path.starts_with("/Root/MiniGame/"))?;
    }
    if let Some(FieldValue::List(rooms)) = root.field_mut("Rooms").map(|field| &mut field.value) {
        let captured_rooms = shape.gff_lists.contains_key("/Root/Rooms");
        for (index, room) in rooms.iter_mut().enumerate() {
            if captured_rooms
                && room.field("DisableWeather").is_some()
                && !shape
                    .gff_fields
                    .contains_key(&format!("/Root/Rooms[{index}]/DisableWeather"))
            {
                room.delete_field("DisableWeather")?;
            }
            let path = format!("/Root/Rooms[{index}]/PartSounds");
            let Some(&count) = shape.gff_lists.get(&path) else {
                continue;
            };
            if room.field("PartSounds").is_none() {
                let sounds = (0..count)
                    .map(|_| {
                        let mut row = GffStruct::new();
                        row.add_field(GffField::new(
                            "ModelPart",
                            FieldValue::ExoString(String::new()),
                        ));
                        row.add_field(GffField::new(
                            "OmenEvent",
                            FieldValue::ExoString(String::new()),
                        ));
                        row.add_field(GffField::new("Sound", FieldValue::ResRef(String::new())));
                        row.add_field(GffField::new("Looping", FieldValue::Byte(0)));
                        row
                    })
                    .collect();
                room.add_field(GffField::new("PartSounds", FieldValue::List(sounds)));
            }
        }
    }
    Ok(())
}

fn apply_resource_cardinality(
    bytes: Vec<u8>,
    label: &str,
    shape: &ResourceCardinality,
) -> Result<Vec<u8>> {
    if bytes.len() < 8 || !matches!(&bytes[4..8], b"V3.2" | b"V3.3") {
        return Ok(bytes);
    }
    let mut file = GffFile::parse_with(&bytes, label, GffParseOptions::lenient())?;
    if bytes.starts_with(b"ARE ") {
        add_fixture_area_shape(&mut file.root, shape)?;
    }
    for (path, count) in &shape.gff_lists {
        let field = cardinality_field_mut(&mut file, path)?;
        let FieldValue::List(rows) = &mut field.value else {
            return Err(invalid(
                path,
                "generated GFF list cardinality targets a non-list field",
            ));
        };
        rows.resize_with(*count, GffStruct::new);
        rows.truncate(*count);
    }
    for (path, declared) in &shape.gff_fields {
        let field = cardinality_field_mut(&mut file, path)?;
        let Some(value) = cardinality_integer(&declared.field_type, &declared.value) else {
            return Err(invalid(
                path,
                "unsupported resource integer cardinality type",
            ));
        };
        if field.value.type_code() != value.type_code() {
            return Err(invalid(path, "generated GFF integer field type differs"));
        }
        field.value = value;
    }
    Ok(file.to_bytes()?)
}

pub(super) fn write(root: &Path, report: &RetailLayoutReport, game: Game) -> Result<()> {
    for path in &report.generated_files {
        // BIF files are published with their KEY directory by the template.
        let ext = extension(path);
        if ext == "bif" {
            continue;
        }
        let archive_kind = crate::doc::archive_kind(&ext);
        let shape = resource_cardinality(report, path);
        let projected_gui = shape.filter(|_| ext == "gui");
        let mut bytes = if let Some(members) = report.generated_members.get(path) {
            let kind =
                archive_kind.ok_or_else(|| invalid(path, "planned archive has no writer"))?;
            let mut archive = ErfFile::create(path, kind);
            for member in members {
                let (resref, ext) = crate::doc::split_resref_ext(member)?;
                let normalized = member.to_ascii_lowercase();
                let (normalized_resref, _) = crate::doc::split_resref_ext(&normalized)?;
                let locator = format!("{path}/{member}");
                let shape = resource_cardinality(report, &locator);
                let kind = ResType::from_extension(ext)
                    .ok_or_else(|| invalid(member, "planned resource type is unknown"))?;
                let data = if let Some(dialogue) = report
                    .capsule_dialogues
                    .get(path)
                    .and_then(|dialogues| dialogues.get(&normalized))
                {
                    dialogue.clone()
                } else if let Some(shape) = shape.filter(|shape| {
                    matches!(
                        ext,
                        "dlg"
                            | "fac"
                            | "jrl"
                            | "pth"
                            | "utc"
                            | "utd"
                            | "ute"
                            | "uti"
                            | "utm"
                            | "utp"
                            | "uts"
                            | "utt"
                            | "utw"
                    ) && (!shape.gff_lists.is_empty() || !shape.gff_fields.is_empty())
                }) {
                    fixture_gff_skeleton(ext, &locator, shape)
                        .map_err(|error| invalid(&locator, &error.to_string()))?
                } else if normalized == "globalcat.2da" && is_k1_global_rim(path) {
                    global_catalog(Some(report))?
                } else if let Some(shape) = report
                    .table_shapes
                    .get(&normalized)
                    .filter(|_| game == Game::K1 && is_k1_global_rim(path))
                {
                    shape.encode(&normalized)?
                } else {
                    match ext {
                        "are" => {
                            let rooms = report
                                .capsule_area_rooms
                                .get(path)
                                .and_then(|areas| areas.get(&normalized))
                                .map_or(&[][..], Vec::as_slice);
                            scene::are(game, member, "Fixture area", rooms, 0)?
                        }
                        "git" => {
                            let instances = report
                                .capsule_git_instances
                                .get(path)
                                .and_then(|areas| areas.get(&normalized));
                            scene::fixture_git(game, member, instances, shape)?
                        }
                        "lyt" => fixture_lyt(&report.capsule_room_layouts[path][&normalized])?,
                        "vis" => fixture_vis(&report.capsule_visibility_rooms[path][&normalized])?,
                        "mdl" => scene::fixture_model(game, normalized_resref)?.mdl,
                        "mdx" => scene::fixture_model(game, normalized_resref)?.mdx,
                        "ifo" if normalized_resref == "module" => {
                            let areas: Vec<_> = members
                                .iter()
                                .filter_map(|name| name.strip_suffix(".are"))
                                .collect();
                            scene::fixture_ifo(member, &areas)?
                        }
                        _ => resource(&normalized)?
                            .ok_or_else(|| invalid(member, "planned resource has no writer"))?,
                    }
                };
                let data = if let Some(shape) = shape {
                    apply_resource_cardinality(data, &locator, shape)
                        .map_err(|error| invalid(&locator, &error.to_string()))?
                } else {
                    data
                };
                archive.upsert_exact_resource(Resource {
                    resref: resref.into(),
                    res_type: kind.0,
                    reserved_erf: 0,
                    reserved_rim: 0,
                    data,
                })?;
            }
            archive.to_bytes()?
        } else if let Some(shape) = projected_gui {
            fixture_gff_skeleton("gui", path, shape)
                .map_err(|error| invalid(path, &error.to_string()))?
        } else if let Some(rooms) = report.loose_room_shapes.get(path) {
            if ext == "lyt" {
                fixture_lyt(rooms)?
            } else {
                fixture_vis(rooms)?
            }
        } else if report.riff_mp3_files.contains(path) {
            include_bytes!("media/study_riff_mp3.wav").to_vec()
        } else if let Some(size) = report.bmp_sizes.get(path) {
            fixture_files::bmp(*size)
        } else if let Some(clips) = report.loose_camera_models.get(path) {
            let name = override_model_name(path)
                .ok_or_else(|| invalid(path, "planned camera model is not an Override MDL"))?;
            super::camera_model::fixture(game, &name.to_ascii_lowercase(), clips)?
        } else if let Some((name, is_mdl)) = override_model_part(path) {
            let model = scene::fixture_model(game, &name.to_ascii_lowercase())?;
            if is_mdl {
                model.mdl
            } else {
                model.mdx
            }
        } else if let Some(shape) = path.split_once('/').and_then(|(directory, name)| {
            if directory.eq_ignore_ascii_case("override") && ext == "2da" {
                report.table_shapes.get(&name.to_ascii_lowercase())
            } else {
                None
            }
        }) {
            shape.encode(path)?
        } else {
            resource(path)?.ok_or_else(|| invalid(path, "planned resource has no writer"))?
        };
        if let Some(shape) = shape.filter(|_| projected_gui.is_none()) {
            bytes = apply_resource_cardinality(bytes, path, shape)
                .map_err(|error| invalid(path, &error.to_string()))?;
        }
        if let Some(kind) = archive_kind {
            super::clear_archive_build_date(&mut bytes, kind);
        }
        let dest = root.join(path);
        fs::create_dir_all(dest.parent().unwrap())?;
        fs::write(dest, bytes)?;
    }
    Ok(())
}

pub(super) fn bif_paths(report: &RetailLayoutReport) -> impl Iterator<Item = &str> {
    report
        .generated_files
        .iter()
        .filter(|path| extension(path) == "bif")
        .map(String::as_str)
}

fn add_fixture_gff_shape(
    root: &mut GffStruct,
    shape: &ResourceCardinality,
    includes: impl Fn(&str) -> bool,
) -> Result<()> {
    use odyssey_formats::gff::GffField;
    fn field_parent<'a>(
        root: &'a mut GffStruct,
        path: &str,
    ) -> Result<(&'a mut GffStruct, String)> {
        let parts = cardinality_parts(path)?;
        let (field, parents) = parts
            .split_last()
            .ok_or_else(|| invalid(path, "resource cardinality path is empty"))?;
        if field.index.is_some() {
            return Err(invalid(
                path,
                "resource cardinality field cannot end with an index",
            ));
        }
        Ok((
            cardinality_parent(root, parents, path, true)?,
            field.label.to_owned(),
        ))
    }

    // A list path sorts before the paths of its indexed rows.
    for (path, count) in shape.gff_lists.iter().filter(|(path, _)| includes(path)) {
        let (parent, label) = field_parent(root, path)?;
        if parent.field(&label).is_some() {
            return Err(invalid(path, "duplicate fixture field"));
        }
        parent.add_field(GffField::new(
            &label,
            FieldValue::List((0..*count).map(|_| GffStruct::new()).collect()),
        ));
    }
    for (path, declared) in shape.gff_fields.iter().filter(|(path, _)| includes(path)) {
        let (parent, label) = field_parent(root, path)?;
        if parent.field(&label).is_some() {
            return Err(invalid(path, "duplicate fixture field"));
        }
        let value = cardinality_integer(&declared.field_type, &declared.value)
            .ok_or_else(|| invalid(path, "unsupported resource integer cardinality type"))?;
        parent.add_field(GffField::new(&label, value));
    }
    Ok(())
}

/// Build a native GFF fixture from captured structure and typed scalar metadata.
fn fixture_gff_skeleton(kind: &str, locator: &str, shape: &ResourceCardinality) -> Result<Vec<u8>> {
    use odyssey_formats::gff::{ExoLocString, GffField};

    fn placeholder(label: &str, text: &str) -> Result<GffField> {
        let mut localized = ExoLocString::new(u32::MAX);
        localized.add_string(0, text)?;
        Ok(GffField::new(label, FieldValue::ExoLocString(localized)))
    }

    let tag = crate::doc::normalize_gff_type_tag(kind);
    let mut file = GffFile::new_file(&tag, locator);
    add_fixture_gff_shape(&mut file.root, shape, |_| true)?;
    if kind == "jrl" {
        if let Some(FieldValue::List(categories)) = file
            .root
            .field_mut("Categories")
            .map(|field| &mut field.value)
        {
            for (index, category) in categories.iter_mut().enumerate() {
                category.add_field(GffField::new(
                    "Tag",
                    FieldValue::ExoString(format!("fixture_quest_{index}")),
                ));
                category.add_field(placeholder("Name", "Original fixture quest.")?);
                if let Some(FieldValue::List(entries)) = category
                    .field_mut("EntryList")
                    .map(|field| &mut field.value)
                {
                    for entry in entries {
                        entry.add_field(placeholder("Text", "Original fixture journal entry.")?);
                    }
                }
            }
        }
    } else if kind == "dlg" {
        for (label, text) in [
            ("EntryList", "Original fixture line."),
            ("ReplyList", "Continue."),
        ] {
            if let Some(FieldValue::List(rows)) =
                file.root.field_mut(label).map(|field| &mut field.value)
            {
                for row in rows {
                    row.add_field(placeholder("Text", text)?);
                }
            }
        }
    } else if kind == "pth" {
        for (label, type_id) in [("Path_Points", 2), ("Path_Conections", 3)] {
            if let Some(FieldValue::List(rows)) =
                file.root.field_mut(label).map(|field| &mut field.value)
            {
                for (index, row) in rows.iter_mut().enumerate() {
                    row.type_id = type_id;
                    if label == "Path_Points" {
                        row.add_field(GffField::new("X", FieldValue::Float((index % 16) as f32)));
                        row.add_field(GffField::new("Y", FieldValue::Float((index / 16) as f32)));
                    }
                }
            }
        }
    } else if kind == "uts" {
        if let Some(FieldValue::List(rows)) =
            file.root.field_mut("Sounds").map(|field| &mut field.value)
        {
            for row in rows {
                row.type_id = 0;
                row.add_field(GffField::new("Sound", FieldValue::ResRef(String::new())));
            }
        }
    } else if kind == "fac" {
        for label in ["FactionList", "RepList"] {
            if let Some(FieldValue::List(rows)) =
                file.root.field_mut(label).map(|field| &mut field.value)
            {
                for (index, row) in rows.iter_mut().enumerate() {
                    row.type_id = index as u32;
                    if label == "FactionList" {
                        row.add_field(GffField::new(
                            "FactionName",
                            FieldValue::ExoString(format!("Fixture Faction {index}")),
                        ));
                    }
                }
            }
        }
    } else if kind == "utm" {
        let filename = locator.rsplit('/').next().unwrap_or(locator);
        let (resref, _) = crate::doc::split_resref_ext(filename)?;
        file.root
            .add_field(GffField::new("Tag", FieldValue::ExoString(resref.into())));
        file.root
            .add_field(GffField::new("ResRef", FieldValue::ResRef(resref.into())));
        file.root
            .add_field(placeholder("LocName", "Original fixture store.")?);
        if let Some(FieldValue::List(rows)) = file
            .root
            .field_mut("ItemList")
            .map(|field| &mut field.value)
        {
            for (index, row) in rows.iter_mut().enumerate() {
                row.type_id = index as u32;
                row.add_field(GffField::new(
                    "InventoryRes",
                    FieldValue::ResRef(String::new()),
                ));
            }
        }
    } else if kind == "gui" {
        let filename = locator.rsplit('/').next().unwrap_or(locator);
        gui::name_fixture_controls(&mut file, filename)?;
    } else if matches!(
        kind,
        "utc" | "btc" | "bic" | "uti" | "bti" | "utp" | "utd" | "ute" | "utt" | "utw"
    ) {
        let filename = locator.rsplit('/').next().unwrap_or(locator);
        let (resref, _) = crate::doc::split_resref_ext(filename)?;
        for (label, value) in [
            ("Tag", FieldValue::ExoString(resref.into())),
            ("TemplateResRef", FieldValue::ResRef(resref.into())),
        ] {
            file.root.add_field(GffField::new(label, value));
        }
        if matches!(kind, "utc" | "btc" | "bic") {
            file.root
                .add_field(placeholder("FirstName", "Original fixture character.")?);
        } else {
            file.root
                .add_field(placeholder("LocalizedName", "Original fixture object.")?);
        }
    }
    Ok(file.to_bytes()?)
}

pub(super) fn bif_member<'a>(
    game: Game,
    archive: &str,
    name: &'a str,
    layout: &RetailLayoutReport,
) -> Result<(&'a str, u16, Vec<u8>)> {
    let (resref, ext) = crate::doc::split_resref_ext(name)?;
    let kind = ResType::from_extension(ext)
        .ok_or_else(|| invalid(name, "planned resource type is unknown"))?;
    let locator = format!("{archive}/{name}");
    let shape = if kind.is_gff() {
        resource_cardinality(layout, &locator)
    } else {
        None
    };
    if !layout.bif_dialogues.contains_key(name) {
        if let Some(shape) = shape {
            let data = fixture_gff_skeleton(ext, &locator, shape)
                .map_err(|error| invalid(&locator, &error.to_string()))?;
            return Ok((resref, kind.0, data));
        }
    }
    let data = match (ext, layout.table_shapes.get(name)) {
        ("dlg", _) if layout.bif_dialogues.contains_key(name) => layout.bif_dialogues[name].clone(),
        ("2da", _) if name == "globalcat.2da" => global_catalog(Some(layout))?,
        ("2da", Some(shape)) => shape.encode(name)?,
        ("mdl", _) => scene::fixture_model(game, resref)?.mdl,
        ("mdx", _) => scene::fixture_model(game, resref)?.mdx,
        ("lyt", _) => fixture_lyt(&layout.bif_room_layouts[resref])?,
        ("vis", _) => fixture_vis(
            layout
                .bif_visibility_rooms
                .get(resref)
                .unwrap_or_else(|| &layout.bif_room_layouts[resref]),
        )?,
        _ => resource(name)?.ok_or_else(|| invalid(name, "planned resource has no writer"))?,
    };
    let data = if let Some(shape) = shape {
        apply_resource_cardinality(data, &locator, shape)
            .map_err(|error| invalid(&locator, &error.to_string()))?
    } else {
        data
    };
    Ok((resref, kind.0, data))
}

fn fixture_lyt(rooms: &[String]) -> Result<Vec<u8>> {
    Ok(LytFile {
        rooms: rooms
            .iter()
            .enumerate()
            .map(|(index, room)| Placement {
                model: room.clone(),
                position: [4.0 * index as f32, 0.0, 0.0],
            })
            .collect(),
        ..Default::default()
    }
    .to_bytes()?)
}

fn fixture_vis(observers: &[String]) -> Result<Vec<u8>> {
    Ok(VisFile {
        rooms: observers
            .iter()
            .map(|room| (room.clone(), BTreeSet::new()))
            .collect(),
        ..Default::default()
    }
    .to_bytes()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::{init_game_with_layout, GameRootOptions};

    #[test]
    fn generates_original_player_characters_at_listed_localvault_paths() {
        use odyssey_formats::gff::{FieldValue, GffFile};

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("fixture");
        let names = ["LocalVault/Visitor.bic", "LocalVault/VisitorBackup.bic"];
        let layout = serde_json::from_value(serde_json::json!({
            "game": "k2",
            "files": names,
        }))
        .unwrap();
        let report =
            init_game_with_layout(Game::K2, &root, &GameRootOptions::default(), Some(&layout))
                .unwrap()
                .retail_layout
                .unwrap();
        assert!(report.unsupported_files.is_empty());

        let bytes = fs::read(root.join(names[0])).unwrap();
        assert_eq!(bytes, fs::read(root.join(names[1])).unwrap());
        let character = GffFile::parse(&bytes, names[0]).unwrap();
        assert_eq!(character.type_name(), "BIC ");
        assert_eq!(
            character.root.field("IsPC").unwrap().value,
            FieldValue::Byte(1)
        );
        assert_eq!(
            character.root.field("Experience").unwrap().value,
            FieldValue::Dword(0)
        );
        assert!(matches!(
            &character.root.field("ClassList").unwrap().value,
            FieldValue::List(classes) if classes.len() == 1
        ));
        assert!(matches!(
            &character.root.field("SkillList").unwrap().value,
            FieldValue::List(skills) if skills.len() == 8
        ));
        for label in ["Equip_ItemList", "FeatList", "ItemList"] {
            assert!(matches!(
                &character.root.field(label).unwrap().value,
                FieldValue::List(items) if items.is_empty()
            ));
        }
    }

    #[test]
    fn indexed_global_catalog_keeps_the_append_position_and_authored_cells() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("fixture");
        let layout = serde_json::from_value(serde_json::json!({
            "game": "k2",
            "files": ["data/2DA.bif"],
            "bif_members": {"data/2DA.bif": ["GlobalCat.2DA"]},
            "bif_table_shapes": {
                "GlobalCat.2DA": {
                    "columns": ["name", "type"],
                    "row_labels": ["0", "4", "8"],
                    "cells": [
                        {"row": 0, "column": "name", "value": "another_study_variable"},
                        {"row": 0, "column": "type", "value": "Number"}
                    ]
                }
            }
        }))
        .unwrap();
        let result =
            init_game_with_layout(Game::K2, &root, &GameRootOptions::default(), Some(&layout))
                .unwrap();

        let loose = "override/globalcat.2da";
        assert!(!result.files.contains(&loose));
        assert!(!root.join(loose).exists());
        let index = kq_index::index::build(&kq_index::discover::open(&root).unwrap()).unwrap();
        let resource = index
            .resolve("globalcat", ResType::from_extension("2da"))
            .unwrap();
        assert_eq!(index.source(resource).kind, kq_index::SourceKind::Chitin);
        let bytes = kq_index::read_resource(&index, resource).unwrap();
        let table = twoda::TwoDaFile::parse(&bytes, "globalcat.2da").unwrap();
        assert_eq!(table.row_count(), 3);
        assert_eq!(table.row_label(1).unwrap(), "4");
        assert_eq!(table.row_label(2).unwrap(), "8");
        assert_eq!(table.cell(0, 0).unwrap(), "another_study_variable");
        assert_eq!(table.cell(0, 1).unwrap(), "Number");
        assert_eq!(table.cell(1, 0).unwrap(), "STUDY_GATE");
        assert_eq!(table.cell(1, 1).unwrap(), "Boolean");
    }

    #[test]
    fn k1_global_rims_use_the_projected_shape_without_changing_module_tables() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("fixture");
        let layout = serde_json::from_value(serde_json::json!({
            "game": "k1",
            "files": ["data/2da.bif", "rims/global.rim", "rims/miniglobal.rim", "modules/example.rim"],
            "bif_members": {"data/2da.bif": ["fixture_stats.2da"]},
            "capsule_members": {
                "rims/global.rim": ["fixture_stats.2da"],
                "rims/miniglobal.rim": ["fixture_stats.2da"],
                "modules/example.rim": ["fixture_stats.2da"]
            },
            "bif_table_shapes": {"fixture_stats.2da": {
                "columns": ["label", "bonus"],
                "row_labels": ["0", "4", "8"],
                "cells": [{"row": 1, "column": "bonus", "value": "7"}]
            }}
        }))
        .unwrap();
        init_game_with_layout(Game::K1, &root, &GameRootOptions::default(), Some(&layout)).unwrap();

        let parse = |path: &str| {
            let index = kq_index::index::build_capsule(&root.join(path)).unwrap();
            let resource = index
                .resolve("fixture_stats", ResType::from_extension("2da"))
                .unwrap();
            let bytes = kq_index::read_resource(&index, resource).unwrap();
            twoda::TwoDaFile::parse(&bytes, "fixture_stats.2da").unwrap()
        };
        for path in ["rims/global.rim", "rims/miniglobal.rim"] {
            let table = parse(path);
            assert_eq!(table.row_count(), 3);
            assert_eq!(table.row_label(2).unwrap(), "8");
            assert_eq!(table.cell(1, 1).unwrap(), "7");
        }
        assert_eq!(parse("modules/example.rim").row_count(), 1);
    }

    #[test]
    fn k1_global_rims_resolve_the_same_catalog_as_the_indexed_copy() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("fixture");
        let layout = serde_json::from_value(serde_json::json!({
            "game": "k1",
            "files": ["data/2da.bif", "rims/global.rim", "rims/miniglobal.rim"],
            "bif_members": {"data/2da.bif": ["globalcat.2da"]},
            "capsule_members": {
                "rims/global.rim": ["globalcat.2da"],
                "rims/miniglobal.rim": ["globalcat.2da"]
            },
            "bif_table_shapes": {
                "globalcat.2da": {"columns": ["name", "type"], "row_labels": ["0", "1", "2"]}
            }
        }))
        .unwrap();
        init_game_with_layout(Game::K1, &root, &GameRootOptions::default(), Some(&layout)).unwrap();

        let index = kq_index::index::build(&kq_index::discover::open(&root).unwrap()).unwrap();
        let effective = index
            .resolve("globalcat", ResType::from_extension("2da"))
            .unwrap();
        assert_eq!(index.source(effective).kind, kq_index::SourceKind::Rims);
        let bytes = kq_index::read_resource(&index, effective).unwrap();
        let table = twoda::TwoDaFile::parse(&bytes, "globalcat.2da").unwrap();
        assert_eq!(table.row_count(), 3);
        assert_eq!(table.cell(0, 0).unwrap(), "STUDY_GATE");
        assert_eq!(index.lookup("globalcat").len(), 3);
        for &entry in index.lookup("globalcat") {
            assert_eq!(
                bytes,
                kq_index::read_resource(&index, &index.resources[entry as usize]).unwrap()
            );
        }
    }

    #[test]
    fn loose_override_tables_keep_the_shape_of_the_indexed_copy() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("fixture");
        let path = "Override/Spells.2DA";
        let layout = serde_json::from_value(serde_json::json!({
            "game": "k2",
            "files": ["data/2da.bif", path],
            "bif_members": {"data/2da.bif": ["spells.2da"]},
            "bif_table_shapes": {
                "spells.2da": {
                    "columns": ["label", "name"],
                    "row_labels": ["0", "281"],
                    "cells": [{"row": 1, "column": "label", "value": "study_spell"}]
                }
            }
        }))
        .unwrap();
        init_game_with_layout(Game::K2, &root, &GameRootOptions::default(), Some(&layout)).unwrap();

        let index = kq_index::index::build(&kq_index::discover::open(&root).unwrap()).unwrap();
        let copies: Vec<_> = index
            .lookup("spells")
            .iter()
            .map(|entry| {
                kq_index::read_resource(&index, &index.resources[*entry as usize]).unwrap()
            })
            .collect();
        assert_eq!(copies.len(), 2);
        let selected = index
            .resolve("spells", ResType::from_extension("2da"))
            .unwrap();
        assert_eq!(index.source(selected).kind, kq_index::SourceKind::Override);
        let loose = kq_index::read_resource(&index, selected).unwrap();
        assert!(copies.iter().all(|copy| copy == &loose));
        let table = twoda::TwoDaFile::parse(&loose, path).unwrap();
        assert_eq!(table.row_count(), 2);
        assert_eq!(table.row_label(1).unwrap(), "281");
        assert_eq!(table.cell(1, 0).unwrap(), "study_spell");
    }

    #[test]
    fn appearance_override_keeps_projected_rows_and_starter_cells() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("fixture");
        let layout = serde_json::from_value(serde_json::json!({
            "game": "k1",
            "files": ["data/2da.bif"],
            "bif_members": {"data/2da.bif": ["appearance.2da"]},
            "bif_table_shapes": {
                "Appearance.2DA": {
                    "columns": ["label", "modeltype", "race", "walkdist", "rundist", "normalhead"],
                    "row_labels": ["0", "12"],
                    "cells": [{"row": 1, "column": "label", "value": "another_study_actor"}]
                }
            }
        }))
        .unwrap();
        init_game_with_layout(Game::K1, &root, &GameRootOptions::default(), Some(&layout)).unwrap();

        let path = "override/appearance.2da";
        let bytes = fs::read(root.join(path)).unwrap();
        let table = twoda::TwoDaFile::parse(&bytes, path).unwrap();
        assert_eq!(table.row_count(), 2);
        assert_eq!(table.row_label(1).unwrap(), "12");
        assert_eq!(table.cell(0, 0).unwrap(), "reed");
        assert_eq!(table.cell(0, 2).unwrap(), "explorer");
        assert_eq!(table.cell(1, 0).unwrap(), "another_study_actor");
    }

    #[test]
    fn preserves_requested_spelling_for_empty_starter_directories() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("fixture");
        let layout = serde_json::from_value(serde_json::json!({
            "game": "k1",
            "files": ["Saves/Notes.txt", "TexturePacks/Example.ERF", "Override/StudyExtra.TGA"],
        }))
        .unwrap();
        let report =
            init_game_with_layout(Game::K1, &root, &GameRootOptions::default(), Some(&layout))
                .unwrap();
        assert!(report.directories.iter().any(|dir| dir == "Saves"));
        assert!(report.directories.iter().any(|dir| dir == "TexturePacks"));
        assert!(report.directories.iter().any(|dir| dir == "override"));
        assert!(root.join("Saves/Notes.txt").is_file());
        assert!(root.join("TexturePacks/Example.ERF").is_file());
        assert!(root.join("override/StudyExtra.TGA").is_file());
    }

    #[test]
    fn preserves_stock_k2_module_and_sound_directory_spelling_with_starter_assets() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("fixture");
        let layout = serde_json::from_value(serde_json::json!({
            "game": "k2",
            "files": ["Modules/Example.MOD", "StreamSounds/Ambient.WAV"],
        }))
        .unwrap();
        let report =
            init_game_with_layout(Game::K2, &root, &GameRootOptions::default(), Some(&layout))
                .unwrap();
        for path in [
            "Modules/study.mod",
            "Modules/Example.MOD",
            "StreamSounds/study_hover.wav",
            "StreamSounds/study_click.wav",
            "StreamSounds/Ambient.WAV",
        ] {
            assert!(root.join(path).is_file(), "{path}");
        }
        assert!(report.files.contains(&"Modules/study.mod"));
        assert!(report.files.contains(&"StreamSounds/study_hover.wav"));
        let physical_directories = fs::read_dir(&root)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<Vec<_>>();
        assert!(!physical_directories
            .iter()
            .any(|name| name == "modules" || name == "streamsounds"));

        let mixed = serde_json::from_value(serde_json::json!({
            "game": "k2",
            "files": ["Modules/Upper.MOD", "modules/lower.mod"],
        }))
        .unwrap();
        let root = temp.path().join("mixed");
        let report =
            init_game_with_layout(Game::K2, &root, &GameRootOptions::default(), Some(&mixed))
                .unwrap();
        assert!(report.files.contains(&"modules/study.mod"));
        assert!(root.join("modules/Upper.MOD").is_file());
        assert!(root.join("modules/lower.mod").is_file());
    }

    #[test]
    fn generates_declared_shape_for_loose_gui() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("fixture");
        let path = "override/fixture_p.gui";
        let layout: RetailLayout = serde_json::from_value(serde_json::json!({
            "game": "k2",
            "files": [path],
            "resource_cardinalities": {
                (path): {
                    "gff_lists": {"/Root/CONTROLS": 2},
                    "gff_fields": {
                        "/Root/BORDER/DIMENSION": {"type": "Int", "value": 3},
                        "/Root/CONTROLS[1]/CONTROLTYPE": {"type": "Int", "value": 4}
                    }
                }
            }
        }))
        .unwrap();
        init_game_with_layout(Game::K2, &root, &GameRootOptions::default(), Some(&layout)).unwrap();
        let bytes = fs::read(root.join(path)).unwrap();
        let file = GffFile::parse_with(&bytes, path, GffParseOptions::lenient()).unwrap();
        assert!(matches!(
            file.root.field("CONTROLS").map(|f| &f.value),
            Some(FieldValue::List(rows)) if rows.len() == 2
        ));
        let shape = &layout.resource_cardinalities[&path.to_ascii_lowercase()];
        assert_eq!(
            apply_resource_cardinality(bytes.clone(), path, shape).unwrap(),
            bytes
        );
    }

    #[test]
    fn generates_compact_dds_textures_with_a_complete_mip_chain() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("fixture");
        let layout = serde_json::from_value(serde_json::json!({
            "game": "k2",
            "files": ["Override/FixtureTexture.DDS"],
        }))
        .unwrap();
        init_game_with_layout(Game::K2, &root, &GameRootOptions::default(), Some(&layout)).unwrap();
        let bytes = fs::read(root.join("override/FixtureTexture.DDS")).unwrap();
        let texture = odyssey_formats::bioware_dds::Texture::parse(&bytes).unwrap();
        assert_eq!((texture.width, texture.height), (8, 8));
        assert_eq!(
            texture.compression,
            crate::texture_convert::BlockCompression::Bc3
        );
        assert_eq!(
            texture
                .levels
                .iter()
                .map(|level| level.len())
                .collect::<Vec<_>>(),
            [64, 16, 16, 16]
        );
        assert!(texture.trailing.is_empty());
    }

    #[test]
    fn generates_paired_loose_override_models_in_both_editions() {
        for game in [Game::K1, Game::K2] {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path().join("fixture");
            let layout = RetailLayout {
                game,
                files: [
                    "Override/Original.MDL",
                    "override/original.MDX",
                    "override/orphan.MDX",
                ]
                .map(String::from)
                .to_vec(),
                ..serde_json::from_value(serde_json::json!({"game": game, "files": []})).unwrap()
            };
            let report =
                init_game_with_layout(game, &root, &GameRootOptions::default(), Some(&layout))
                    .unwrap()
                    .retail_layout
                    .unwrap();

            let model = scene::fixture_model(game, "original").unwrap();
            assert_eq!(
                fs::read(root.join("override/Original.MDL")).unwrap(),
                model.mdl
            );
            assert_eq!(
                fs::read(root.join("override/original.MDX")).unwrap(),
                model.mdx
            );
            assert_eq!(report.unsupported_files, ["override/orphan.MDX"]);
            assert!(!root.join("override/orphan.MDX").exists());
        }
    }

    #[test]
    fn generates_native_files_and_reports_missing_proprietary_inputs() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("fixture");
        let layout = RetailLayout {
            loose_camera_models: BTreeMap::new(),
            game: Game::K2,
            bmp_sizes: BTreeMap::from([("launcher/sample.bmp".into(), [7, 3])]),
            riff_mp3_files: BTreeSet::new(),
            resource_cardinalities: BTreeMap::new(),
            files: [
                "data/templates.bif",
                "data/models.bif",
                "Launcher/Sample.BMP",
                "modules/sample.mod",
                "Override/Example.MDL",
                "Override/Orphan.MDL",
                "Override/SaveLoad_P.GUI",
                "saves/steam_autocloud.vdf",
                "streamvoice/sample.wav",
                "Movies/Sample.BIK",
                "streammusic/OriginalTone.MP3",
                "swkotor2.exe",
                "dialog.tlk",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            capsule_members: BTreeMap::from([(
                "Modules/Sample.MOD".into(),
                vec![
                    "module.ifo".into(),
                    "Sample.ARE".into(),
                    "sample.git".into(),
                    "sample.ncs".into(),
                    "sample.nss".into(),
                    "conversation.dlg".into(),
                ],
            )]),
            capsule_area_rooms: BTreeMap::from([(
                "Modules/Sample.MOD".into(),
                BTreeMap::from([("Sample.ARE".into(), vec!["Room_B".into(), "*side".into()])]),
            )]),
            capsule_git_instances: BTreeMap::from([(
                "Modules/Sample.MOD".into(),
                BTreeMap::from([(
                    "Sample.GIT".into(),
                    GitInstances {
                        placeables: vec!["repeat".into(), "repeat".into()],
                        ..GitInstances::default()
                    },
                )]),
            )]),
            capsule_dialogues: BTreeMap::from([(
                "Modules/Sample.MOD".into(),
                BTreeMap::from([(
                    "Conversation.DLG".into(),
                    DialogueShape {
                        starts: vec![0],
                        entries: vec![vec![crate::dialogue::DialogueEdge {
                            index: 0,
                            is_child: true,
                        }]],
                        replies: vec![vec![]],
                    },
                )]),
            )]),
            bif_dialogues: BTreeMap::new(),
            bif_members: BTreeMap::from([
                (
                    "data/templates.bif".into(),
                    vec![
                        "fixture.2da".into(),
                        "nwscript.nss".into(),
                        "saveload.gui".into(),
                        "loadscreen.gui".into(),
                        "example.gui".into(),
                        "example.mdx".into(),
                        "example.wok".into(),
                        "sample.lyt".into(),
                        "sample.vis".into(),
                    ],
                ),
                (
                    "data/models.bif".into(),
                    vec!["example.mdl".into(), "orphan.mdl".into()],
                ),
            ]),
            bif_room_layouts: BTreeMap::from([("Sample".into(), vec!["Example".into()])]),
            bif_visibility_rooms: BTreeMap::new(),
            loose_room_shapes: BTreeMap::new(),
            capsule_room_layouts: BTreeMap::new(),
            capsule_visibility_rooms: BTreeMap::new(),
            bif_missing_room_resources: Vec::new(),
            dialog_tlk: Some(TalkTableShape {
                entry_count: 8,
                entries: vec![TalkTableText {
                    strref: 7,
                    text: "Original caption".into(),
                }],
            }),
            bif_table_shapes: BTreeMap::from([(
                "Fixture.2DA".into(),
                TableShape {
                    columns: vec!["displayname".into(), "icon".into()],
                    row_labels: vec!["0".into(), "3".into()],
                    cells: vec![TableCell {
                        row: 1,
                        column: "ICON".into(),
                        value: "fixture_icon".into(),
                    }],
                },
            )]),
        };
        let report =
            init_game_with_layout(Game::K2, &root, &GameRootOptions::default(), Some(&layout))
                .unwrap()
                .retail_layout
                .unwrap();
        assert_eq!(report.starter_files, ["dialog.tlk"]);
        assert_eq!(report.dialog_tlk_entry_count, Some(8));
        let movie = fs::read(root.join("Movies/Sample.BIK")).unwrap();
        assert_eq!(movie, include_bytes!("media/study.bik"));
        assert_eq!(&movie[..4], b"BIKi");
        let tlk =
            odyssey_formats::tlk::TlkFile::load(root.join("dialog.tlk").to_str().unwrap()).unwrap();
        assert_eq!(tlk.count(), 8);
        assert_eq!(tlk.entry(0).unwrap().text, "Sky Study");
        assert_eq!(tlk.entry(6).unwrap().flags, 0);
        assert_eq!(tlk.entry(7).unwrap().text, "Original caption");
        assert_eq!(
            report.unsupported_files,
            ["override/Orphan.MDL", "swkotor2.exe"]
        );
        assert_eq!(report.generated_members["data/models.bif"], ["example.mdl"]);
        assert_eq!(
            report.unsupported_members["data/models.bif"],
            ["orphan.mdl"]
        );
        assert!(!root.join("swkotor2.exe").exists());
        let bitmap = fs::read(root.join("Launcher/Sample.BMP")).unwrap();
        assert_eq!(&bitmap[..2], b"BM");
        assert_eq!(&bitmap[18..26], &[7, 0, 0, 0, 3, 0, 0, 0]);
        assert_eq!(bitmap.len(), 54 + 24 * 3); // Each row is padded to four bytes.
        let model = fs::read(root.join("override/Example.MDL")).unwrap();
        assert_eq!(
            model,
            scene::fixture_model(Game::K2, "example").unwrap().mdl
        );
        assert!(!root.join("override/Orphan.MDL").exists());
        let key = fs::read(root.join("chitin.key")).unwrap();
        assert!(key
            .windows(b"templates.bif".len())
            .any(|w| w == b"templates.bif"));
        let bif = fs::read(root.join("data/templates.bif")).unwrap();
        assert_eq!(&bif[..8], b"BIFFV1  ");
        assert!(key.windows(b"fixture".len()).any(|w| w == b"fixture"));
        assert!(!root.join("override/nwscript.nss").exists());
        assert!(bif
            .windows(b"int GetGlobalBoolean(".len())
            .any(|w| w == b"int GetGlobalBoolean("));
        assert!(bif.windows(b"2DA V2.b".len()).any(|w| w == b"2DA V2.b"));
        assert_eq!(report.shaped_bif_tables, ["fixture.2da"]);
        assert_eq!(report.bif_room_layouts["sample"], ["example"]);
        assert!(bif
            .windows(b"roomcount 1".len())
            .any(|w| w == b"roomcount 1"));
        assert!(bif.windows(b"example 0".len()).any(|w| w == b"example 0"));
        assert!(bif
            .windows(b"fixture_icon".len())
            .any(|w| w == b"fixture_icon"));
        assert!(bif
            .windows(b"displayname".len())
            .any(|w| w == b"displayname"));
        assert!(bif.windows(b"LB_GAMES".len()).any(|w| w == b"LB_GAMES"));
        assert!(bif
            .windows(b"PB_PROGRESS".len())
            .any(|w| w == b"PB_PROGRESS"));
        assert!(bif
            .windows(b"KQ_FIXTURE_PLACEHOLDER".len())
            .any(|w| w == b"KQ_FIXTURE_PLACEHOLDER"));
        let module = fs::read(root.join("modules/sample.mod")).unwrap();
        assert_eq!(&module[32..40], &[0; 8]);
        let module = crate::Doc::parse(&module, "mod", "sample.mod").unwrap();
        let members = module.archive_members().unwrap();
        assert_eq!(members.len(), 6);
        let dialogue = members
            .iter()
            .find(|member| member.resref == "conversation")
            .unwrap();
        let crate::Doc::Gff(dialogue) =
            crate::Doc::parse(&dialogue.data, "dlg", "conversation.dlg").unwrap()
        else {
            panic!("dialogue did not decode as GFF");
        };
        let Some(FieldValue::List(entries)) =
            dialogue.root.field("EntryList").map(|field| &field.value)
        else {
            panic!("missing entry list");
        };
        let Some(FieldValue::List(links)) =
            entries[0].field("RepliesList").map(|field| &field.value)
        else {
            panic!("missing reply links");
        };
        assert!(matches!(
            links[0].field("Index").map(|field| &field.value),
            Some(FieldValue::Dword(0))
        ));
        assert!(matches!(
            links[0].field("IsChild").map(|field| &field.value),
            Some(FieldValue::Byte(1))
        ));
        let members: Vec<_> = members
            .iter()
            .filter(|member| member.resref != "conversation")
            .collect();
        assert_eq!(members[0].resref, "module");
        let crate::Doc::Gff(header) =
            crate::Doc::parse(&members[0].data, "ifo", "module.ifo").unwrap()
        else {
            panic!("module header did not decode as GFF");
        };
        use odyssey_formats::gff::FieldValue;
        assert!(matches!(
            header.root.field("Mod_Entry_Area").map(|field| &field.value),
            Some(FieldValue::ResRef(area)) if area == "sample"
        ));
        let Some(FieldValue::List(areas)) =
            header.root.field("Mod_Area_list").map(|field| &field.value)
        else {
            panic!("module header has no area list");
        };
        assert_eq!(areas.len(), 1);
        assert!(matches!(
            areas[0].field("Area_Name").map(|field| &field.value),
            Some(FieldValue::ResRef(area)) if area == "sample"
        ));
        assert_eq!(members[1].resref, "Sample");
        let crate::Doc::Gff(area) =
            crate::Doc::parse(&members[1].data, "are", "sample.are").unwrap()
        else {
            panic!("archive area did not decode as GFF");
        };
        let Some(FieldValue::List(rooms)) = area.root.field("Rooms").map(|field| &field.value)
        else {
            panic!("missing room list");
        };
        assert_eq!(rooms.len(), 2);
        for (room, name) in rooms.iter().zip(["Room_B", "*side"]) {
            assert_eq!(room.type_id, 0);
            assert!(matches!(
                room.field("RoomName").map(|f| &f.value),
                Some(FieldValue::ExoString(value)) if value == name
            ));
            assert!(matches!(
                room.field("DisableWeather").map(|f| &f.value),
                Some(FieldValue::Byte(0))
            ));
        }
        assert!(matches!(
            area.root.field("Comments").map(|field| &field.value),
            Some(odyssey_formats::gff::FieldValue::ExoString(comment)) if comment.is_empty()
        ));
        assert!(matches!(
            area.root.field("ChanceRain").map(|field| &field.value),
            Some(odyssey_formats::gff::FieldValue::Int(0))
        ));
        let crate::Doc::Gff(instances) =
            crate::Doc::parse(&members[2].data, "git", "sample.git").unwrap()
        else {
            panic!("archive instances did not decode as GFF");
        };
        let Some(odyssey_formats::gff::FieldValue::Struct(properties)) = instances
            .root
            .field("AreaProperties")
            .map(|field| &field.value)
        else {
            panic!("missing typed area properties");
        };
        assert!(matches!(
            properties.field("MusicDay").map(|field| &field.value),
            Some(odyssey_formats::gff::FieldValue::Int(0))
        ));
        let Some(FieldValue::List(placeables)) =
            instances.root.field("Placeable List").map(|f| &f.value)
        else {
            panic!("missing placeable list");
        };
        assert_eq!(placeables.len(), 2);
        for placeable in placeables {
            assert_eq!(placeable.type_id, 9);
            assert!(matches!(
                placeable.field("TemplateResRef").map(|f| &f.value),
                Some(FieldValue::ResRef(value)) if value == "repeat"
            ));
            assert!(matches!(
                placeable.field("UseTweakColor").map(|f| &f.value),
                Some(FieldValue::Byte(0))
            ));
        }
        assert!(matches!(
            instances.root.field("TriggerList").map(|field| &field.value),
            Some(odyssey_formats::gff::FieldValue::List(triggers)) if triggers.is_empty()
        ));
        assert_eq!(
            report.generated_members["modules/sample.mod"],
            [
                "conversation.dlg",
                "module.ifo",
                "Sample.are",
                "sample.git",
                "sample.ncs",
                "sample.nss"
            ]
        );
        assert!(!report
            .unsupported_members
            .contains_key("modules/sample.mod"));
        let script = kq_format::ncs::read(&members[3].data, Path::new("sample.ncs")).unwrap();
        assert_eq!(script.instructions.len(), 1);
        assert_eq!(script.instructions[0].op, "RETN");
        assert_eq!(
            members[4].data,
            b"// Original fixture source placeholder\r\n"
        );
        let save_load = fs::read(root.join("override/SaveLoad_P.GUI")).unwrap();
        let crate::Doc::Gff(parsed) = crate::Doc::parse(&save_load, "gui", "saveload.gui").unwrap()
        else {
            panic!("save/load screen did not decode as GFF");
        };
        let controls = parsed.root.field("CONTROLS").unwrap();
        let odyssey_formats::gff::FieldValue::List(controls) = &controls.value else {
            panic!("save/load screen has no control list");
        };
        assert!(controls.iter().any(|control| {
            control.field("TAG").is_some_and(|field| {
                matches!(&field.value, odyssey_formats::gff::FieldValue::ExoString(tag) if tag == "LB_GAMES")
            }) && control.field("PROTOITEM").is_some()
        }));
        let tone = fs::read(root.join("streammusic/OriginalTone.MP3")).unwrap();
        assert_eq!(tone, include_bytes!("media/study_tone.mp3"));
        let marker = fs::read_to_string(root.join("saves/steam_autocloud.vdf")).unwrap();
        assert_eq!(
            marker.split_whitespace().collect::<Vec<_>>(),
            [
                "\"steam_autocloud.vdf\"",
                "{",
                "\"accountid\"",
                "\"0\"",
                "}"
            ]
        );
        let sound = fs::read(root.join("streamvoice/sample.wav")).unwrap();
        assert_eq!(&sound[..4], b"RIFF");
        assert!(sound[44..].iter().all(|byte| *byte == 0));
    }

    #[test]
    fn rejects_unsafe_and_colliding_layouts_before_writing() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("fixture");
        for paths in [
            vec!["../escaped.wav"],
            vec!["data/CON.bif"],
            vec!["A.wav", "a.wav"],
            vec!["file.wav", "file.wav/nested.wav"],
            vec!["dialog.tlk/nested.wav"],
        ] {
            let layout = RetailLayout {
                loose_camera_models: BTreeMap::new(),
                game: Game::K1,
                bmp_sizes: BTreeMap::new(),
                riff_mp3_files: BTreeSet::new(),
                resource_cardinalities: BTreeMap::new(),
                files: paths.into_iter().map(str::to_owned).collect(),
                capsule_members: BTreeMap::new(),
                capsule_area_rooms: BTreeMap::new(),
                capsule_room_layouts: BTreeMap::new(),
                capsule_visibility_rooms: BTreeMap::new(),
                capsule_git_instances: BTreeMap::new(),
                capsule_dialogues: BTreeMap::new(),
                bif_dialogues: BTreeMap::new(),
                bif_members: BTreeMap::new(),
                bif_table_shapes: BTreeMap::new(),
                bif_room_layouts: BTreeMap::new(),
                bif_visibility_rooms: BTreeMap::new(),
                loose_room_shapes: BTreeMap::new(),
                bif_missing_room_resources: Vec::new(),
                dialog_tlk: None,
            };
            assert!(init_game_with_layout(
                Game::K1,
                &root,
                &GameRootOptions::default(),
                Some(&layout)
            )
            .is_err());
            assert!(!root.exists());
        }
    }

    #[test]
    fn applies_k1_area_weather_cardinalities() {
        let shape = ResourceCardinality {
            gff_lists: BTreeMap::new(),
            gff_fields: ["ChanceLightning", "ChanceRain", "ChanceSnow"]
                .into_iter()
                .enumerate()
                .map(|(index, label)| {
                    (
                        format!("/Root/{label}"),
                        GffFieldCardinality {
                            field_type: "Int".into(),
                            value: serde_json::json!(index + 3),
                        },
                    )
                })
                .collect(),
        };
        let label = "m12ab.are";
        let bytes = scene::are(Game::K1, label, "Fixture area", &[], 2).unwrap();
        let encoded = apply_resource_cardinality(bytes, label, &shape).unwrap();
        let area = GffFile::parse(&encoded, label).unwrap();
        for (field, value) in [
            ("ChanceLightning", 3),
            ("ChanceRain", 4),
            ("ChanceSnow", 5),
            ("CameraStyle", 2),
        ] {
            assert_eq!(
                area.root.field(field).unwrap().value,
                FieldValue::Int(value)
            );
        }
        assert!(area.root.field("DirtyARGBOne").is_none());
    }

    #[test]
    fn generates_declared_encounter_geometry_and_spawn_points() {
        let shape = ResourceCardinality {
            gff_lists: BTreeMap::from([
                ("/Root/Encounter List".into(), 1),
                ("/Root/Encounter List[0]/Geometry".into(), 4),
                ("/Root/Encounter List[0]/SpawnPointList".into(), 1),
            ]),
            gff_fields: BTreeMap::new(),
        };
        let canonical = scene::fixture_git(Game::K1, "fixture.git", None, None).unwrap();
        assert!(apply_resource_cardinality(canonical, "fixture.git", &shape).is_err());

        let bytes = scene::fixture_git(Game::K1, "fixture.git", None, Some(&shape)).unwrap();
        let bytes = apply_resource_cardinality(bytes, "fixture.git", &shape).unwrap();
        let file = GffFile::parse_with(&bytes, "fixture.git", GffParseOptions::lenient()).unwrap();
        let FieldValue::List(encounters) = &file.root.field("Encounter List").unwrap().value else {
            panic!("expected encounter list");
        };
        assert_eq!(encounters.len(), 1);
        assert_eq!(encounters[0].type_id, 7);
        let FieldValue::List(vertices) = &encounters[0].field("Geometry").unwrap().value else {
            panic!("expected geometry");
        };
        assert_eq!(vertices.len(), 4);
        assert!(vertices.iter().all(|vertex| vertex.type_id == 1));
        let FieldValue::List(spawns) = &encounters[0].field("SpawnPointList").unwrap().value else {
            panic!("expected spawn points");
        };
        assert_eq!(spawns.len(), 1);
        assert_eq!(spawns[0].type_id, 2);
        assert!(matches!(
            spawns[0].field("Orientation").unwrap().value,
            FieldValue::Float(0.0)
        ));
    }

    #[test]
    fn generates_declared_trigger_geometry_and_link_flags() {
        let shape = ResourceCardinality {
            gff_lists: BTreeMap::from([
                ("/Root/TriggerList".into(), 1),
                ("/Root/TriggerList[0]/Geometry".into(), 2),
            ]),
            gff_fields: BTreeMap::from([(
                "/Root/TriggerList[0]/LinkedToFlags".into(),
                GffFieldCardinality {
                    field_type: "Byte".into(),
                    value: serde_json::json!(2),
                },
            )]),
        };
        for game in [Game::K1, Game::K2] {
            let bytes = scene::fixture_git(game, "fixture.git", None, Some(&shape)).unwrap();
            let bytes = apply_resource_cardinality(bytes, "fixture.git", &shape).unwrap();
            let file =
                GffFile::parse_with(&bytes, "fixture.git", GffParseOptions::lenient()).unwrap();
            let FieldValue::List(triggers) = &file.root.field("TriggerList").unwrap().value else {
                panic!("expected trigger list");
            };
            assert_eq!(triggers.len(), 1);
            assert_eq!(triggers[0].type_id, 1);
            assert!(matches!(
                triggers[0].field("LinkedToFlags").unwrap().value,
                FieldValue::Byte(2)
            ));
            let FieldValue::List(points) = &triggers[0].field("Geometry").unwrap().value else {
                panic!("expected geometry");
            };
            assert_eq!(points.len(), 2);
            assert!(points.iter().all(|point| point.type_id == 3));
            assert!(matches!(
                points[1].field("PointX").unwrap().value,
                FieldValue::Float(0.0625)
            ));
        }
    }

    #[test]
    fn generates_native_camera_rows_for_declared_camera_ids() {
        let shape = ResourceCardinality {
            gff_lists: BTreeMap::from([("/Root/CameraList".into(), 2)]),
            gff_fields: BTreeMap::from([
                (
                    "/Root/CameraList[0]/CameraID".into(),
                    GffFieldCardinality {
                        field_type: "Int".into(),
                        value: serde_json::json!(778),
                    },
                ),
                (
                    "/Root/CameraList[1]/CameraID".into(),
                    GffFieldCardinality {
                        field_type: "Int".into(),
                        value: serde_json::json!(14),
                    },
                ),
            ]),
        };
        for game in [Game::K1, Game::K2] {
            let bytes = scene::fixture_git(game, "fixture.git", None, Some(&shape)).unwrap();
            let bytes = apply_resource_cardinality(bytes, "fixture.git", &shape).unwrap();
            let file =
                GffFile::parse_with(&bytes, "fixture.git", GffParseOptions::lenient()).unwrap();
            let FieldValue::List(cameras) = &file.root.field("CameraList").unwrap().value else {
                panic!("expected camera list");
            };
            assert_eq!(cameras.len(), 2);
            for (camera, id) in cameras.iter().zip([778, 14]) {
                assert_eq!(camera.type_id, 14);
                assert!(matches!(
                    camera.field("CameraID").unwrap().value,
                    FieldValue::Int(value) if value == id
                ));
                assert!(matches!(
                    camera.field("Orientation").unwrap().value,
                    FieldValue::Orientation([0., 0., 0., 1.])
                ));
            }
        }
    }

    #[test]
    fn fills_declared_placements_without_replacing_authored_references() {
        let shape = ResourceCardinality {
            gff_lists: BTreeMap::from([
                ("/Root/Door List".into(), 2),
                ("/Root/Placeable List".into(), 1),
                ("/Root/SoundList".into(), 1),
                ("/Root/WaypointList".into(), 1),
            ]),
            gff_fields: BTreeMap::from(
                [
                    ("/Root/Door List[1]/LinkedToFlags", "Byte", 2),
                    ("/Root/Placeable List[0]/TweakColor", "Dword", 66051),
                    ("/Root/SoundList[0]/GeneratedType", "Dword", 1),
                    ("/Root/WaypointList[0]/Appearance", "Byte", 1),
                ]
                .map(|(path, field_type, value)| {
                    (
                        path.into(),
                        GffFieldCardinality {
                            field_type: field_type.into(),
                            value: serde_json::json!(value),
                        },
                    )
                }),
            ),
        };
        let instances = GitInstances {
            doors: vec!["authored_door".into()],
            ..GitInstances::default()
        };
        let bytes =
            scene::fixture_git(Game::K2, "fixture.git", Some(&instances), Some(&shape)).unwrap();
        let bytes = apply_resource_cardinality(bytes, "fixture.git", &shape).unwrap();
        let file = GffFile::parse_with(&bytes, "fixture.git", GffParseOptions::lenient()).unwrap();
        for (label, index, native_type, field, expected) in [
            ("Door List", 1, 8, "LinkedToFlags", FieldValue::Byte(2)),
            (
                "Placeable List",
                0,
                9,
                "TweakColor",
                FieldValue::Dword(66051),
            ),
            ("SoundList", 0, 6, "GeneratedType", FieldValue::Dword(1)),
            ("WaypointList", 0, 5, "Appearance", FieldValue::Byte(1)),
        ] {
            let FieldValue::List(rows) = &file.root.field(label).unwrap().value else {
                panic!("expected placement rows");
            };
            assert_eq!(rows[index].type_id, native_type);
            assert_eq!(rows[index].field(field).unwrap().value, expected);
            if label == "Door List" {
                assert_eq!(
                    rows[0].field("TemplateResRef").unwrap().value,
                    FieldValue::ResRef("authored_door".into())
                );
            }
        }
    }

    #[test]
    fn indexed_area_emits_disable_transit_only_when_captured() {
        let bytes = scene::are(Game::K1, "fixture.are", "Fixture area", &[], 0).unwrap();
        let plain = GffFile::parse_with(&bytes, "fixture.are", GffParseOptions::lenient()).unwrap();
        assert!(plain.root.field("DisableTransit").is_some());
        let projected = apply_resource_cardinality(
            bytes.clone(),
            "fixture.are",
            &ResourceCardinality::default(),
        )
        .unwrap();
        let projected =
            GffFile::parse_with(&projected, "fixture.are", GffParseOptions::lenient()).unwrap();
        assert!(projected.root.field("DisableTransit").is_none());

        let shape = ResourceCardinality {
            gff_lists: BTreeMap::new(),
            gff_fields: BTreeMap::from([(
                "/Root/DisableTransit".into(),
                GffFieldCardinality {
                    field_type: "Byte".into(),
                    value: serde_json::json!(1),
                },
            )]),
        };
        let projected = apply_resource_cardinality(bytes, "fixture.are", &shape).unwrap();
        let projected =
            GffFile::parse_with(&projected, "fixture.are", GffParseOptions::lenient()).unwrap();
        assert!(matches!(
            projected.root.field("DisableTransit").unwrap().value,
            FieldValue::Byte(1)
        ));
    }

    #[test]
    fn indexed_area_preserves_captured_room_weather_presence() {
        let bytes = scene::are(
            Game::K2,
            "fixture.are",
            "Fixture area",
            &["interior".into(), "exterior".into()],
            0,
        )
        .unwrap();
        let shape = ResourceCardinality {
            gff_lists: BTreeMap::from([("/Root/Rooms".into(), 2)]),
            gff_fields: BTreeMap::from([(
                "/Root/Rooms[1]/DisableWeather".into(),
                GffFieldCardinality {
                    field_type: "Byte".into(),
                    value: serde_json::json!(1),
                },
            )]),
        };
        let label = "fixture.are";
        let partial =
            apply_resource_cardinality(bytes.clone(), label, &ResourceCardinality::default())
                .unwrap();
        let exact = apply_resource_cardinality(bytes, label, &shape).unwrap();
        for (projected, expected) in [
            (
                partial,
                [Some(FieldValue::Byte(0)), Some(FieldValue::Byte(0))],
            ),
            (exact, [None, Some(FieldValue::Byte(1))]),
        ] {
            let area = GffFile::parse_with(&projected, label, GffParseOptions::lenient()).unwrap();
            let FieldValue::List(rooms) = &area.root.field("Rooms").unwrap().value else {
                panic!("expected room list");
            };
            assert_eq!(rooms.len(), 2);
            for (room, (name, weather)) in rooms
                .iter()
                .zip(["interior", "exterior"].into_iter().zip(expected))
            {
                assert_eq!(
                    room.field("RoomName").unwrap().value,
                    FieldValue::ExoString(name.into())
                );
                assert_eq!(
                    room.field("DisableWeather")
                        .map(|field| field.value.clone()),
                    weather
                );
            }
        }
    }

    #[test]
    fn applies_root_resource_cardinalities_to_generated_gff() {
        let mut file = GffFile::new_file("IFO ", "module.ifo");
        let mut first_row = GffStruct::new();
        first_row.add_field(odyssey_formats::gff::GffField::new(
            "Nested",
            FieldValue::List(vec![GffStruct::new()]),
        ));
        file.root.add_field(odyssey_formats::gff::GffField::new(
            "FileList",
            FieldValue::List(vec![first_row]),
        ));
        file.root.add_field(odyssey_formats::gff::GffField::new(
            "FileN",
            FieldValue::Int(0),
        ));
        let shape = ResourceCardinality {
            gff_lists: BTreeMap::from([(String::from("/Root/FileList"), 3)]),
            gff_fields: BTreeMap::from([(
                String::from("/Root/FileN"),
                GffFieldCardinality {
                    field_type: String::from("Int"),
                    value: serde_json::json!(7),
                },
            )]),
        };
        let encoded =
            apply_resource_cardinality(file.to_bytes().unwrap(), "module.ifo", &shape).unwrap();
        let decoded = GffFile::parse(&encoded, "module.ifo").unwrap();
        assert!(matches!(
            decoded.root.field("FileN").map(|field| &field.value),
            Some(FieldValue::Int(7))
        ));
        assert!(matches!(
            decoded.root.field("FileList").map(|field| &field.value),
            Some(FieldValue::List(rows)) if rows.len() == 3
        ));
        let nested = ResourceCardinality {
            gff_lists: BTreeMap::from([(String::from("/Root/FileList[0]/Nested"), 2)]),
            gff_fields: BTreeMap::new(),
        };
        assert!(
            apply_resource_cardinality(file.to_bytes().unwrap(), "module.ifo", &nested).is_ok()
        );
        let nested_bytes =
            apply_resource_cardinality(file.to_bytes().unwrap(), "module.ifo", &nested).unwrap();
        let nested_file = GffFile::parse(&nested_bytes, "module.ifo").unwrap();
        assert!(matches!(
            nested_file.root.field("FileList").map(|field| &field.value),
            Some(FieldValue::List(rows))
                if matches!(rows[0].field("Nested").map(|field| &field.value),
                    Some(FieldValue::List(nested)) if nested.len() == 2)
        ));
        let wrong_type = ResourceCardinality {
            gff_lists: BTreeMap::new(),
            gff_fields: BTreeMap::from([(
                String::from("/Root/FileN"),
                GffFieldCardinality {
                    field_type: String::from("Byte"),
                    value: serde_json::json!(7),
                },
            )]),
        };
        assert!(
            apply_resource_cardinality(file.to_bytes().unwrap(), "module.ifo", &wrong_type)
                .is_err()
        );
    }

    #[test]
    fn applies_nested_integer_resource_cardinality() {
        let mut file = GffFile::new_file("IFO ", "module.ifo");
        let mut row = GffStruct::new();
        let mut nested = GffStruct::new();
        nested.add_field(odyssey_formats::gff::GffField::new(
            "NestedCount",
            FieldValue::Int(0),
        ));
        row.add_field(odyssey_formats::gff::GffField::new(
            "Nested",
            FieldValue::Struct(nested),
        ));
        file.root.add_field(odyssey_formats::gff::GffField::new(
            "FileList",
            FieldValue::List(vec![row]),
        ));
        let shape = ResourceCardinality {
            gff_lists: BTreeMap::new(),
            gff_fields: BTreeMap::from([(
                String::from("/Root/FileList[0]/Nested/NestedCount"),
                GffFieldCardinality {
                    field_type: String::from("Int"),
                    value: serde_json::json!(11),
                },
            )]),
        };
        let encoded =
            apply_resource_cardinality(file.to_bytes().unwrap(), "module.ifo", &shape).unwrap();
        let decoded = GffFile::parse(&encoded, "module.ifo").unwrap();
        assert!(matches!(
            decoded.root.field("FileList").map(|field| &field.value),
            Some(FieldValue::List(rows))
                if matches!(rows[0].field("Nested").map(|field| &field.value),
                    Some(FieldValue::Struct(nested))
                        if matches!(nested.field("NestedCount").map(|field| &field.value),
                            Some(FieldValue::Int(11)))
                )
        ));
    }

    #[test]
    fn rejects_invalid_nested_resource_cardinality_paths() {
        let mut file = GffFile::new_file("IFO ", "module.ifo");
        let mut row = GffStruct::new();
        row.add_field(odyssey_formats::gff::GffField::new(
            "Nested",
            FieldValue::List(vec![GffStruct::new()]),
        ));
        row.add_field(odyssey_formats::gff::GffField::new(
            "NestedCount",
            FieldValue::Int(0),
        ));
        file.root.add_field(odyssey_formats::gff::GffField::new(
            "FileList",
            FieldValue::List(vec![row]),
        ));
        let bytes = file.to_bytes().unwrap();
        for path in [
            "/Root/Missing/Nested",
            "/Root/FileList/Nested",
            "/Root/FileList[4]/Nested",
            "/Root/FileList[0]/Nested[0]",
            "/Root/FileList[bad]/Nested",
            "/Root//Nested",
            "/Other/FileList[0]/Nested",
        ] {
            let shape = ResourceCardinality {
                gff_lists: BTreeMap::from([(path.to_string(), 2)]),
                gff_fields: BTreeMap::new(),
            };
            assert!(
                apply_resource_cardinality(bytes.clone(), "module.ifo", &shape).is_err(),
                "invalid cardinality path unexpectedly succeeded: {path}"
            );
        }
        let overflow = ResourceCardinality {
            gff_lists: BTreeMap::new(),
            gff_fields: BTreeMap::from([(
                String::from("/Root/FileList[0]/NestedCount"),
                GffFieldCardinality {
                    field_type: String::from("Int"),
                    value: serde_json::json!(i64::MAX),
                },
            )]),
        };
        assert!(apply_resource_cardinality(bytes, "module.ifo", &overflow).is_err());
    }
}
