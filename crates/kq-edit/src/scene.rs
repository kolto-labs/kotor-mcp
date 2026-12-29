//! Unified scene-graph lifecycle for placed Odyssey area GIT entities.
//!
//! Covers all nine GIT entity lists with native field layouts matching the
//! placement builders in this crate (`creature`, `door`, `placeable`,
//! `waypoint`, `trigger`, `sound_emitter`, `store`, `encounter`, `camera`).

use odyssey_formats::gff::{FieldValue as F, GffField, GffFile, GffStruct};
use serde::{Deserialize, Serialize};

use crate::{EditError, Result};

/// Placed entity categories in an Odyssey area GIT.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    Creature,
    Door,
    Placeable,
    Waypoint,
    Trigger,
    Sound,
    Store,
    Encounter,
    Camera,
}

impl EntityKind {
    pub const ALL: [Self; 9] = [
        Self::Creature,
        Self::Door,
        Self::Placeable,
        Self::Waypoint,
        Self::Trigger,
        Self::Sound,
        Self::Store,
        Self::Encounter,
        Self::Camera,
    ];

    /// Native GFF list label in an area GIT root struct.
    pub const fn list_name(self) -> &'static str {
        match self {
            Self::Creature => "Creature List",
            Self::Door => "Door List",
            Self::Placeable => "Placeable List",
            Self::Waypoint => "WaypointList",
            Self::Trigger => "TriggerList",
            Self::Sound => "SoundList",
            Self::Store => "StoreList",
            Self::Encounter => "Encounter List",
            Self::Camera => "CameraList",
        }
    }

    const fn resref_field(self) -> Option<&'static str> {
        match self {
            Self::Store => Some("ResRef"),
            Self::Camera => None,
            _ => Some("TemplateResRef"),
        }
    }

    const fn pos_fields(self) -> Option<(&'static str, &'static str, &'static str)> {
        match self {
            Self::Door | Self::Placeable => Some(("X", "Y", "Z")),
            Self::Camera => None,
            _ => Some(("XPosition", "YPosition", "ZPosition")),
        }
    }

    const fn uses_bearing_field(self) -> bool {
        matches!(self, Self::Door | Self::Placeable)
    }

    const fn uses_xy_orientation(self) -> bool {
        matches!(self, Self::Creature | Self::Waypoint | Self::Store)
    }
}

/// Summary of one placed entity in an area GIT.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SceneEntity {
    pub kind: EntityKind,
    pub index: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera_id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<[f32; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bearing: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub xy_orientation: Option<[f32; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orientation: Option<[f32; 4]>,
}

/// Partial transform applied to an existing placed entity.
///
/// `position` and `translate` are mutually exclusive. Setting `bearing` updates
/// `Bearing` directly on doors/placeables and sets `XOrientation = -sin(b)`,
/// `YOrientation = cos(b)` on creatures/waypoints/stores (0 radians faces +Y).
/// Moving or translating an encounter shifts its absolute `SpawnPointList`
/// coordinates by the same delta while keeping relative `Geometry` intact.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransformSpec {
    #[serde(default)]
    pub position: Option<[f32; 3]>,
    #[serde(default)]
    pub translate: Option<[f32; 3]>,
    #[serde(default)]
    pub bearing: Option<f32>,
    #[serde(default)]
    pub orientation: Option<[f32; 4]>,
}

fn require_git(area: &GffFile, path: &str) -> Result<()> {
    if area.type_name().trim() != "GIT" {
        return Err(EditError::TypeMismatch {
            path: path.into(),
            message: "scene operations require an area GIT".into(),
        });
    }
    Ok(())
}

fn invalid(path: impl Into<String>, expected: &str) -> EditError {
    EditError::InvalidValue {
        path: path.into(),
        expected_type: expected.into(),
    }
}

fn read_float(row: &GffStruct, label: &str) -> Option<f32> {
    match row.field(label).map(|f| &f.value) {
        Some(F::Float(v)) => Some(*v),
        _ => None,
    }
}

fn set_field_value(row: &mut GffStruct, label: &str, value: F) {
    if let Some(field) = row.field_mut(label) {
        field.value = value;
    } else {
        row.add_field(GffField::new(label, value));
    }
}

fn read_position(row: &GffStruct, kind: EntityKind) -> Option<[f32; 3]> {
    if let Some((lx, ly, lz)) = kind.pos_fields() {
        Some([
            read_float(row, lx)?,
            read_float(row, ly)?,
            read_float(row, lz)?,
        ])
    } else {
        match row.field("Position").map(|f| &f.value) {
            Some(F::Position(p)) => Some(*p),
            _ => None,
        }
    }
}

