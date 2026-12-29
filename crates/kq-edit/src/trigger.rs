//! Typed placement of an Odyssey trigger referencing an existing UTT blueprint.

use odyssey_formats::gff::{FieldValue as F, GffField, GffFile, GffStruct};
use serde::Deserialize;

use crate::{EditError, Result};

/// A trigger instance. Geometry points are relative to the area position.
/// Scripts and trigger behavior remain in the referenced UTT blueprint.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trigger {
    pub tag: String,
    pub template: String,
    pub position: [f32; 3],
    pub geometry: Vec<[f32; 3]>,
    #[serde(default)]
    pub transition: Option<Transition>,
}

/// Destination module and waypoint tag for a module transition.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transition {
    pub module: String,
    pub waypoint: String,
}

fn invalid(path: &str, expected: &str) -> EditError {
    EditError::InvalidValue {
        path: path.into(),
        expected_type: expected.into(),
    }
}

pub(crate) fn has_polygon_area(vertices: &[[f32; 3]]) -> bool {
    if vertices.len() < 3 {
        return false;
    }
    let twice_area: f64 = vertices
        .iter()
        .zip(vertices.iter().cycle().skip(1))
        .map(|(a, b)| f64::from(a[0]) * f64::from(b[1]) - f64::from(b[0]) * f64::from(a[1]))
        .sum();
    twice_area != 0.0
}

/// Append a native trigger and return its zero-based TriggerList index.
/// The caller is responsible for making the referenced UTT available to the game.
/// Validation completes before modifying the GIT.
pub fn add_trigger(area: &mut GffFile, placement: &Trigger) -> Result<usize> {
    if area.type_name().trim() != "GIT" {
        return Err(EditError::TypeMismatch {
            path: "TriggerList".into(),
            message: "trigger placement requires an area GIT".into(),
        });
    }
    if placement.tag.trim().is_empty()
        || placement
            .tag
            .chars()
            .any(|ch| ch == '\0' || u32::from(ch) > 255)
    {
        return Err(invalid("Tag", "nonempty Latin-1 trigger tag without NUL"));
    }
    if placement.template.is_empty()
        || placement.template.len() > 16
        || !placement
            .template
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(invalid(
            "TemplateResRef",
            "UTT ResRef of 1 to 16 ASCII letters, digits, or underscores",
        ));
    }
    if let Some(dest) = &placement.transition {
        if dest.module.is_empty()
            || dest.module.len() > 16
            || !dest
                .module
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(invalid(
                "LinkedToModule",
                "module ResRef of 1 to 16 ASCII letters, digits, or underscores",
            ));
        }
        if dest.waypoint.trim().is_empty()
            || dest
                .waypoint
                .chars()
                .any(|c| c == '\0' || u32::from(c) > 255)
        {
            return Err(invalid(
                "LinkedTo",
                "nonempty Latin-1 waypoint tag without NUL",
            ));
        }
    }
    if !placement.position.iter().all(|v| v.is_finite())
        || !placement.geometry.iter().flatten().all(|v| v.is_finite())
    {
        return Err(invalid(
            "Geometry",
            "finite position and relative XYZ coordinates",
        ));
    }
    if placement.geometry.len() < 3 {
        return Err(invalid(
            "Geometry",
            "at least three relative XYZ polygon points",
        ));
    }
    if !has_polygon_area(&placement.geometry) {
        return Err(invalid("Geometry", "polygon with nonzero XY area"));
    }

    let mut trigger = GffStruct::new();
    trigger.type_id = 1;
    let [x, y, z] = placement.position;
    for (name, value) in [
        ("Tag", F::ExoString(placement.tag.clone())),
        ("TemplateResRef", F::ResRef(placement.template.clone())),
        ("XPosition", F::Float(x)),
        ("YPosition", F::Float(y)),
        ("ZPosition", F::Float(z)),
        ("XOrientation", F::Float(0.0)),
        ("YOrientation", F::Float(0.0)),
        ("ZOrientation", F::Float(0.0)),
    ] {
        trigger.add_field(GffField::new(name, value));
    }
    if let Some(dest) = &placement.transition {
        trigger.add_field(GffField::new(
            "LinkedToModule",
            F::ResRef(dest.module.clone()),
        ));
        trigger.add_field(GffField::new(
            "LinkedTo",
            F::ExoString(dest.waypoint.clone()),
        ));
        trigger.add_field(GffField::new("LinkedToFlags", F::Byte(2)));
    }
    let points = placement
        .geometry
        .iter()
        .map(|&vertex| point(vertex))
        .collect();
    trigger.add_field(GffField::new("Geometry", F::List(points)));
    let Some(field) = area.root.field_mut("TriggerList") else {
        area.root
            .add_field(GffField::new("TriggerList", F::List(vec![trigger])));
        return Ok(0);
    };
    let F::List(entries) = &mut field.value else {
        return Err(EditError::TypeMismatch {
            path: "TriggerList".into(),
            message: "expected a trigger list".into(),
        });
    };
    let index = entries.len();
    entries.push(trigger);
    Ok(index)
}

pub(crate) fn point([x, y, z]: [f32; 3]) -> GffStruct {
    let mut point = GffStruct::new();
    point.type_id = 3;
    for (name, value) in [("PointX", x), ("PointY", y), ("PointZ", z)] {
        point.add_field(GffField::new(name, F::Float(value)));
    }
    point
}

/// Common K1/K2 generic scripted or module-transition trigger blueprint.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blueprint {
    pub resref: String,
    pub tag: String,
    #[serde(default)]
    pub on_enter: Option<String>,
    #[serde(default)]
    pub on_exit: Option<String>,
    #[serde(default)]
    pub transition: bool,
}

/// Build a non-trap native UTT resource.
pub fn build_blueprint(spec: &Blueprint) -> Result<GffFile> {
    let valid_ref = |s: &str| {
        !s.is_empty() && s.len() <= 16 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    };
    if !valid_ref(&spec.resref) {
        return Err(invalid(
            "TemplateResRef",
            "UTT ResRef of 1 to 16 ASCII letters, digits, or underscores",
        ));
    }
    if spec.tag.trim().is_empty() || spec.tag.chars().any(|c| c == '\0' || u32::from(c) > 255) {
        return Err(invalid("Tag", "nonempty Latin-1 trigger tag without NUL"));
    }
    if !spec.transition && spec.on_enter.is_none() && spec.on_exit.is_none() {
        return Err(invalid(
            "ScriptOnEnter/ScriptOnExit",
            "at least one script ResRef",
        ));
    }
    for (name, script) in [
        ("ScriptOnEnter", &spec.on_enter),
        ("ScriptOnExit", &spec.on_exit),
    ] {
        if script.as_deref().is_some_and(|s| !valid_ref(s)) {
            return Err(invalid(
                name,
                "NCS ResRef of 1 to 16 ASCII letters, digits, or underscores",
            ));
        }
    }
    let mut file = GffFile::new_file("UTT ", "trigger.utt");
    for (name, value) in [
        ("Tag", F::ExoString(spec.tag.clone())),
        (
            "TemplateResRef",
            F::ResRef(spec.resref.to_ascii_lowercase()),
        ),
        ("Type", F::Int(i32::from(spec.transition))),
        (
            "ScriptOnEnter",
            F::ResRef(spec.on_enter.clone().unwrap_or_default()),
        ),
        (
            "ScriptOnExit",
            F::ResRef(spec.on_exit.clone().unwrap_or_default()),
        ),
    ] {
        file.root.add_field(GffField::new(name, value));
    }
    Ok(file)
}
