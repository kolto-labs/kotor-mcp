//! Native Odyssey item templates.

use crate::{EditError, Result};
use odyssey_formats::gff::{ExoLocString, FieldValue as F, GffField, GffFile, GffStruct};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blueprint {
    pub resref: String,
    pub tag: String,
    pub name: String,
    pub base_item: i32,
    #[serde(default)]
    pub description: String,
    #[serde(default = "one_word")]
    pub stack_size: u16,
    #[serde(default = "one_byte")]
    pub model_variation: u8,
    #[serde(default)]
    pub texture_variation: Option<u8>,
    #[serde(default)]
    pub charges: Option<u8>,
    #[serde(default)]
    pub additional_cost: u32,
    #[serde(default)]
    pub plot: bool,
    #[serde(default)]
    pub properties: Vec<Property>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Property {
    pub property_name: u16,
    pub subtype: u16,
    pub cost_table: u8,
    pub cost_value: u16,
    pub param1: u8,
    pub param1_value: u8,
    #[serde(default = "full_chance")]
    pub chance_appear: u8,
    #[serde(default)]
    pub usable: Option<bool>,
    #[serde(default)]
    pub uses_per_day: Option<u8>,
    #[serde(default)]
    pub upgrade_type: Option<u8>,
    /// KotOR II property upgrade slot. Omit for KotOR I.
    #[serde(default)]
    pub prop_upgrade: Option<u16>,
}

const fn one_word() -> u16 {
    1
}
const fn one_byte() -> u8 {
    1
}
const fn full_chance() -> u8 {
    100
}

pub(crate) fn valid_resref(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 16
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

pub(crate) fn inventory_entry(index: usize, resref: &str) -> Result<GffStruct> {
    let slot = u16::try_from(index)
        .ok()
        .filter(|_| valid_resref(resref))
        .ok_or_else(|| EditError::InvalidValue {
            path: format!("inventory[{index}]"),
            expected_type: "a valid UTI ResRef and an inventory index in the WORD range".into(),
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
}

fn invalid(path: &str, expected: &str) -> EditError {
    EditError::InvalidValue {
        path: path.into(),
        expected_type: expected.into(),
    }
}

fn english(text: &str) -> Result<ExoLocString> {
    let mut value = ExoLocString::new(u32::MAX);
    if !text.is_empty() {
        value.add_string(0, text)?;
    }
    Ok(value)
}

fn property_fields(index: usize, property: &Property) -> Result<GffStruct> {
    if property.chance_appear > 100 {
        return Err(invalid(
            &format!("properties[{index}].chance_appear"),
            "an integer from 0 to 100",
        ));
    }

    let mut fields = GffStruct::new();
    fields.type_id = index as u32;
    for (key, value) in [
        ("PropertyName", F::Word(property.property_name)),
        ("Subtype", F::Word(property.subtype)),
        ("CostTable", F::Byte(property.cost_table)),
        ("CostValue", F::Word(property.cost_value)),
        ("Param1", F::Byte(property.param1)),
        ("Param1Value", F::Byte(property.param1_value)),
        ("ChanceAppear", F::Byte(property.chance_appear)),
    ] {
        fields.add_field(GffField::new(key, value));
    }
    for (key, value) in [
        (
            "Useable",
            property.usable.map(|value| F::Byte(u8::from(value))),
        ),
        ("UsesPerDay", property.uses_per_day.map(F::Byte)),
        ("UpgradeType", property.upgrade_type.map(F::Byte)),
        ("PropUpgrade", property.prop_upgrade.map(F::Word)),
    ] {
        if let Some(value) = value {
            fields.add_field(GffField::new(key, value));
        }
    }
    Ok(fields)
}

/// Build a native UTI using base-item and property indices from the target game.
pub fn build_blueprint(spec: &Blueprint) -> Result<GffFile> {
    if !valid_resref(&spec.resref) {
        return Err(invalid(
            "resref",
            "nonempty UTI ResRef of up to 16 ASCII letters, digits, or underscores",
        ));
    }
    if spec.base_item < 0 {
        return Err(invalid(
            "base_item",
            "a nonnegative baseitems.2da row index",
        ));
    }
    if spec.stack_size == 0 {
        return Err(invalid("stack_size", "a positive stack size"));
    }
    if spec.tag.is_empty()
        || spec.name.is_empty()
        || [&spec.tag, &spec.name, &spec.description]
            .iter()
            .any(|s| s.chars().any(|c| c == '\0' || u32::from(c) > 255))
    {
        return Err(invalid(
            "name/tag/description",
            "Latin-1 text without NUL and nonempty name and tag",
        ));
    }

    let properties = spec
        .properties
        .iter()
        .enumerate()
        .map(|(index, property)| property_fields(index, property))
        .collect::<Result<Vec<_>>>()?;
    let mut file = GffFile::new_file("UTI ", "item.uti");
    for (key, value) in [
        (
            "TemplateResRef",
            F::ResRef(spec.resref.to_ascii_lowercase()),
        ),
        ("Tag", F::ExoString(spec.tag.clone())),
        ("LocalizedName", F::ExoLocString(english(&spec.name)?)),
        ("Description", F::ExoLocString(english(&spec.description)?)),
        (
            "DescIdentified",
            F::ExoLocString(english(&spec.description)?),
        ),
        ("BaseItem", F::Int(spec.base_item)),
        ("StackSize", F::Word(spec.stack_size)),
        ("ModelVariation", F::Byte(spec.model_variation)),
        ("AddCost", F::Dword(spec.additional_cost)),
        ("Identified", F::Byte(1)),
        ("Plot", F::Byte(u8::from(spec.plot))),
        ("PropertiesList", F::List(properties)),
    ] {
        file.root.add_field(GffField::new(key, value));
    }
    for (key, value) in [
        ("TextureVar", spec.texture_variation),
        ("Charges", spec.charges),
    ] {
        if let Some(value) = value {
            file.root.add_field(GffField::new(key, F::Byte(value)));
        }
    }
    Ok(file)
}
