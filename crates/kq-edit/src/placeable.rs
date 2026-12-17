//! Native Odyssey GIT placeable placement.
use crate::{item::valid_resref, EditError, Result};
use odyssey_formats::gff::{FieldValue as F, GffField, GffFile, GffStruct};
use serde::Deserialize;
/// Common K1/K2 instance fields; per-instance K2 tweak colors are not authored.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placeable {
    pub template: String,
    pub position: [f32; 3],
    pub bearing: f32,
}
/// Append a placeable to an area GIT and return its zero-based index.
pub fn add_placeable(area: &mut GffFile, placement: &Placeable) -> Result<usize> {
    const LIST: &str = "Placeable List";
    if area.type_name().trim() != "GIT" {
        return Err(EditError::TypeMismatch {
            path: LIST.into(),
            message: "placeable placement requires an area GIT".into(),
        });
    }
    if placement.template.is_empty()
        || placement.template.len() > 16
        || !placement
            .template
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(EditError::InvalidValue {
            path: "TemplateResRef".into(),
            expected_type: "nonempty UTP resref of up to 16 ASCII letters, digits, or underscores"
                .into(),
        });
    }
    if !placement.bearing.is_finite() || !placement.position.iter().all(|v| v.is_finite()) {
        return Err(EditError::InvalidValue {
            path: LIST.into(),
            expected_type: "finite position and bearing".into(),
        });
    }
    let [x, y, z] = placement.position;
    let mut item = GffStruct::new();
    item.type_id = 9;
    for (name, value) in [
        ("TemplateResRef", F::ResRef(placement.template.clone())),
        ("X", F::Float(x)),
        ("Y", F::Float(y)),
        ("Z", F::Float(z)),
        ("Bearing", F::Float(placement.bearing)),
    ] {
        item.add_field(GffField::new(name, value));
    }
    let Some(field) = area.root.field_mut(LIST) else {
        area.root
            .add_field(GffField::new(LIST, F::List(vec![item])));
        return Ok(0);
    };
    let F::List(entries) = &mut field.value else {
        return Err(EditError::TypeMismatch {
            path: LIST.into(),
            message: "expected a placeable list".into(),
        });
    };
    let index = entries.len();
    entries.push(item);
    Ok(index)
}

/// A reusable, common K1/K2 placeable blueprint.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blueprint {
    pub resref: String,
    pub tag: String,
    pub name: String,
    pub appearance: u32,
    pub static_object: bool,
    pub usable: bool,
    #[serde(default)]
    pub on_used: Option<String>,
    /// Item template ResRefs in load order. Repeats create separate items.
    #[serde(default)]
    pub inventory: Vec<String>,
}

/// Build a native UTP blueprint for a decoration or scripted switch.
pub fn build_blueprint(spec: &Blueprint) -> Result<GffFile> {
    if !valid_resref(&spec.resref) || spec.on_used.as_deref().is_some_and(|s| !valid_resref(s)) {
        return Err(EditError::InvalidValue {
            path: "resref".into(),
            expected_type: "nonempty ResRef of up to 16 ASCII letters, digits, or underscores"
                .into(),
        });
    }
    if (spec.static_object && spec.usable) || (spec.on_used.is_some() && !spec.usable) {
        return Err(EditError::InvalidValue {
            path: "usable".into(),
            expected_type: "usable non-static object when OnUsed is supplied".into(),
        });
    }
    if spec.tag.is_empty()
        || [&spec.tag, &spec.name]
            .iter()
            .any(|s| s.chars().any(|c| c == '\0' || u32::from(c) > 255))
    {
        return Err(EditError::InvalidValue {
            path: "name/tag".into(),
            expected_type: "Latin-1 text without NUL and nonempty tag".into(),
        });
    }
    if !spec.inventory.is_empty() && (spec.static_object || !spec.usable) {
        return Err(EditError::InvalidValue {
            path: "inventory".into(),
            expected_type: "a usable non-static placeable to hold items".into(),
        });
    }
    let inventory = spec
        .inventory
        .iter()
        .enumerate()
        .map(|(index, resref)| {
            let slot = u16::try_from(index)
                .ok()
                .filter(|_| valid_resref(resref))
                .ok_or_else(|| EditError::InvalidValue {
                    path: format!("inventory[{index}]"),
                    expected_type: "a valid UTI ResRef and an inventory index in the WORD range"
                        .into(),
                })?;
            let mut entry = GffStruct::new();
            entry.type_id = u32::from(slot);
            entry.add_field(GffField::new(
                "InventoryRes",
                F::ResRef(resref.to_ascii_lowercase()),
            ));
            entry.add_field(GffField::new("Repos_PosX", F::Word(slot)));
            entry.add_field(GffField::new("Repos_PosY", F::Word(0)));
            Ok(entry)
        })
        .collect::<Result<Vec<_>>>()?;
    let mut file = GffFile::new_file("UTP ", "placeable.utp");
    let mut name = odyssey_formats::gff::ExoLocString::new(u32::MAX);
    name.add_string(0, &spec.name)?;
    if !inventory.is_empty() {
        file.root
            .add_field(GffField::new("HasInventory", F::Byte(1)));
    }
    for (key, value) in [
        ("Tag", F::ExoString(spec.tag.clone())),
        ("LocName", F::ExoLocString(name)),
        (
            "TemplateResRef",
            F::ResRef(spec.resref.to_ascii_lowercase()),
        ),
        ("Appearance", F::Dword(spec.appearance)),
        ("Static", F::Byte(u8::from(spec.static_object))),
        ("Useable", F::Byte(u8::from(spec.usable))),
        (
            "OnUsed",
            F::ResRef(spec.on_used.clone().unwrap_or_default()),
        ),
        ("ItemList", F::List(inventory)),
    ] {
        file.root.add_field(GffField::new(key, value));
    }
    Ok(file)
}
