//! Preservation of native Odyssey GIT door instances during scene placement.

use std::collections::BTreeSet;

use odyssey_formats::gff::{FieldValue, GffField, GffFile, GffStruct};

use crate::{EditError, Result};

const LIST: &str = "Door List";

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
        if !delta.iter().all(|value| value.is_finite()) {
            return Err(invalid("door offset must be finite"));
        }
        let existing = rows(target)?
            .iter()
            .filter_map(tag)
            .collect::<BTreeSet<_>>();
        let mut translated = self.0.clone();
        for row in &mut translated {
            if let Some(tag) = tag(row).filter(|tag| existing.contains(tag)) {
                return Err(invalid(&format!(
                    "door tag {tag:?} already exists in the target GIT"
                )));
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
}
