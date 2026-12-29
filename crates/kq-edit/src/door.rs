//! Native Odyssey UTD blueprints and preservation of GIT door instances.

use std::collections::BTreeSet;

use odyssey_formats::gff::{ExoLocString, FieldValue, GffField, GffFile, GffStruct};
use serde::Deserialize;

use crate::{EditError, Result};

const LIST: &str = "Door List";

/// An indestructible generic door blueprint using fields shared by K1 and K2.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blueprint {
    pub resref: String,
    pub tag: String,
    pub name: String,
    pub generic_type: u8,
    /// When present, the door starts locked at this Open Lock difficulty class.
    #[serde(default)]
    pub lock_dc: Option<u8>,
    #[serde(default)]
    pub on_open: Option<String>,
}

/// Build a UTD. The destination installation supplies the genericdoors.2da row and model.
pub fn build_blueprint(spec: &Blueprint) -> Result<GffFile> {
    for (path, value) in std::iter::once(("resref", spec.resref.as_str()))
        .chain(spec.on_open.as_deref().map(|name| ("on_open", name)))
    {
        validate_resref(path, value)?;
    }
    validate_text("tag", &spec.tag)?;
    validate_text("name", &spec.name)?;

    let mut file = GffFile::new_file("UTD ", "door.utd");
    let mut name = ExoLocString::new(u32::MAX);
    name.add_string(0, &spec.name)?;
    let locked = u8::from(spec.lock_dc.is_some());
    for (key, value) in [
        (
            "TemplateResRef",
            FieldValue::ResRef(spec.resref.to_ascii_lowercase()),
        ),
        ("Tag", FieldValue::ExoString(spec.tag.clone())),
        ("LocName", FieldValue::ExoLocString(name)),
        ("GenericType", FieldValue::Byte(spec.generic_type)),
        ("Plot", FieldValue::Byte(1)),
        ("Lockable", FieldValue::Byte(locked)),
        ("Locked", FieldValue::Byte(locked)),
        (
            "OpenLockDC",
            FieldValue::Byte(spec.lock_dc.unwrap_or_default()),
        ),
        (
            "OnOpen",
            FieldValue::ResRef(
                spec.on_open
                    .as_deref()
                    .unwrap_or_default()
                    .to_ascii_lowercase(),
            ),
        ),
    ] {
        file.root.add_field(GffField::new(key, value));
    }
    Ok(file)
}

/// A door instance that refers to a UTD resource.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    pub template: String,
    pub tag: String,
    pub position: [f32; 3],
    pub bearing: f32,
    #[serde(default)]
    pub transition: Option<Transition>,
}

/// Link to a named door or waypoint in a destination module.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transition {
    pub module: String,
    pub tag: String,
    pub kind: DestinationKind,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DestinationKind {
    Door,
    Waypoint,
}

/// Append a door, preserving existing GIT fields and door instances.
pub fn add_door(git: &mut GffFile, placement: &Placement) -> Result<()> {
    validate_resref("template", &placement.template)?;
    validate_text("tag", &placement.tag)?;
    if !placement.bearing.is_finite() {
        return Err(invalid("bearing must be finite"));
    }

    let [x, y, z] = placement.position;
    let mut door = GffStruct::new();
    door.type_id = 8;
    for (label, value) in [
        (
            "TemplateResRef",
            FieldValue::ResRef(placement.template.to_ascii_lowercase()),
        ),
        ("Tag", FieldValue::ExoString(placement.tag.clone())),
        ("X", FieldValue::Float(x)),
        ("Y", FieldValue::Float(y)),
        ("Z", FieldValue::Float(z)),
        ("Bearing", FieldValue::Float(placement.bearing)),
    ] {
        door.add_field(GffField::new(label, value));
    }
    if let Some(dest) = &placement.transition {
        validate_resref("transition.module", &dest.module)?;
        validate_text("transition.tag", &dest.tag)?;
        let flag = match dest.kind {
            DestinationKind::Door => 1,
            DestinationKind::Waypoint => 2,
        };
        for (label, value) in [
            (
                "LinkedToModule",
                FieldValue::ResRef(dest.module.to_ascii_lowercase()),
            ),
            ("LinkedTo", FieldValue::ExoString(dest.tag.clone())),
            ("LinkedToFlags", FieldValue::Byte(flag)),
        ] {
            door.add_field(GffField::new(label, value));
        }
    }
    DoorGroup(vec![door]).append_at(git, [0.0; 3])
}

