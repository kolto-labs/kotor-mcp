//! Native Odyssey sound emitter blueprints and GIT placement.

use odyssey_formats::gff::{FieldValue, GffField, GffFile, GffStruct};
use serde::Deserialize;

use crate::{EditError, Result};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blueprint {
    pub resref: String,
    pub tag: String,
    pub sounds: Vec<String>,
    pub volume: u8,
    pub priority: u8,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub looping: bool,
    #[serde(default)]
    pub continuous: bool,
    #[serde(default)]
    pub random: bool,
    #[serde(default)]
    pub interval_ms: u32,
    pub distance: Option<Distance>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Distance {
    pub min: f32,
    pub max: f32,
}

fn invalid(path: &str, expected: &str) -> EditError {
    EditError::InvalidValue {
        path: path.into(),
        expected_type: expected.into(),
    }
}

fn validate_resref(path: &str, value: &str) -> Result<()> {
    if value.is_empty()
        || value.len() > 16
        || !value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_')
    {
        return Err(invalid(
            path,
            "nonempty ResRef of up to 16 ASCII letters, digits, or underscores",
        ));
    }
    Ok(())
}

/// Build a reusable sound emitter. The audio resources and priority table are supplied separately.
pub fn build_blueprint(spec: &Blueprint) -> Result<GffFile> {
    validate_resref("resref", &spec.resref)?;
    if spec.tag.trim().is_empty() || spec.tag.chars().any(|c| c == '\0' || u32::from(c) > 255) {
        return Err(invalid("tag", "nonempty Latin-1 text without NUL"));
    }
    if spec.sounds.is_empty() {
        return Err(invalid("sounds", "at least one audio ResRef"));
    }
    if spec.volume > 127 {
        return Err(invalid("volume", "volume from 0 to 127"));
    }
    let mut sounds = Vec::with_capacity(spec.sounds.len());
    for sound in &spec.sounds {
        validate_resref("sounds", sound)?;
        let mut entry = GffStruct::new();
        entry.type_id = 0;
        entry.add_field(GffField::new(
            "Sound",
            FieldValue::ResRef(sound.to_ascii_lowercase()),
        ));
        sounds.push(entry);
    }
    let (min, max) = match &spec.distance {
        Some(distance)
            if distance.min.is_finite()
                && distance.max.is_finite()
                && distance.min >= 0.0
                && distance.max > distance.min =>
        {
            (distance.min, distance.max)
        }
        Some(_) => return Err(invalid("distance", "finite distances with 0 <= min < max")),
        // The standard non-positional template still carries range defaults.
        None => (1.0, 10.0),
    };
    let mut file = GffFile::new_file("UTS ", "sound.uts");
    for (label, value) in [
        ("Tag", FieldValue::ExoString(spec.tag.clone())),
        (
            "TemplateResRef",
            FieldValue::ResRef(spec.resref.to_ascii_lowercase()),
        ),
        ("Active", FieldValue::Byte(u8::from(spec.active))),
        ("Continuous", FieldValue::Byte(u8::from(spec.continuous))),
        ("Looping", FieldValue::Byte(u8::from(spec.looping))),
        ("Random", FieldValue::Byte(u8::from(spec.random))),
        (
            "Positional",
            FieldValue::Byte(u8::from(spec.distance.is_some())),
        ),
        ("MinDistance", FieldValue::Float(min)),
        ("MaxDistance", FieldValue::Float(max)),
        ("Interval", FieldValue::Dword(spec.interval_ms)),
        ("Volume", FieldValue::Byte(spec.volume)),
        ("Priority", FieldValue::Byte(spec.priority)),
        ("Hours", FieldValue::Dword(0)),
        ("Times", FieldValue::Byte(3)),
        ("Sounds", FieldValue::List(sounds)),
    ] {
        file.root.add_field(GffField::new(label, value));
    }
    Ok(file)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    pub template: String,
    pub position: [f32; 3],
}

/// Append an emitter instance, leaving playback settings in the UTS.
pub fn add_sound_emitter(git: &mut GffFile, placement: &Placement) -> Result<()> {
    const LIST: &str = "SoundList";
    if git.type_name().trim() != "GIT" {
        return Err(invalid(LIST, "an area GIT resource"));
    }
    validate_resref("template", &placement.template)?;
    if placement.position.iter().any(|point| !point.is_finite()) {
        return Err(invalid("position", "three finite coordinates"));
    }
    let entry = placement_row(&placement.template, placement.position);
    match git.root.field_mut(LIST) {
        Some(field) => {
            let FieldValue::List(entries) = &mut field.value else {
                return Err(invalid(LIST, "a native sound list"));
            };
            entries.push(entry);
        }
        None => git
            .root
            .add_field(GffField::new(LIST, FieldValue::List(vec![entry]))),
    }
    Ok(())
}

pub(crate) fn placement_row(template: &str, [x, y, z]: [f32; 3]) -> GffStruct {
    let mut entry = GffStruct::new();
    entry.type_id = 6;
    for (label, value) in [
        (
            "TemplateResRef",
            FieldValue::ResRef(template.to_ascii_lowercase()),
        ),
        ("GeneratedType", FieldValue::Dword(0)),
        ("XPosition", FieldValue::Float(x)),
        ("YPosition", FieldValue::Float(y)),
        ("ZPosition", FieldValue::Float(z)),
    ] {
        entry.add_field(GffField::new(label, value));
    }
    entry
}
