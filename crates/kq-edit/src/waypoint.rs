//! Odyssey waypoint templates and native area placement.

use odyssey_formats::gff::{ExoLocString, FieldValue, GffField, GffFile, GffStruct};
use serde::Deserialize;

use crate::{item::valid_resref, EditError, Result};

const WAYPOINT_LIST: &str = "WaypointList";
const WAYPOINT_TYPE: u32 = 5;

/// Place a waypoint with an optional reusable UTW and English map label.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Waypoint {
    pub tag: String,
    pub position: [f32; 3],
    #[serde(default)]
    pub bearing_degrees: f32,
    #[serde(default)]
    pub template: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub map_note: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blueprint {
    pub resref: String,
    pub tag: String,
    #[serde(default)]
    pub name: Option<Text>,
    #[serde(default)]
    pub map_note: Option<Text>,
    #[serde(default)]
    pub map_note_enabled: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum Text {
    Inline(String),
    Table(TableText),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableText {
    strref: u32,
}

fn invalid(path: &str, expected: &str) -> EditError {
    EditError::InvalidValue {
        path: path.into(),
        expected_type: expected.into(),
    }
}

fn blueprint_text(field: &str, text: Option<&Text>) -> Result<FieldValue> {
    match text {
        Some(Text::Table(text)) => Ok(FieldValue::ExoLocString(ExoLocString::new(text.strref))),
        Some(Text::Inline(text)) => localized(field, Some(text)),
        None => localized(field, None),
    }
}

/// Create a native waypoint template with an optional map note.
pub fn build_blueprint(spec: &Blueprint) -> Result<GffFile> {
    if !valid_resref(&spec.resref) {
        return Err(invalid("resref", "a valid UTW ResRef"));
    }
    validate_tag(&spec.tag)?;
    let has_note = spec.map_note.is_some();
    let enabled = spec.map_note_enabled.unwrap_or(has_note);
    if enabled && !has_note {
        return Err(invalid("map_note_enabled", "a map note when enabled"));
    }
    let mut file = GffFile::new_file("UTW ", "waypoint.utw");
    use FieldValue as F;
    for (label, value) in [
        (
            "TemplateResRef",
            F::ResRef(spec.resref.to_ascii_lowercase()),
        ),
        ("Tag", F::ExoString(spec.tag.clone())),
        (
            "LocalizedName",
            blueprint_text("LocalizedName", spec.name.as_ref())?,
        ),
        ("HasMapNote", F::Byte(u8::from(has_note))),
        ("MapNoteEnabled", F::Byte(u8::from(enabled))),
        (
            "MapNote",
            blueprint_text("MapNote", spec.map_note.as_ref())?,
        ),
    ] {
        file.root.add_field(GffField::new(label, value));
    }
    Ok(file)
}

fn localized(field: &str, text: Option<&str>) -> Result<FieldValue> {
    let mut value = ExoLocString::new(u32::MAX);
    if let Some(text) = text {
        validate_text(field, text)?;
        value.add_string(0, text)?;
    }
    Ok(FieldValue::ExoLocString(value))
}

fn validate_text(field: &str, text: &str) -> Result<()> {
    if text.chars().any(|ch| ch == '\0' || u32::from(ch) > 255) {
        return Err(EditError::InvalidValue {
            path: field.to_owned(),
            expected_type: "Latin-1 text without NUL".to_owned(),
        });
    }
    Ok(())
}

fn validate_tag(tag: &str) -> Result<()> {
    validate_text("Tag", tag)?;
    if tag.trim().is_empty() {
        return Err(invalid("Tag", "nonempty waypoint tag"));
    }
    Ok(())
}

fn copy_localized(template: &GffFile, field: &str) -> Result<FieldValue> {
    match template.root.field(field).map(|field| &field.value) {
        Some(FieldValue::ExoLocString(value)) => Ok(FieldValue::ExoLocString(value.clone())),
        Some(_) => Err(invalid(field, "a native localized string in the UTW")),
        None => localized(field, None),
    }
}

fn copy_flag(template: &GffFile, field: &str) -> Result<u8> {
    match template.root.field(field).map(|field| &field.value) {
        Some(FieldValue::Byte(value)) => Ok(*value),
        Some(_) => Err(invalid(field, "a native byte in the UTW")),
        None => Ok(0),
    }
}

/// Append a native waypoint instance and return its zero-based list index.
pub fn add_waypoint(area: &mut GffFile, placement: &Waypoint) -> Result<usize> {
    add_waypoint_impl(area, placement, None)
}

/// Materialize name and map-note fields from a UTW because area loading consumes the GIT.
pub fn add_waypoint_from_blueprint(
    area: &mut GffFile,
    placement: &Waypoint,
    template: &GffFile,
    resref: &str,
) -> Result<usize> {
    if template.type_name().trim() != "UTW" {
        return Err(invalid("blueprint", "a native UTW"));
    }
    if !valid_resref(resref) {
        return Err(invalid("blueprint", "a valid UTW resource filename"));
    }
    if placement
        .template
        .as_deref()
        .is_some_and(|name| !name.eq_ignore_ascii_case(resref))
    {
        return Err(invalid("template", "the same ResRef as the selected UTW"));
    }
    add_waypoint_impl(area, placement, Some((template, resref)))
}

fn add_waypoint_impl(
    area: &mut GffFile,
    placement: &Waypoint,
    blueprint: Option<(&GffFile, &str)>,
) -> Result<usize> {
    if area.type_name().trim() != "GIT" {
        return Err(EditError::TypeMismatch {
            path: WAYPOINT_LIST.into(),
            message: "waypoint placement requires an area GIT".into(),
        });
    }
    validate_tag(&placement.tag)?;
    let template = blueprint.map_or_else(
        || placement.template.as_deref().unwrap_or_default(),
        |(_, resref)| resref,
    );
    if template.len() > 16
        || !template
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    {
        return Err(EditError::InvalidValue {
            path: "TemplateResRef".into(),
            expected_type: "UTW resref of up to 16 ASCII letters, digits, or underscores".into(),
        });
    }
    if !placement.bearing_degrees.is_finite() || !placement.position.iter().all(|x| x.is_finite()) {
        return Err(EditError::InvalidValue {
            path: WAYPOINT_LIST.into(),
            expected_type: "finite position coordinates and bearing".into(),
        });
    }

    let [x, y, z] = placement.position;
    let (sin, cos) = placement
        .bearing_degrees
        .rem_euclid(360.0)
        .to_radians()
        .sin_cos();
    let name = match (placement.name.as_deref(), blueprint) {
        (None, Some((file, _))) => copy_localized(file, "LocalizedName")?,
        (name, _) => localized("LocalizedName", name)?,
    };
    let (has_note, note_enabled, note) = match (placement.map_note.as_deref(), blueprint) {
        (None, Some((file, _))) => (
            copy_flag(file, "HasMapNote")?,
            copy_flag(file, "MapNoteEnabled")?,
            copy_localized(file, "MapNote")?,
        ),
        (note, _) => (
            u8::from(note.is_some()),
            u8::from(note.is_some()),
            localized("MapNote", note)?,
        ),
    };
    let mut waypoint = GffStruct::new();
    waypoint.type_id = WAYPOINT_TYPE;
    use FieldValue as F;
    for (name, field) in [
        ("Tag", F::ExoString(placement.tag.clone())),
        ("TemplateResRef", F::ResRef(template.into())),
        ("LocalizedName", name),
        ("XPosition", F::Float(x)),
        ("YPosition", F::Float(y)),
        ("ZPosition", F::Float(z)),
        ("XOrientation", F::Float(-sin)),
        ("YOrientation", F::Float(cos)),
        ("MapNoteEnabled", F::Byte(note_enabled)),
        ("HasMapNote", F::Byte(has_note)),
        ("MapNote", note),
    ] {
        waypoint.add_field(GffField::new(name, field));
    }

    let Some(field) = area.root.field_mut(WAYPOINT_LIST) else {
        area.root
            .add_field(GffField::new(WAYPOINT_LIST, F::List(vec![waypoint])));
        return Ok(0);
    };
    let F::List(entries) = &mut field.value else {
        return Err(EditError::TypeMismatch {
            path: WAYPOINT_LIST.into(),
            message: "expected a waypoint list".into(),
        });
    };
    let index = entries.len();
    entries.push(waypoint);
    Ok(index)
}