fn validate_resref(path: &str, value: &str) -> Result<()> {
    if value.is_empty()
        || value.len() > 16
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    {
        return Err(EditError::InvalidValue {
            path: path.into(),
            expected_type: "nonempty ResRef of up to 16 ASCII letters, digits, or underscores"
                .into(),
        });
    }
    Ok(())
}

fn validate_text(path: &str, value: &str) -> Result<()> {
    if value.trim().is_empty() || value.chars().any(|c| c == '\0' || u32::from(c) > 255) {
        return Err(EditError::InvalidValue {
            path: path.into(),
            expected_type: "nonempty Latin-1 text without NUL".into(),
        });
    }
    Ok(())
}

/// The ordered door records of a native GIT.
pub struct DoorGroup(Vec<GffStruct>);

impl DoorGroup {
    pub fn from_git(git: &GffFile) -> Result<Self> {
        let rows = rows(git)?;
        for row in rows {
            if row
                .field("TemplateResRef")
                .is_some_and(|field| !matches!(&field.value, FieldValue::ResRef(_)))
            {
                return Err(invalid("TemplateResRef must be a ResRef"));
            }
        }
        Ok(Self(rows.to_vec()))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Nonempty blueprint references. Full inline instances have no template.
    pub fn templates(&self) -> impl Iterator<Item = &str> {
        self.0.iter().filter_map(|row| {
            match row.field("TemplateResRef").map(|field| &field.value) {
                Some(FieldValue::ResRef(name)) if !name.is_empty() => Some(name.as_str()),
                _ => None,
            }
        })
    }

    /// Append instances at a new placement while retaining all other GIT fields.
    pub fn append_at(&self, target: &mut GffFile, delta: [f32; 3]) -> Result<()> {
        self.append_transformed(target, delta, 0.0)
    }

    /// Append instances rotated around Z (in radians) and then translated by `delta`.
    pub fn append_transformed(
        &self,
        target: &mut GffFile,
        delta: [f32; 3],
        rotate_radians: f64,
    ) -> Result<()> {
        if !delta.iter().all(|value| value.is_finite()) {
            return Err(invalid("door offset must be finite"));
        }
        if !rotate_radians.is_finite() {
            return Err(invalid("door rotation must be finite"));
        }
        let existing = rows(target)?
            .iter()
            .filter_map(tag)
            .collect::<BTreeSet<_>>();
        let (sin_t, cos_t) = rotate_radians.sin_cos();
        let rotating = rotate_radians != 0.0;
        let mut translated = self.0.clone();
        for row in &mut translated {
            if let Some(tag) = tag(row).filter(|tag| existing.contains(tag)) {
                return Err(invalid(&format!(
                    "door tag {tag:?} already exists in the target GIT"
                )));
            }
            if rotating {
                let x = match row.field("X").map(|f| &f.value) {
                    Some(FieldValue::Float(v)) if v.is_finite() => f64::from(*v),
                    None => 0.0,
                    Some(_) => return Err(invalid("X must be a finite float")),
                };
                let y = match row.field("Y").map(|f| &f.value) {
                    Some(FieldValue::Float(v)) if v.is_finite() => f64::from(*v),
                    None => 0.0,
                    Some(_) => return Err(invalid("Y must be a finite float")),
                };
                let rx = (x * cos_t - y * sin_t) as f32;
                let ry = (x * sin_t + y * cos_t) as f32;
                for (label, value) in [("X", rx), ("Y", ry)] {
                    if !value.is_finite() {
                        return Err(invalid(&format!(
                            "{label} exceeds the door coordinate range"
                        )));
                    }
                    match row.field_mut(label).map(|f| &mut f.value) {
                        Some(FieldValue::Float(slot)) => *slot = value,
                        None => row.add_field(GffField::new(label, FieldValue::Float(value))),
                        Some(_) => return Err(invalid(&format!("{label} must be a finite float"))),
                    }
                }
                match row.field_mut("Bearing").map(|f| &mut f.value) {
                    Some(FieldValue::Float(bearing)) if bearing.is_finite() => {
                        let rotated = (f64::from(*bearing) + rotate_radians) as f32;
                        if !rotated.is_finite() {
                            return Err(invalid("Bearing exceeds the finite float range"));
                        }
                        *bearing = rotated;
                    }
                    None => {
                        let rotated = rotate_radians as f32;
                        if !rotated.is_finite() {
                            return Err(invalid("Bearing exceeds the finite float range"));
                        }
                        row.add_field(GffField::new("Bearing", FieldValue::Float(rotated)));
                    }
                    Some(_) => return Err(invalid("Bearing must be a finite float")),
                }
            }
            for (label, shift) in ["X", "Y", "Z"].into_iter().zip(delta) {
                match row.field_mut(label).map(|field| &mut field.value) {
                    Some(FieldValue::Float(value)) if value.is_finite() => {
                        if shift != 0.0 {
                            *value += shift;
                        }
                        if !value.is_finite() {
                            return Err(invalid(&format!(
                                "{label} exceeds the door coordinate range"
                            )));
                        }
                    }
                    None if shift != 0.0 => {
                        row.add_field(GffField::new(label, FieldValue::Float(shift)));
                    }
                    None => {}
                    Some(_) => return Err(invalid(&format!("{label} must be a finite float"))),
                }
            }
        }

        if let Some(field) = target.root.field_mut(LIST) {
            if let FieldValue::List(entries) = &mut field.value {
                entries.extend(translated);
            }
        } else {
            target
                .root
                .add_field(GffField::new(LIST, FieldValue::List(translated)));
        }
        Ok(())
    }
}

fn rows(git: &GffFile) -> Result<&[GffStruct]> {
    if git.type_name().trim() != "GIT" {
        return Err(invalid("door placement requires a GIT"));
    }
    match git.root.field(LIST).map(|field| &field.value) {
        Some(FieldValue::List(rows)) => Ok(rows),
        None => Ok(&[]),
        Some(_) => Err(invalid("expected a list of door instances")),
    }
}

fn tag(row: &GffStruct) -> Option<String> {
    match row.field("Tag").map(|field| &field.value) {
        Some(FieldValue::ExoString(tag)) if !tag.is_empty() => Some(tag.to_ascii_lowercase()),
        _ => None,
    }
}

fn invalid(message: &str) -> EditError {
    EditError::TypeMismatch {
        path: LIST.into(),
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_native_links_and_leaves_git_alone_on_duplicate_or_invalid_position() {
        let mut git = GffFile::new_file("GIT ", "area.git");
        let mut placement = Placement {
            template: "StudyGate".into(),
            tag: "SideExit".into(),
            position: [1.0, 2.0, 3.0],
            bearing: 0.5,
            transition: Some(Transition {
                module: "Annex".into(),
                tag: "Arrival".into(),
                kind: DestinationKind::Waypoint,
            }),
        };
        add_door(&mut git, &placement).unwrap();
        let door = &rows(&git).unwrap()[0];
        assert_eq!(door.type_id, 8);
        for (label, expected) in [
            ("TemplateResRef", FieldValue::ResRef("studygate".into())),
            ("Bearing", FieldValue::Float(0.5)),
            ("LinkedTo", FieldValue::ExoString("Arrival".into())),
            ("LinkedToModule", FieldValue::ResRef("annex".into())),
            ("LinkedToFlags", FieldValue::Byte(2)),
        ] {
            assert_eq!(door.field(label).unwrap().value, expected);
        }

        let before = git.to_bytes().unwrap();
        placement.tag = "sideexit".into();
        assert!(add_door(&mut git, &placement).is_err());
        placement.tag = "other".into();
        placement.position[0] = f32::NAN;
        assert!(add_door(&mut git, &placement).is_err());
        assert_eq!(git.to_bytes().unwrap(), before);
    }

    #[test]
    fn append_shifts_doors_and_preserves_base_and_link_fields() {
        let mut source = GffFile::new_file("GIT ", "doors.git");
        let mut door = GffStruct::new();
        door.type_id = 8;
        for (name, value) in [
            ("Tag", FieldValue::ExoString("docked".into())),
            ("LinkedToModule", FieldValue::ResRef("airlock".into())),
            ("TemplateResRef", FieldValue::ResRef("steel_door".into())),
            ("X", FieldValue::Float(12.0)),
        ] {
            door.add_field(GffField::new(name, value));
        }
        source
            .root
            .add_field(GffField::new(LIST, FieldValue::List(vec![door])));
        let group = DoorGroup::from_git(&source).unwrap();
        assert_eq!(group.templates().collect::<Vec<_>>(), ["steel_door"]);

        let mut target = GffFile::new_file("GIT ", "area.git");
        let base = GffField::new("AreaProperties", FieldValue::Struct(GffStruct::new()));
        target.root.add_field(base.clone());
        group.append_at(&mut target, [16.0, -8.0, 2.0]).unwrap();
        let snapshot = target.to_bytes().unwrap();
        let restored = GffFile::parse(&snapshot, "area.git").unwrap();
        let placed = &rows(&restored).unwrap()[0];
        assert_eq!(placed.field("X").unwrap().value, FieldValue::Float(28.0));
        assert_eq!(placed.field("Y").unwrap().value, FieldValue::Float(-8.0));
        assert_eq!(placed.field("Z").unwrap().value, FieldValue::Float(2.0));
        assert_eq!(
            placed.field("LinkedToModule"),
            rows(&source).unwrap()[0].field("LinkedToModule")
        );
        assert_eq!(restored.root.field("AreaProperties"), Some(&base));
        assert!(group.append_at(&mut target, [0.0; 3]).is_err());
        assert_eq!(target.to_bytes().unwrap(), snapshot);
    }

    #[test]
    fn append_transformed_rotates_xy_and_bearing_around_z() {
        let mut source = GffFile::new_file("GIT ", "doors.git");
        let mut door = GffStruct::new();
        door.type_id = 8;
        for (name, value) in [
            ("Tag", FieldValue::ExoString("rot_door".into())),
            ("TemplateResRef", FieldValue::ResRef("steel_door".into())),
            ("X", FieldValue::Float(2.0)),
            ("Y", FieldValue::Float(0.0)),
            ("Z", FieldValue::Float(1.0)),
            ("Bearing", FieldValue::Float(0.5)),
        ] {
            door.add_field(GffField::new(name, value));
        }
        source
            .root
            .add_field(GffField::new(LIST, FieldValue::List(vec![door])));
        let group = DoorGroup::from_git(&source).unwrap();

        let mut zero_target = GffFile::new_file("GIT ", "zero.git");
        let mut ref_target = GffFile::new_file("GIT ", "ref.git");
        group
            .append_transformed(&mut zero_target, [3.0, -4.0, 5.0], 0.0)
            .unwrap();
        group.append_at(&mut ref_target, [3.0, -4.0, 5.0]).unwrap();
        assert_eq!(
            zero_target.to_bytes().unwrap(),
            ref_target.to_bytes().unwrap()
        );

        let mut rot_target = GffFile::new_file("GIT ", "rot.git");
        group
            .append_transformed(
                &mut rot_target,
                [10.0, 20.0, 3.0],
                std::f64::consts::FRAC_PI_2,
            )
            .unwrap();
        let placed = &rows(&rot_target).unwrap()[0];
        let f = |name| match placed.field(name).unwrap().value {
            FieldValue::Float(v) => v,
            ref other => panic!("expected float for {name}, got {other:?}"),
        };
        assert!((f("X") - 10.0).abs() < 1e-4, "X={}", f("X"));
        assert!((f("Y") - 22.0).abs() < 1e-4, "Y={}", f("Y"));
        assert!((f("Z") - 4.0).abs() < 1e-4, "Z={}", f("Z"));
        assert!(
            (f("Bearing") - (0.5 + std::f32::consts::FRAC_PI_2)).abs() < 1e-4,
            "Bearing={}",
            f("Bearing")
        );
    }
}
