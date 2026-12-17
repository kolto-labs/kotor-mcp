//! Module area relationships in an Odyssey IFO.

use std::collections::BTreeSet;

use odyssey_formats::gff::{FieldValue, GffFile};

/// ResRef used to load the module's initial ARE and GIT resources.
pub fn entry_area(ifo: &GffFile) -> Option<&str> {
    match &ifo.root.field("Mod_Entry_Area")?.value {
        FieldValue::ResRef(area) if !area.is_empty() => Some(area),
        _ => None,
    }
}

/// Read each declared area in IFO list order and reject ambiguous names.
pub fn declared_areas(ifo: &GffFile) -> Result<Vec<&str>, String> {
    let Some(FieldValue::List(rows)) = ifo.root.field("Mod_Area_list").map(|field| &field.value)
    else {
        return Err("Mod_Area_list must be a list".into());
    };
    let mut seen = BTreeSet::new();
    let mut areas = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let Some(FieldValue::ResRef(name)) = row.field("Area_Name").map(|field| &field.value)
        else {
            return Err(format!("Mod_Area_list[{index}].Area_Name must be a ResRef"));
        };
        if name.is_empty() {
            return Err(format!("Mod_Area_list[{index}].Area_Name must be nonempty"));
        }
        if !seen.insert(name.to_ascii_lowercase()) {
            return Err(format!(
                "Mod_Area_list declares area `{name}` more than once"
            ));
        }
        areas.push(name.as_str());
    }
    Ok(areas)
}
