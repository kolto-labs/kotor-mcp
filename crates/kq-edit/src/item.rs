//! Native Odyssey item templates.

use crate::{EditError, Result};
use odyssey_formats::gff::{ExoLocString, FieldValue as F, GffField, GffFile, GffStruct};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture_variation: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charges: Option<u8>,
    #[serde(default)]
    pub additional_cost: u32,
    #[serde(default)]
    pub plot: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub properties: Vec<Property>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stolen: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identified: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette_id: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upgrade_level: Option<u8>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uses_per_day: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upgrade_type: Option<u8>,
    /// KotOR II property upgrade slot. Omit for KotOR I.
    #[serde(default, skip_serializing_if = "Option::is_none")]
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
        (
            "Identified",
            F::Byte(u8::from(spec.identified.unwrap_or(true))),
        ),
        ("Plot", F::Byte(u8::from(spec.plot))),
        ("PropertiesList", F::List(properties)),
    ] {
        file.root.add_field(GffField::new(key, value));
    }
    for (key, value) in [
        ("TextureVar", spec.texture_variation.map(F::Byte)),
        ("Charges", spec.charges.map(F::Byte)),
        ("Cost", spec.cost.map(F::Dword)),
        ("Stolen", spec.stolen.map(|v| F::Byte(u8::from(v)))),
        ("PaletteID", spec.palette_id.map(F::Byte)),
        ("UpgradeLevel", spec.upgrade_level.map(F::Byte)),
    ] {
        if let Some(value) = value {
            file.root.add_field(GffField::new(key, value));
        }
    }
    Ok(file)
}

/// Extract a [`Blueprint`] from an existing native `UTI ` GFF file for round-trip editing.
pub fn extract_blueprint(gff: &GffFile) -> Result<Blueprint> {
    if gff.type_name().trim() != "UTI" {
        return Err(EditError::TypeMismatch {
            path: "UTI".into(),
            message: format!("expected UTI GFF, found {:?}", gff.type_name().trim()),
        });
    }
    let root = &gff.root;
    let byte = |node: &GffStruct, k| match node.field(k).map(|f| &f.value) {
        Some(F::Byte(v)) => Some(*v),
        _ => None,
    };
    let word = |node: &GffStruct, k| match node.field(k).map(|f| &f.value) {
        Some(F::Word(v)) => Some(*v),
        _ => None,
    };
    let dword = |node: &GffStruct, k| match node.field(k).map(|f| &f.value) {
        Some(F::Dword(v)) => Some(*v),
        _ => None,
    };
    let loc_str = |k| match root.field(k).map(|f| &f.value) {
        Some(F::ExoLocString(loc)) => loc
            .substrings
            .iter()
            .find(|s| s.string_id == 0)
            .or_else(|| loc.substrings.first())
            .map(|s| s.text.clone())
            .unwrap_or_default(),
        _ => String::new(),
    };
    let properties = match root.field("PropertiesList").map(|f| &f.value) {
        Some(F::List(rows)) => rows
            .iter()
            .map(|row| Property {
                property_name: word(row, "PropertyName").unwrap_or_default(),
                subtype: word(row, "Subtype").unwrap_or_default(),
                cost_table: byte(row, "CostTable").unwrap_or_default(),
                cost_value: word(row, "CostValue").unwrap_or_default(),
                param1: byte(row, "Param1").unwrap_or_default(),
                param1_value: byte(row, "Param1Value").unwrap_or_default(),
                chance_appear: byte(row, "ChanceAppear").unwrap_or(100),
                usable: byte(row, "Useable").map(|v| v != 0),
                uses_per_day: byte(row, "UsesPerDay"),
                upgrade_type: byte(row, "UpgradeType"),
                prop_upgrade: word(row, "PropUpgrade"),
            })
            .collect(),
        _ => Vec::new(),
    };
    Ok(Blueprint {
        resref: match root.field("TemplateResRef").map(|f| &f.value) {
            Some(F::ResRef(s)) => s.clone(),
            _ => String::new(),
        },
        tag: match root.field("Tag").map(|f| &f.value) {
            Some(F::ExoString(s)) => s.clone(),
            _ => String::new(),
        },
        name: loc_str("LocalizedName"),
        base_item: match root.field("BaseItem").map(|f| &f.value) {
            Some(F::Int(v)) => *v,
            _ => 0,
        },
        description: loc_str("Description"),
        stack_size: word(root, "StackSize").unwrap_or(1),
        model_variation: byte(root, "ModelVariation").unwrap_or(1),
        texture_variation: byte(root, "TextureVar"),
        charges: byte(root, "Charges"),
        additional_cost: dword(root, "AddCost").unwrap_or_default(),
        plot: byte(root, "Plot").unwrap_or(0) != 0,
        properties,
        cost: dword(root, "Cost"),
        stolen: byte(root, "Stolen").map(|v| v != 0),
        identified: byte(root, "Identified").map(|v| v != 0),
        palette_id: byte(root, "PaletteID"),
        upgrade_level: byte(root, "UpgradeLevel"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rich_item_blueprint_round_trips() {
        let spec = Blueprint {
            resref: "relic_blade".into(),
            tag: "RELIC_BLADE".into(),
            name: "Relic Vibroblade".into(),
            base_item: 0,
            description: "Ancient blade.".into(),
            stack_size: 1,
            model_variation: 3,
            texture_variation: Some(2),
            charges: Some(5),
            additional_cost: 250,
            plot: true,
            properties: vec![Property {
                property_name: 1,
                subtype: 2,
                cost_table: 3,
                cost_value: 4,
                param1: 5,
                param1_value: 6,
                chance_appear: 100,
                usable: Some(true),
                uses_per_day: Some(2),
                upgrade_type: Some(1),
                prop_upgrade: Some(7),
            }],
            cost: Some(1000),
            stolen: Some(false),
            identified: Some(true),
            palette_id: Some(14),
            upgrade_level: Some(2),
        };
        let bytes = build_blueprint(&spec).unwrap().to_bytes().unwrap();
        let parsed = GffFile::parse(&bytes, "relic_blade.uti").unwrap();
        let extracted = extract_blueprint(&parsed).unwrap();
        assert_eq!(extracted, spec);
        assert_eq!(
            build_blueprint(&extracted).unwrap().to_bytes().unwrap(),
            bytes
        );
    }
}
