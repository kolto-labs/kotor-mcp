//! Odyssey encounter templates and native area placement.

use crate::{item::valid_resref, trigger::has_polygon_area, EditError, Result};
use odyssey_formats::gff::{FieldValue as F, GffField, GffFile, GffStruct};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blueprint {
    pub resref: String,
    pub tag: String,
    pub faction: u32,
    pub difficulty_index: i32,
    pub recommended_creatures: i32,
    pub max_creatures: i32,
    pub creatures: Vec<Creature>,
    #[serde(default = "enabled")]
    pub active: bool,
    #[serde(default = "enabled")]
    pub player_only: bool,
    #[serde(default)]
    pub respawn: Option<Respawn>,
    #[serde(default)]
    pub on_entered: Option<String>,
    #[serde(default)]
    pub on_exit: Option<String>,
    #[serde(default)]
    pub on_exhausted: Option<String>,
    #[serde(default)]
    pub on_heartbeat: Option<String>,
    #[serde(default)]
    pub on_user_defined: Option<String>,
}

fn enabled() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Creature {
    pub template: String,
    pub appearance: i32,
    pub challenge_rating: f32,
    #[serde(default)]
    pub single_spawn: bool,
    /// KotOR II only. Omit when targeting KotOR I.
    #[serde(default)]
    pub guaranteed_count: Option<i32>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Respawn {
    pub delay_seconds: i32,
    /// Further waves after the first. Use -1 for unlimited waves.
    pub count: i32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    pub template: String,
    pub position: [f32; 3],
    /// Activation polygon vertices relative to position.
    pub geometry: Vec<[f32; 3]>,
    #[serde(default)]
    pub spawn_points: Vec<SpawnPoint>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpawnPoint {
    /// Absolute area coordinates.
    pub position: [f32; 3],
    pub orientation: f32,
}

fn invalid(path: impl Into<String>, expected: &str) -> EditError {
    EditError::InvalidValue {
        path: path.into(),
        expected_type: expected.into(),
    }
}

fn put(node: &mut GffStruct, fields: impl IntoIterator<Item = (&'static str, F)>) {
    for (label, value) in fields {
        node.add_field(GffField::new(label, value));
    }
}

/// Create an encounter template for the specified UTC resources and spawn limits.
pub fn build_blueprint(spec: &Blueprint) -> Result<GffFile> {
    if !valid_resref(&spec.resref) {
        return Err(invalid("resref", "a valid UTE ResRef"));
    }
    if spec.tag.trim().is_empty() || spec.tag.chars().any(|c| c == '\0' || u32::from(c) > 255) {
        return Err(invalid("tag", "nonblank Latin-1 text without NUL"));
    }
    if spec.recommended_creatures < 1 || spec.max_creatures < spec.recommended_creatures {
        return Err(invalid(
            "recommended_creatures/max_creatures",
            "positive creature counts with maximum at least the recommended count",
        ));
    }
    if spec.creatures.is_empty() {
        return Err(invalid("creatures", "at least one UTC template"));
    }
    if spec.respawn.as_ref().is_some_and(|respawn| {
        !(0..=i32::MAX / 1000).contains(&respawn.delay_seconds)
            || (respawn.count != -1 && respawn.count < 1)
    }) {
        return Err(invalid(
            "respawn",
            "a nonnegative delay that fits in milliseconds and a positive count or -1",
        ));
    }
    let creatures = spec
        .creatures
        .iter()
        .enumerate()
        .map(|(index, creature)| {
            let path = format!("creatures[{index}]");
            if !valid_resref(&creature.template) {
                return Err(invalid(format!("{path}.template"), "a valid UTC ResRef"));
            }
            if !creature.challenge_rating.is_finite() || creature.challenge_rating < 0.0 {
                return Err(invalid(
                    format!("{path}.challenge_rating"),
                    "a finite nonnegative challenge rating",
                ));
            }
            let mut row = GffStruct::new();
            put(
                &mut row,
                [
                    ("ResRef", F::ResRef(creature.template.to_ascii_lowercase())),
                    ("Appearance", F::Int(creature.appearance)),
                    ("CR", F::Float(creature.challenge_rating)),
                    ("SingleSpawn", F::Byte(u8::from(creature.single_spawn))),
                ],
            );
            if let Some(count) = creature.guaranteed_count {
                if !(0..=spec.max_creatures).contains(&count) || (creature.single_spawn && count > 1)
                {
                    return Err(invalid(
                        format!("{path}.guaranteed_count"),
                        "a count up to the encounter maximum, or at most one for a single-spawn row",
                    ));
                }
                put(&mut row, [("GuaranteedCount", F::Int(count))]);
            }
            Ok(row)
        })
        .collect::<Result<Vec<_>>>()?;
    let mut file = GffFile::new_file("UTE ", "encounter.ute");
    put(
        &mut file.root,
        [
            (
                "TemplateResRef",
                F::ResRef(spec.resref.to_ascii_lowercase()),
            ),
            ("Tag", F::ExoString(spec.tag.clone())),
            ("Faction", F::Dword(spec.faction)),
            ("DifficultyIndex", F::Int(spec.difficulty_index)),
            ("RecCreatures", F::Int(spec.recommended_creatures)),
            ("MaxCreatures", F::Int(spec.max_creatures)),
            ("Active", F::Byte(u8::from(spec.active))),
            ("PlayerOnly", F::Byte(u8::from(spec.player_only))),
            // Retail templates use 1 even when Reset is disabled. Both flags
            // must be set for the engine's timed respawn path to run.
            ("SpawnOption", F::Int(1)),
            ("Reset", F::Byte(u8::from(spec.respawn.is_some()))),
            (
                "ResetTime",
                F::Int(spec.respawn.as_ref().map_or(0, |r| r.delay_seconds)),
            ),
            (
                "Respawns",
                F::Int(spec.respawn.as_ref().map_or(0, |r| r.count)),
            ),
            ("CreatureList", F::List(creatures)),
        ],
    );
    for (field, script) in [
        ("OnEntered", &spec.on_entered),
        ("OnExit", &spec.on_exit),
        ("OnExhausted", &spec.on_exhausted),
        ("OnHeartbeat", &spec.on_heartbeat),
        ("OnUserDefined", &spec.on_user_defined),
    ] {
        if let Some(script) = script {
            if !valid_resref(script) {
                return Err(invalid(field, "a valid NCS ResRef"));
            }
            put(
                &mut file.root,
                [(field, F::ResRef(script.to_ascii_lowercase()))],
            );
        }
    }
    Ok(file)
}

pub(crate) fn point(type_id: u32, [x, y, z]: [f32; 3]) -> GffStruct {
    let mut result = GffStruct::new();
    result.type_id = type_id;
    put(
        &mut result,
        [("X", F::Float(x)), ("Y", F::Float(y)), ("Z", F::Float(z))],
    );
    result
}

/// Append an encounter with a relative activation polygon and absolute spawn points.
pub fn add_encounter(area: &mut GffFile, placement: &Placement) -> Result<usize> {
    const LIST: &str = "Encounter List";
    if area.type_name().trim() != "GIT" {
        return Err(EditError::TypeMismatch {
            path: LIST.into(),
            message: "encounter placement requires an area GIT".into(),
        });
    }
    if !valid_resref(&placement.template) {
        return Err(invalid("template", "a valid UTE ResRef"));
    }
    if !placement.position.iter().all(|v| v.is_finite())
        || !placement.geometry.iter().all(|vertex| {
            vertex
                .iter()
                .zip(placement.position)
                .all(|(offset, origin)| offset.is_finite() && (offset + origin).is_finite())
        })
        || !has_polygon_area(&placement.geometry)
    {
        return Err(invalid(
            "geometry",
            "at least three finite relative points with nonzero XY area",
        ));
    }
    let [x, y, z] = placement.position;
    let geometry = placement
        .geometry
        .iter()
        .map(|&vertex| point(1, vertex))
        .collect();
    let spawn_points = placement
        .spawn_points
        .iter()
        .enumerate()
        .map(|(index, spawn)| {
            if !spawn.position.iter().all(|v| v.is_finite()) || !spawn.orientation.is_finite() {
                return Err(invalid(
                    format!("spawn_points[{index}]"),
                    "finite absolute XYZ and orientation",
                ));
            }
            let mut entry = point(2, spawn.position);
            put(&mut entry, [("Orientation", F::Float(spawn.orientation))]);
            Ok(entry)
        })
        .collect::<Result<Vec<_>>>()?;
    let mut entry = GffStruct::new();
    entry.type_id = 7;
    put(
        &mut entry,
        [
            (
                "TemplateResRef",
                F::ResRef(placement.template.to_ascii_lowercase()),
            ),
            ("XPosition", F::Float(x)),
            ("YPosition", F::Float(y)),
            ("ZPosition", F::Float(z)),
            ("Geometry", F::List(geometry)),
            ("SpawnPointList", F::List(spawn_points)),
        ],
    );
    let Some(field) = area.root.field_mut(LIST) else {
        area.root
            .add_field(GffField::new(LIST, F::List(vec![entry])));
        return Ok(0);
    };
    let F::List(entries) = &mut field.value else {
        return Err(EditError::TypeMismatch {
            path: LIST.into(),
            message: "expected an encounter list".into(),
        });
    };
    let index = entries.len();
    entries.push(entry);
    Ok(index)
}
