//! Typed editing of the entry point in an Odyssey module's IFO.

use odyssey_formats::gff::{FieldValue, GffField, GffFile};
use serde::Deserialize;

use crate::{EditError, Result};

/// Changes to the spawn area, position, or facing. Omitted fields are preserved.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntryPointEdit {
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
            "specify an entry area, position, or facing".into(),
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