fn entity_summary(kind: EntityKind, index: usize, row: &GffStruct) -> SceneEntity {
    let resref = kind
        .resref_field()
        .and_then(|label| match row.field(label).map(|f| &f.value) {
            Some(F::ResRef(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        });
    let tag = match row.field("Tag").map(|f| &f.value) {
        Some(F::ExoString(s)) if !s.is_empty() => Some(s.clone()),
        _ => None,
    };
    let camera_id = if kind == EntityKind::Camera {
        match row.field("CameraID").map(|f| &f.value) {
            Some(F::Int(id)) => Some(*id),
            _ => None,
        }
    } else {
        None
    };
    let position = read_position(row, kind);
    let bearing = if kind.uses_bearing_field() {
        read_float(row, "Bearing")
    } else {
        None
    };
    let xy_orientation = if kind.uses_xy_orientation() {
        match (
            read_float(row, "XOrientation"),
            read_float(row, "YOrientation"),
        ) {
            (Some(x), Some(y)) => Some([x, y]),
            _ => None,
        }
    } else {
        None
    };
    let orientation = if kind == EntityKind::Camera {
        match row.field("Orientation").map(|f| &f.value) {
            Some(F::Orientation(q)) => Some(*q),
            _ => None,
        }
    } else {
        None
    };

    SceneEntity {
        kind,
        index,
        resref,
        tag,
        camera_id,
        position,
        bearing,
        xy_orientation,
        orientation,
    }
}

/// List placed entities in an area GIT, optionally filtered to one [`EntityKind`].
pub fn list_entities(area: &GffFile, filter_kind: Option<EntityKind>) -> Result<Vec<SceneEntity>> {
    require_git(area, "GIT")?;
    let mut out = Vec::new();
    let kinds: &[EntityKind] = match &filter_kind {
        Some(k) => std::slice::from_ref(k),
        None => &EntityKind::ALL,
    };
    for &kind in kinds {
        let list = kind.list_name();
        let rows = match area.root.field(list).map(|f| &f.value) {
            None => continue,
            Some(F::List(rows)) => rows,
            Some(_) => {
                return Err(EditError::TypeMismatch {
                    path: list.into(),
                    message: "expected a native entity list".into(),
                });
            }
        };
        for (index, row) in rows.iter().enumerate() {
            out.push(entity_summary(kind, index, row));
        }
    }
    Ok(out)
}

fn validate_transform(kind: EntityKind, spec: &TransformSpec) -> Result<()> {
    if spec.position.is_none()
        && spec.translate.is_none()
        && spec.bearing.is_none()
        && spec.orientation.is_none()
    {
        return Err(invalid(
            "transform",
            "at least one of position, translate, bearing, or orientation",
        ));
    }
    if spec.position.is_some() && spec.translate.is_some() {
        return Err(invalid(
            "position/translate",
            "either position or translate, not both",
        ));
    }
    if let Some(p) = spec.position {
        if !p.iter().all(|v| v.is_finite()) {
            return Err(invalid("position", "three finite floats"));
        }
    }
    if let Some(d) = spec.translate {
        if !d.iter().all(|v| v.is_finite()) {
            return Err(invalid("translate", "three finite floats"));
        }
    }
    if let Some(b) = spec.bearing {
        if !b.is_finite() {
            return Err(invalid("bearing", "a finite angle in radians"));
        }
        if !(kind.uses_bearing_field() || kind.uses_xy_orientation()) {
            return Err(invalid(
                "bearing",
                "door, placeable, creature, waypoint, or store entity",
            ));
        }
    }
    if let Some(q) = spec.orientation {
        if !q.iter().all(|v| v.is_finite()) {
            return Err(invalid("orientation", "four finite quaternion floats"));
        }
        if kind != EntityKind::Camera {
            return Err(invalid("orientation", "camera entity"));
        }
    }
    Ok(())
}

/// Transform a placed entity in place without altering unrelated fields or entities.
pub fn transform_entity(
    area: &mut GffFile,
    kind: EntityKind,
    index: usize,
    spec: &TransformSpec,
) -> Result<SceneEntity> {
    let list = kind.list_name();
    require_git(area, list)?;
    validate_transform(kind, spec)?;

    let rows = match area.root.field_mut(list).map(|f| &mut f.value) {
        None => {
            return Err(EditError::NotFound {
                path: format!("{list}[{index}]"),
            });
        }
        Some(F::List(rows)) => rows,
        Some(_) => {
            return Err(EditError::TypeMismatch {
                path: list.into(),
                message: "expected a native entity list".into(),
            });
        }
    };
    let Some(row) = rows.get_mut(index) else {
        return Err(EditError::NotFound {
            path: format!("{list}[{index}]"),
        });
    };

    // Precompute and validate any new position and encounter spawn shifts before mutating.
    let new_pos_and_delta: Option<([f32; 3], [f32; 3])> = match (spec.position, spec.translate) {
        (Some(target), None) => {
            let delta = read_position(row, kind)
                .map(|old| [target[0] - old[0], target[1] - old[1], target[2] - old[2]])
                .unwrap_or([0.0, 0.0, 0.0]);
            Some((target, delta))
        }
        (None, Some(delta)) => {
            let old = read_position(row, kind).ok_or_else(|| {
                invalid(
                    format!("{list}[{index}].position"),
                    "existing finite position to translate",
                )
            })?;
            let target = [old[0] + delta[0], old[1] + delta[1], old[2] + delta[2]];
            if !target.iter().all(|v| v.is_finite()) {
                return Err(invalid("translate", "finite resulting position"));
            }
            Some((target, delta))
        }
        _ => None,
    };

    if kind == EntityKind::Encounter {
        if let Some((_, delta)) = new_pos_and_delta {
            if delta.iter().any(|&d| d != 0.0) {
                if !delta.iter().all(|v| v.is_finite()) {
                    return Err(invalid("position", "finite encounter offset"));
                }
                if let Some(spawns) = row.field("SpawnPointList") {
                    let F::List(points) = &spawns.value else {
                        return Err(EditError::TypeMismatch {
                            path: format!("{list}[{index}].SpawnPointList"),
                            message: "expected a native spawn point list".into(),
                        });
                    };
                    for (sp_idx, pt) in points.iter().enumerate() {
                        for (label, d) in ["X", "Y", "Z"].into_iter().zip(delta) {
                            let Some(v) = read_float(pt, label) else {
                                return Err(invalid(
                                    format!("{list}[{index}].SpawnPointList[{sp_idx}].{label}"),
                                    "a native Float coordinate",
                                ));
                            };
                            if !(v + d).is_finite() {
                                return Err(invalid(
                                    format!("{list}[{index}].SpawnPointList[{sp_idx}].{label}"),
                                    "finite shifted spawn coordinate",
                                ));
                            }
                        }
                    }
                }
            }
        }
    }

    // Apply validated mutations.
    if let Some((target, delta)) = new_pos_and_delta {
        if let Some((lx, ly, lz)) = kind.pos_fields() {
            set_field_value(row, lx, F::Float(target[0]));
            set_field_value(row, ly, F::Float(target[1]));
            set_field_value(row, lz, F::Float(target[2]));
        } else {
            set_field_value(row, "Position", F::Position(target));
        }

        if kind == EntityKind::Encounter && delta.iter().any(|&d| d != 0.0) {
            if let Some(F::List(points)) = row.field_mut("SpawnPointList").map(|f| &mut f.value) {
                for pt in points.iter_mut() {
                    for (label, d) in ["X", "Y", "Z"].into_iter().zip(delta) {
                        if let Some(F::Float(v)) = pt.field_mut(label).map(|f| &mut f.value) {
                            *v += d;
                        }
                    }
                }
            }
        }
    }

    if let Some(b) = spec.bearing {
        if kind.uses_bearing_field() {
            set_field_value(row, "Bearing", F::Float(b));
        } else {
            let (sine, cosine) = b.sin_cos();
            set_field_value(row, "XOrientation", F::Float(-sine));
            set_field_value(row, "YOrientation", F::Float(cosine));
        }
    }

    if let Some(q) = spec.orientation {
        set_field_value(row, "Orientation", F::Orientation(q));
    }

    Ok(entity_summary(kind, index, row))
}

/// Remove a placed entity by kind and zero-based list index, returning its summary.
pub fn remove_entity(area: &mut GffFile, kind: EntityKind, index: usize) -> Result<SceneEntity> {
    let list = kind.list_name();
    require_git(area, list)?;
    let rows = match area.root.field_mut(list).map(|f| &mut f.value) {
        None => {
            return Err(EditError::NotFound {
                path: format!("{list}[{index}]"),
            });
        }
        Some(F::List(rows)) => rows,
        Some(_) => {
            return Err(EditError::TypeMismatch {
                path: list.into(),
                message: "expected a native entity list".into(),
            });
        }
    };
    if index >= rows.len() {
        return Err(EditError::NotFound {
            path: format!("{list}[{index}]"),
        });
    }
    let removed = rows.remove(index);
    Ok(entity_summary(kind, index, &removed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        camera, creature, door, encounter, placeable, sound_emitter, store, trigger, waypoint,
    };

    fn full_test_git() -> GffFile {
        let mut git = GffFile::new_file("GIT ", "area.git");
        creature::add_creature(
            &mut git,
            &creature::Placement {
                template: "npc_guide".into(),
                position: [1.0, 2.0, 3.0],
                bearing: 0.0,
            },
        )
        .unwrap();
        door::add_door(
            &mut git,
            &door::Placement {
                template: "gate_01".into(),
                tag: "GATE_ONE".into(),
                position: [4.0, 5.0, 6.0],
                bearing: 0.5,
                transition: None,
            },
        )
        .unwrap();
        placeable::add_placeable(
            &mut git,
            &placeable::Placeable {
                template: "crate_01".into(),
                position: [7.0, 8.0, 9.0],
                bearing: 1.0,
            },
        )
        .unwrap();
        waypoint::add_waypoint(
            &mut git,
            &waypoint::Waypoint {
                tag: "WP_START".into(),
                position: [10.0, 11.0, 12.0],
                bearing_degrees: 0.0,
                template: Some("wp_tmpl".into()),
                name: None,
                map_note: None,
            },
        )
        .unwrap();
        trigger::add_trigger(
            &mut git,
            &trigger::Trigger {
                tag: "TRG_01".into(),
                template: "trg_tmpl".into(),
                position: [13.0, 14.0, 15.0],
                geometry: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                transition: None,
            },
        )
        .unwrap();
        sound_emitter::add_sound_emitter(
            &mut git,
            &sound_emitter::Placement {
                template: "snd_hum".into(),
                position: [16.0, 17.0, 18.0],
            },
        )
        .unwrap();
        store::add_store(
            &mut git,
            &store::Placement {
                template: "shop_01".into(),
                position: [19.0, 20.0, 21.0],
                bearing: 0.0,
            },
        )
        .unwrap();
        encounter::add_encounter(
            &mut git,
            &encounter::Placement {
                template: "enc_01".into(),
                position: [22.0, 23.0, 24.0],
                geometry: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]],
                spawn_points: vec![encounter::SpawnPoint {
                    position: [25.0, 26.0, 24.0],
                    orientation: 0.25,
                }],
            },
        )
        .unwrap();
        camera::add_camera(
            &mut git,
            &camera::Camera {
                camera_id: 7,
                position: [30.0, 31.0, 32.0],
                orientation: [0.0, 0.0, 0.0, 1.0],
                field_of_view: 55.0,
                height: 2.0,
                pitch: 80.0,
                mic_range: None,
            },
        )
        .unwrap();
        git
    }

    #[test]
    fn lists_all_nine_kinds_and_filters() {
        let git = full_test_git();
        let all = list_entities(&git, None).unwrap();
        assert_eq!(all.len(), 9);
        assert_eq!(all[0].kind, EntityKind::Creature);
        assert_eq!(all[0].resref.as_deref(), Some("npc_guide"));
        assert_eq!(all[1].tag.as_deref(), Some("GATE_ONE"));
        assert_eq!(all[6].kind, EntityKind::Store);
        assert_eq!(all[6].resref.as_deref(), Some("shop_01"));
        assert_eq!(all[8].kind, EntityKind::Camera);
        assert_eq!(all[8].camera_id, Some(7));

        let doors = list_entities(&git, Some(EntityKind::Door)).unwrap();
        assert_eq!(doors.len(), 1);
        assert_eq!(doors[0].position, Some([4.0, 5.0, 6.0]));

        let empty = GffFile::new_file("GIT ", "empty.git");
        assert!(list_entities(&empty, None).unwrap().is_empty());

        let not_git = GffFile::new_file("ARE ", "area.are");
        assert!(list_entities(&not_git, None).is_err());
    }

    #[test]
    fn transforms_positions_bearings_orientations_and_encounter_spawns() {
        let mut git = full_test_git();

        // Door absolute position + bearing preserves Tag.
        let door = transform_entity(
            &mut git,
            EntityKind::Door,
            0,
            &TransformSpec {
                position: Some([10.0, 20.0, 30.0]),
                bearing: Some(1.25),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(door.position, Some([10.0, 20.0, 30.0]));
        assert_eq!(door.bearing, Some(1.25));
        assert_eq!(door.tag.as_deref(), Some("GATE_ONE"));

        // Creature relative translate + bearing converts to (-sin, cos).
        let angle = std::f32::consts::FRAC_PI_2;
        let creature = transform_entity(
            &mut git,
            EntityKind::Creature,
            0,
            &TransformSpec {
                translate: Some([2.0, -1.0, 0.5]),
                bearing: Some(angle),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(creature.position, Some([3.0, 1.0, 3.5]));
        let xy = creature.xy_orientation.unwrap();
        assert!((xy[0] + 1.0).abs() < 1e-6);
        assert!(xy[1].abs() < 1e-6);

        // Encounter translate shifts SpawnPointList by the same delta and preserves relative Geometry.
        let enc = transform_entity(
            &mut git,
            EntityKind::Encounter,
            0,
            &TransformSpec {
                translate: Some([10.0, -5.0, 2.0]),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(enc.position, Some([32.0, 18.0, 26.0]));
        let F::List(enc_rows) = &git.root.field("Encounter List").unwrap().value else {
            panic!();
        };
        let F::List(spawns) = &enc_rows[0].field("SpawnPointList").unwrap().value else {
            panic!();
        };
        assert_eq!(spawns[0].field("X").unwrap().value, F::Float(35.0));
        assert_eq!(spawns[0].field("Y").unwrap().value, F::Float(21.0));
        assert_eq!(spawns[0].field("Z").unwrap().value, F::Float(26.0));
        let F::List(geom) = &enc_rows[0].field("Geometry").unwrap().value else {
            panic!();
        };
        assert_eq!(geom[1].field("X").unwrap().value, F::Float(2.0));

        // Camera orientation update preserves CameraID and FOV.
        let cam = transform_entity(
            &mut git,
            EntityKind::Camera,
            0,
            &TransformSpec {
                position: Some([1.0, 2.0, 3.0]),
                orientation: Some([0.0, 0.707, 0.0, 0.707]),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(cam.position, Some([1.0, 2.0, 3.0]));
        assert_eq!(cam.orientation, Some([0.0, 0.707, 0.0, 0.707]));
        assert_eq!(cam.camera_id, Some(7));
    }

    #[test]
    fn rejects_invalid_transforms_without_mutating() {
        let mut git = full_test_git();
        let before = git.to_bytes().unwrap();

        assert!(
            transform_entity(&mut git, EntityKind::Door, 0, &TransformSpec::default()).is_err()
        );
        assert!(transform_entity(
            &mut git,
            EntityKind::Door,
            0,
            &TransformSpec {
                position: Some([0.0; 3]),
                translate: Some([1.0; 3]),
                ..Default::default()
            }
        )
        .is_err());
        assert!(transform_entity(
            &mut git,
            EntityKind::Door,
            0,
            &TransformSpec {
                position: Some([f32::NAN, 0.0, 0.0]),
                ..Default::default()
            }
        )
        .is_err());
        assert!(transform_entity(
            &mut git,
            EntityKind::Camera,
            0,
            &TransformSpec {
                bearing: Some(0.5),
                ..Default::default()
            }
        )
        .is_err());
        assert!(transform_entity(
            &mut git,
            EntityKind::Trigger,
            0,
            &TransformSpec {
                bearing: Some(0.5),
                ..Default::default()
            }
        )
        .is_err());
        assert!(transform_entity(
            &mut git,
            EntityKind::Door,
            0,
            &TransformSpec {
                orientation: Some([0.0, 0.0, 0.0, 1.0]),
                ..Default::default()
            }
        )
        .is_err());
        assert!(transform_entity(
            &mut git,
            EntityKind::Door,
            5,
            &TransformSpec {
                bearing: Some(0.5),
                ..Default::default()
            }
        )
        .is_err());

        assert_eq!(git.to_bytes().unwrap(), before);
    }

    #[test]
    fn removes_entity_and_preserves_other_lists() {
        let mut git = full_test_git();
        door::add_door(
            &mut git,
            &door::Placement {
                template: "gate_02".into(),
                tag: "GATE_TWO".into(),
                position: [50.0, 60.0, 70.0],
                bearing: 0.0,
                transition: None,
            },
        )
        .unwrap();

        let removed = remove_entity(&mut git, EntityKind::Door, 0).unwrap();
        assert_eq!(removed.tag.as_deref(), Some("GATE_ONE"));

        let doors = list_entities(&git, Some(EntityKind::Door)).unwrap();
        assert_eq!(doors.len(), 1);
        assert_eq!(doors[0].tag.as_deref(), Some("GATE_TWO"));
        assert_eq!(doors[0].index, 0);

        let all = list_entities(&git, None).unwrap();
        assert_eq!(all.len(), 9);
        assert!(remove_entity(&mut git, EntityKind::Door, 1).is_err());
    }
}
