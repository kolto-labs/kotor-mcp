//! Audio settings in the native Odyssey GIT AreaProperties structure.

use crate::{EditError, Result};
use odyssey_formats::gff::{FieldValue as F, GffField, GffFile, GffStruct};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioSettings {
    pub ambient_day: Option<i32>,
    pub ambient_day_volume: Option<i32>,
    pub ambient_night: Option<i32>,
    pub ambient_night_volume: Option<i32>,
    pub environment: Option<i32>,
    pub music_day: Option<i32>,
    pub music_night: Option<i32>,
    pub music_battle: Option<i32>,
    pub music_delay: Option<i32>,
}

/// Apply selected native audio settings without replacing the area's placements.
pub fn set_area_audio(area: &mut GffFile, audio: &AudioSettings) -> Result<()> {
    if area.type_name().trim() != "GIT" {
        return Err(EditError::TypeMismatch {
            path: "AreaProperties".into(),
            message: "area audio requires an area GIT".into(),
        });
    }
    let fields = [
        ("AmbientSndDay", audio.ambient_day),
        ("AmbientSndDayVol", audio.ambient_day_volume),
        ("AmbientSndNight", audio.ambient_night),
        ("AmbientSndNitVol", audio.ambient_night_volume),
        ("EnvAudio", audio.environment),
        ("MusicDay", audio.music_day),
        ("MusicNight", audio.music_night),
        ("MusicBattle", audio.music_battle),
        ("MusicDelay", audio.music_delay),
    ];
    if fields.iter().all(|(_, value)| value.is_none()) {
        return Err(EditError::InvalidValue {
            path: "audio".into(),
            expected_type: "at least one area audio setting".into(),
        });
    }
    let mut new_properties = GffStruct::new();
    new_properties.type_id = 100;
    let properties = match area.root.field_mut("AreaProperties") {
        Some(field) => {
            let F::Struct(properties) = &mut field.value else {
                return Err(EditError::TypeMismatch {
                    path: "AreaProperties".into(),
                    message: "expected a nested AreaProperties structure".into(),
                });
            };
            properties
        }
        None => &mut new_properties,
    };
    for (label, value) in fields {
        if let Some(value) = value {
            let value = F::Int(value);
            if let Some(field) = properties.field_mut(label) {
                field.value = value;
            } else {
                properties.add_field(GffField::new(label, value));
            }
        }
    }
    if !new_properties.is_empty() {
        area.root
            .add_field(GffField::new("AreaProperties", F::Struct(new_properties)));
    }
    Ok(())
}
