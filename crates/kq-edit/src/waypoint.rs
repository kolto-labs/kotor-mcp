//! Typed placement of an Odyssey waypoint in an area's GIT resource.

use odyssey_formats::gff::{ExoLocString, FieldValue, GffField, GffFile, GffStruct};
use serde::Deserialize;

use crate::{EditError, Result};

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

/// Append a native waypoint instance and return its zero-based list index.
pub fn add_waypoint(area: &mut GffFile, placement: &Waypoint) -> Result<usize> {
    if area.type_name().trim() != "GIT" {
        return Err(EditError::TypeMismatch {
            path: WAYPOINT_LIST.into(),
            message: "waypoint placement requires an area GIT".into(),
        });
    }
    validate_text("Tag", &placement.tag)?;
    if placement.tag.trim().is_empty() {
        return Err(EditError::InvalidValue {
            path: "Tag".into(),
            expected_type: "nonempty waypoint tag".into(),
        });
    }
    let template = placement.template.as_deref().unwrap_or_default();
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
    let has_note = u8::from(placement.map_note.is_some());
    let mut waypoint = GffStruct::new();
    waypoint.type_id = WAYPOINT_TYPE;
    use FieldValue as F;
    for (name, field) in [
        ("Tag", F::ExoString(placement.tag.clone())),
        ("TemplateResRef", F::ResRef(template.into())),
        (
            "LocalizedName",
            localized("LocalizedName", placement.name.as_deref())?,
        ),
        ("XPosition", F::Float(x)),
        ("YPosition", F::Float(y)),
        ("ZPosition", F::Float(z)),
        ("XOrientation", F::Float(-sin)),
        ("YOrientation", F::Float(cos)),
        ("MapNoteEnabled", F::Byte(has_note)),
        ("HasMapNote", F::Byte(has_note)),
        (
            "MapNote",
            localized("MapNote", placement.map_note.as_deref())?,
        ),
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
