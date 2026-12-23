//! Typed editing of the entry point in an Odyssey module's IFO.

use odyssey_formats::gff::{ExoLocString, FieldValue, GffField, GffFile};
use serde::Deserialize;

use crate::{EditError, Result};

/// Changes to module metadata, spawn area, position, or facing. Omitted fields are preserved.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntryPointEdit {
    pub name: Option<String>,
    pub tag: Option<String>,
    pub voiceover_id: Option<String>,
    pub area: Option<String>,
    pub position: Option<[f32; 3]>,
    pub facing_degrees: Option<f32>,
}

/// Validate the requested changes before updating the IFO in place.
pub fn set_entry_point(ifo: &mut GffFile, edit: &EntryPointEdit) -> Result<()> {
    if ifo.type_name().trim() != "IFO" {
        return Err(EditError::Format(
            "module entry editing requires an IFO".into(),
        ));
    }
    let mut updates = Vec::new();
    if let Some(name) = &edit.name {
        if name.trim().is_empty() {
            return Err(EditError::Format(
                "module name must contain non-whitespace text".into(),
            ));
        }
        let mut localized = match ifo.root.field("Mod_Name").map(|field| &field.value) {
            Some(FieldValue::ExoLocString(value)) => value.clone(),
            Some(_) => {
                return Err(EditError::TypeMismatch {
                    path: "Mod_Name".into(),
                    message: "existing IFO field has the wrong wire type".into(),
                })
            }
            None => ExoLocString::new(u32::MAX),
        };
        localized.set_string_by_id(0, name, true)?;
        updates.push(("Mod_Name", FieldValue::ExoLocString(localized)));
    }
    if let Some(tag) = &edit.tag {
        if let Some(field) = ifo.root.field("Mod_Tag") {
            if !matches!(field.value, FieldValue::ExoString(_)) {
                return Err(EditError::TypeMismatch {
                    path: "Mod_Tag".into(),
                    message: "existing IFO field has the wrong wire type".into(),
                });
            }
        }
        updates.push(("Mod_Tag", FieldValue::ExoString(tag.trim().to_owned())));
    }
    if let Some(voiceover_id) = &edit.voiceover_id {
        if let Some(field) = ifo.root.field("Mod_VO_ID") {
            if !matches!(field.value, FieldValue::ExoString(_)) {
                return Err(EditError::TypeMismatch {
                    path: "Mod_VO_ID".into(),
                    message: "existing IFO field has the wrong wire type".into(),
                });
            }
        }
        updates.push((
            "Mod_VO_ID",
            FieldValue::ExoString(voiceover_id.trim().to_owned()),
        ));
    }
    if let Some(area) = &edit.area {
        let Some(FieldValue::List(areas)) =
            ifo.root.field("Mod_Area_list").map(|field| &field.value)
        else {
            return Err(EditError::Format("IFO has no valid Mod_Area_list".into()));
        };
        let declared = areas.iter().find_map(|row| {
            let FieldValue::ResRef(name) = &row.field("Area_Name")?.value else {
                return None;
            };
            (!name.is_empty() && name.eq_ignore_ascii_case(area)).then_some(name)
        });
        let declared = declared.ok_or_else(|| {
            EditError::Format(format!("entry area `{area}` is absent from Mod_Area_list"))
        })?;
        updates.push(("Mod_Entry_Area", FieldValue::ResRef(declared.clone())));
    }
    if let Some([x, y, z]) = edit.position {
        if ![x, y, z].iter().all(|value| value.is_finite()) {
            return Err(EditError::Format(
                "entry position must contain finite coordinates".into(),
            ));
        }
        updates.extend([
            ("Mod_Entry_X", FieldValue::Float(x)),
            ("Mod_Entry_Y", FieldValue::Float(y)),
            ("Mod_Entry_Z", FieldValue::Float(z)),
        ]);
    }
    if let Some(facing) = edit.facing_degrees {
        if !facing.is_finite() {
            return Err(EditError::Format("entry facing must be finite".into()));
        }
        let (y, x) = facing.rem_euclid(360.0).to_radians().sin_cos();
        updates.extend([
            ("Mod_Entry_Dir_X", FieldValue::Float(x)),
            ("Mod_Entry_Dir_Y", FieldValue::Float(y)),
        ]);
    }
    if updates.is_empty() {
        return Err(EditError::Format(
            "specify module metadata, entry area, position, or facing".into(),
        ));
    }
    for (label, value) in &updates {
        if ifo.root.field(label).is_some_and(|field| {
            std::mem::discriminant(&field.value) != std::mem::discriminant(value)
        }) {
            return Err(EditError::TypeMismatch {
                path: (*label).into(),
                message: "existing IFO field has the wrong wire type".into(),
            });
        }
    }
    for (label, value) in updates {
        if let Some(field) = ifo.root.field_mut(label) {
            field.value = value;
        } else {
            ifo.root.add_field(GffField::new(label, value));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_name_edit_preserves_other_localized_strings() {
        let mut ifo = GffFile::new_file("IFO ", "module.ifo");
        let mut name = ExoLocString::new(u32::MAX);
        name.add_string(0, "Original").unwrap();
        name.add_string(1, "Original translated").unwrap();
        ifo.root
            .add_field(GffField::new("Mod_Name", FieldValue::ExoLocString(name)));

        set_entry_point(
            &mut ifo,
            &EntryPointEdit {
                name: Some("Edited module".into()),
                tag: None,
                voiceover_id: None,
                area: None,
                position: None,
                facing_degrees: None,
            },
        )
        .unwrap();

        let FieldValue::ExoLocString(name) = &ifo.root.field("Mod_Name").unwrap().value else {
            panic!("module name is not localized text");
        };
        assert_eq!(name.string_by_id(0), "Edited module");
        assert_eq!(name.string_by_id(1), "Original translated");
    }

    #[test]
    fn module_name_edit_rejects_blank_text() {
        let mut ifo = GffFile::new_file("IFO ", "module.ifo");
        let result = set_entry_point(
            &mut ifo,
            &EntryPointEdit {
                name: Some("  ".into()),
                tag: None,
                voiceover_id: None,
                area: None,
                position: None,
                facing_degrees: None,
            },
        );
        assert!(result.is_err());
    }

    #[test]
    fn module_tag_edit_preserves_other_entry_fields() {
        let mut ifo = GffFile::new_file("IFO ", "module.ifo");
        ifo.root.add_field(GffField::new(
            "Mod_Tag",
            FieldValue::ExoString("original_tag".into()),
        ));
        ifo.root.add_field(GffField::new(
            "Mod_VO_ID",
            FieldValue::ExoString("voiceover".into()),
        ));

        set_entry_point(
            &mut ifo,
            &EntryPointEdit {
                name: None,
                tag: Some("edited_tag".into()),
                voiceover_id: None,
                area: None,
                position: None,
                facing_degrees: None,
            },
        )
        .unwrap();

        assert_eq!(
            ifo.root.field("Mod_Tag").unwrap().value,
            FieldValue::ExoString("edited_tag".into())
        );
        assert_eq!(
            ifo.root.field("Mod_VO_ID").unwrap().value,
            FieldValue::ExoString("voiceover".into())
        );
    }

    #[test]
    fn module_tag_edit_normalizes_whitespace_to_empty() {
        let mut ifo = GffFile::new_file("IFO ", "module.ifo");
        let result = set_entry_point(
            &mut ifo,
            &EntryPointEdit {
                name: None,
                tag: Some("  ".into()),
                voiceover_id: None,
                area: None,
                position: None,
                facing_degrees: None,
            },
        );
        assert!(result.is_ok());
        assert_eq!(
            ifo.root.field("Mod_Tag").unwrap().value,
            FieldValue::ExoString(String::new())
        );
    }

    #[test]
    fn module_voiceover_id_edit_preserves_other_metadata() {
        let mut ifo = GffFile::new_file("IFO ", "module.ifo");
        ifo.root.add_field(GffField::new(
            "Mod_VO_ID",
            FieldValue::ExoString("original_voice".into()),
        ));
        ifo.root.add_field(GffField::new(
            "Mod_Hak",
            FieldValue::ExoString("original_hak".into()),
        ));

        set_entry_point(
            &mut ifo,
            &EntryPointEdit {
                name: None,
                tag: None,
                voiceover_id: Some("edited_voice".into()),
                area: None,
                position: None,
                facing_degrees: None,
            },
        )
        .unwrap();

        assert_eq!(
            ifo.root.field("Mod_VO_ID").unwrap().value,
            FieldValue::ExoString("edited_voice".into())
        );
        assert_eq!(
            ifo.root.field("Mod_Hak").unwrap().value,
            FieldValue::ExoString("original_hak".into())
        );
    }

    #[test]
    fn module_voiceover_id_edit_normalizes_whitespace_to_empty() {
        let mut ifo = GffFile::new_file("IFO ", "module.ifo");
        let result = set_entry_point(
            &mut ifo,
            &EntryPointEdit {
                name: None,
                tag: None,
                voiceover_id: Some("  ".into()),
                area: None,
                position: None,
                facing_degrees: None,
            },
        );
        assert!(result.is_ok());
        assert_eq!(
            ifo.root.field("Mod_VO_ID").unwrap().value,
            FieldValue::ExoString(String::new())
        );
    }
}
