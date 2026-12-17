//! Odyssey merchant templates and native area placement.

use crate::{
    item::{inventory_entry, valid_resref},
    EditError, Result,
};
use odyssey_formats::gff::{ExoLocString, FieldValue as F, GffField, GffFile, GffStruct};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blueprint {
    pub resref: String,
    pub tag: String,
    pub name: String,
    pub mark_up: i32,
    pub mark_down: i32,
    pub can_buy: bool,
    pub can_sell: bool,
    #[serde(default)]
    pub on_open: Option<String>,
    #[serde(default)]
    pub inventory: Vec<InventoryItem>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InventoryItem {
    pub item: String,
    #[serde(default)]
    pub infinite: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    pub template: String,
    pub position: [f32; 3],
    pub bearing: f32,
}

fn invalid(path: &str, expected: &str) -> EditError {
    EditError::InvalidValue {
        path: path.into(),
        expected_type: expected.into(),
    }
}

/// Author a native UTM with the store's own pricing and inventory.
pub fn build_blueprint(spec: &Blueprint) -> Result<GffFile> {
    if !valid_resref(&spec.resref) {
        return Err(invalid(
            "resref",
            "a nonempty UTM ResRef of at most 16 ASCII letters, digits, or underscores",
        ));
    }
    if spec
        .on_open
        .as_deref()
        .is_some_and(|script| !valid_resref(script))
    {
        return Err(invalid("on_open", "a valid compiled NWScript ResRef"));
    }
    if [&spec.tag, &spec.name]
        .iter()
        .any(|value| value.is_empty() || value.chars().any(|c| c == '\0' || u32::from(c) > 255))
    {
        return Err(invalid("tag/name", "nonempty Latin-1 text without NUL"));
    }

    let inventory = spec
        .inventory
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let mut entry = inventory_entry(index, &item.item)?;
            if item.infinite {
                entry.add_field(GffField::new("Infinite", F::Byte(1)));
            }
            Ok(entry)
        })
        .collect::<Result<Vec<_>>>()?;
    let mut name = ExoLocString::new(u32::MAX);
    name.add_string(0, &spec.name)?;
    let mut file = GffFile::new_file("UTM ", "store.utm");
    for (key, value) in [
        ("ResRef", F::ResRef(spec.resref.to_ascii_lowercase())),
        ("Tag", F::ExoString(spec.tag.clone())),
        ("LocName", F::ExoLocString(name)),
        ("MarkUp", F::Int(spec.mark_up)),
        ("MarkDown", F::Int(spec.mark_down)),
        (
            "BuySellFlag",
            F::Byte(u8::from(spec.can_buy) | (u8::from(spec.can_sell) << 1)),
        ),
        (
            "OnOpenStore",
            F::ResRef(spec.on_open.clone().unwrap_or_default()),
        ),
        ("ItemList", F::List(inventory)),
    ] {
        file.root.add_field(GffField::new(key, value));
    }
    Ok(file)
}

/// Append a store template instance without modifying the other area lists.
pub fn add_store(area: &mut GffFile, placement: &Placement) -> Result<usize> {
    const LIST: &str = "StoreList";
    if area.type_name().trim() != "GIT" {
        return Err(EditError::TypeMismatch {
            path: LIST.into(),
            message: "store placement requires an area GIT".into(),
        });
    }
    if !valid_resref(&placement.template) {
        return Err(invalid(
            "ResRef",
            "a nonempty UTM ResRef of at most 16 ASCII letters, digits, or underscores",
        ));
    }
    if !placement.bearing.is_finite() || !placement.position.iter().all(|value| value.is_finite()) {
        return Err(invalid(LIST, "finite position and bearing"));
    }
    let [x, y, z] = placement.position;
    // A zero bearing faces +Y in a GIT store's orientation vector.
    let (sine, cosine) = placement.bearing.sin_cos();
    let mut entry = GffStruct::new();
    entry.type_id = 11;
    for (name, value) in [
        ("ResRef", F::ResRef(placement.template.to_ascii_lowercase())),
        ("XPosition", F::Float(x)),
        ("YPosition", F::Float(y)),
        ("ZPosition", F::Float(z)),
        ("XOrientation", F::Float(-sine)),
        ("YOrientation", F::Float(cosine)),
        ("ZOrientation", F::Float(0.0)),
    ] {
        entry.add_field(GffField::new(name, value));
    }
    let Some(field) = area.root.field_mut(LIST) else {
        area.root
            .add_field(GffField::new(LIST, F::List(vec![entry])));
        return Ok(0);
    };
    let F::List(entries) = &mut field.value else {
        return Err(EditError::TypeMismatch {
            path: LIST.into(),
            message: "expected a store list".into(),
        });
    };
    let index = entries.len();
    entries.push(entry);
    Ok(index)
}
