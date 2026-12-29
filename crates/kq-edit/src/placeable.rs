//! Native Odyssey GIT placeable placement.
use crate::{
    item::{inventory_entry, valid_resref},
    EditError, Result,
};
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

/// Optional event script hooks stored on a UTP root struct.
#[derive(Debug, Clone, Default, serde::Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PlaceableScripts {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_closed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_damaged: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_death: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_disarm: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_heartbeat: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_inv_disturbed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_lock: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_melee_attacked: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_open: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_spell_cast_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_trap_triggered: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_unlock: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_user_defined: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_end_dialogue: Option<String>,
}

const PLACEABLE_SCRIPT_HOOKS: [(&str, &str); 14] = [
    ("scripts.on_closed", "OnClosed"),
    ("scripts.on_damaged", "OnDamaged"),
    ("scripts.on_death", "OnDeath"),
    ("scripts.on_disarm", "OnDisarm"),
    ("scripts.on_heartbeat", "OnHeartbeat"),
    ("scripts.on_inv_disturbed", "OnInvDisturbed"),
    ("scripts.on_lock", "OnLock"),
    ("scripts.on_melee_attacked", "OnMeleeAttacked"),
    ("scripts.on_open", "OnOpen"),
    ("scripts.on_spell_cast_at", "OnSpellCastAt"),
    ("scripts.on_trap_triggered", "OnTrapTriggered"),
    ("scripts.on_unlock", "OnUnlock"),
    ("scripts.on_user_defined", "OnUserDefined"),
    ("scripts.on_end_dialogue", "OnEndDialogue"),
];

/// A reusable, common K1/K2 placeable blueprint.
#[derive(Debug, Clone, Default, Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Blueprint {
    pub resref: String,
    pub tag: String,
    pub name: String,
    pub appearance: u32,
    pub static_object: bool,
    pub usable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_used: Option<String>,
    /// Item template ResRefs in load order. Repeats create separate items.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inventory: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hp: Option<i16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hardness: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plot: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lockable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_lock_dc: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub close_lock_dc: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_required: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scripts: Option<PlaceableScripts>,
}

/// Build a native UTP blueprint for a decoration or scripted switch.
pub fn build_blueprint(spec: &Blueprint) -> Result<GffFile> {
    if !valid_resref(&spec.resref)
        || spec.on_used.as_deref().is_some_and(|s| !valid_resref(s))
        || spec
            .conversation
            .as_deref()
            .filter(|s| !s.is_empty())
            .is_some_and(|s| !valid_resref(s))
    {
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
        || [spec.tag.as_str(), spec.name.as_str()]
            .into_iter()
            .chain(spec.key_name.as_deref())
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
        .map(|(index, resref)| inventory_entry(index, resref))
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
    for (key, value) in [
        ("HP", spec.hp.map(F::Short)),
        ("CurrentHP", spec.hp.map(F::Short)),
        ("Hardness", spec.hardness.map(F::Byte)),
        ("Plot", spec.plot.map(|v| F::Byte(u8::from(v)))),
        ("Locked", spec.locked.map(|v| F::Byte(u8::from(v)))),
        ("Lockable", spec.lockable.map(|v| F::Byte(u8::from(v)))),
        ("OpenLockDC", spec.open_lock_dc.map(F::Byte)),
        ("CloseLockDC", spec.close_lock_dc.map(F::Byte)),
        (
            "KeyRequired",
            spec.key_required.map(|v| F::Byte(u8::from(v))),
        ),
        ("KeyName", spec.key_name.clone().map(F::ExoString)),
        (
            "Conversation",
            spec.conversation
                .as_deref()
                .map(|s| F::ResRef(s.to_ascii_lowercase())),
        ),
    ] {
        if let Some(value) = value {
            file.root.add_field(GffField::new(key, value));
        }
    }
    if let Some(scripts) = &spec.scripts {
        let vals = [
            scripts.on_closed.as_deref(),
            scripts.on_damaged.as_deref(),
            scripts.on_death.as_deref(),
            scripts.on_disarm.as_deref(),
            scripts.on_heartbeat.as_deref(),
            scripts.on_inv_disturbed.as_deref(),
            scripts.on_lock.as_deref(),
            scripts.on_melee_attacked.as_deref(),
            scripts.on_open.as_deref(),
            scripts.on_spell_cast_at.as_deref(),
            scripts.on_trap_triggered.as_deref(),
            scripts.on_unlock.as_deref(),
            scripts.on_user_defined.as_deref(),
            scripts.on_end_dialogue.as_deref(),
        ];
        for ((path, label), value) in PLACEABLE_SCRIPT_HOOKS.into_iter().zip(vals) {
            if let Some(raw) = value.filter(|s| !s.is_empty()) {
                if !valid_resref(raw) {
                    return Err(EditError::InvalidValue {
                        path: path.into(),
                        expected_type: "a valid script ResRef".into(),
                    });
                }
                file.root
                    .add_field(GffField::new(label, F::ResRef(raw.to_ascii_lowercase())));
            }
        }
    }
    Ok(file)
}

/// Extract a [`Blueprint`] from an existing native `UTP ` GFF file for round-trip editing.
pub fn extract_blueprint(gff: &GffFile) -> Result<Blueprint> {
    if gff.type_name().trim() != "UTP" {
        return Err(EditError::TypeMismatch {
            path: "UTP".into(),
            message: format!("expected UTP GFF, found {:?}", gff.type_name().trim()),
        });
    }
    let root = &gff.root;
    let byte = |k| match root.field(k).map(|f| &f.value) {
        Some(F::Byte(v)) => Some(*v),
        _ => None,
    };
    let short = |k| match root.field(k).map(|f| &f.value) {
        Some(F::Short(v)) => Some(*v),
        _ => None,
    };
    let dword = |k| match root.field(k).map(|f| &f.value) {
        Some(F::Dword(v)) => Some(*v),
        _ => None,
    };
    let resref_opt = |k| match root.field(k).map(|f| &f.value) {
        Some(F::ResRef(s)) if !s.is_empty() => Some(s.clone()),
        _ => None,
    };
    let inventory = match root.field("ItemList").map(|f| &f.value) {
        Some(F::List(rows)) => rows
            .iter()
            .filter_map(|row| match row.field("InventoryRes").map(|f| &f.value) {
                Some(F::ResRef(s)) if !s.is_empty() => Some(s.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    let scripts_raw = PlaceableScripts {
        on_closed: resref_opt("OnClosed"),
        on_damaged: resref_opt("OnDamaged"),
        on_death: resref_opt("OnDeath"),
        on_disarm: resref_opt("OnDisarm"),
        on_heartbeat: resref_opt("OnHeartbeat"),
        on_inv_disturbed: resref_opt("OnInvDisturbed"),
        on_lock: resref_opt("OnLock"),
        on_melee_attacked: resref_opt("OnMeleeAttacked"),
        on_open: resref_opt("OnOpen"),
        on_spell_cast_at: resref_opt("OnSpellCastAt"),
        on_trap_triggered: resref_opt("OnTrapTriggered"),
        on_unlock: resref_opt("OnUnlock"),
        on_user_defined: resref_opt("OnUserDefined"),
        on_end_dialogue: resref_opt("OnEndDialogue"),
    };
    let scripts = (scripts_raw != PlaceableScripts::default()).then_some(scripts_raw);
    Ok(Blueprint {
        resref: resref_opt("TemplateResRef").unwrap_or_default(),
        tag: match root.field("Tag").map(|f| &f.value) {
            Some(F::ExoString(s)) => s.clone(),
            _ => String::new(),
        },
        name: match root.field("LocName").map(|f| &f.value) {
            Some(F::ExoLocString(loc)) => loc
                .substrings
                .iter()
                .find(|s| s.string_id == 0)
                .or_else(|| loc.substrings.first())
                .map(|s| s.text.clone())
                .unwrap_or_default(),
            _ => String::new(),
        },
        appearance: dword("Appearance").unwrap_or_default(),
        static_object: byte("Static").unwrap_or(0) != 0,
        usable: byte("Useable").unwrap_or(0) != 0,
        on_used: resref_opt("OnUsed"),
        inventory,
        hp: short("HP"),
        hardness: byte("Hardness"),
        plot: byte("Plot").map(|v| v != 0),
        locked: byte("Locked").map(|v| v != 0),
        lockable: byte("Lockable").map(|v| v != 0),
        open_lock_dc: byte("OpenLockDC"),
        close_lock_dc: byte("CloseLockDC"),
        key_required: byte("KeyRequired").map(|v| v != 0),
        key_name: match root.field("KeyName").map(|f| &f.value) {
            Some(F::ExoString(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        },
        conversation: resref_opt("Conversation"),
        scripts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rich_placeable_blueprint_round_trips() {
        let spec = Blueprint {
            resref: "sec_chest".into(),
            tag: "SEC_CHEST".into(),
            name: "Locked Crate".into(),
            appearance: 35,
            static_object: false,
            usable: true,
            on_used: Some("p_used".into()),
            inventory: vec!["medpac_01".into()],
            hp: Some(45),
            hardness: Some(5),
            plot: Some(false),
            locked: Some(true),
            lockable: Some(true),
            open_lock_dc: Some(20),
            close_lock_dc: Some(10),
            key_required: Some(true),
            key_name: Some("CRATE_KEY".into()),
            conversation: Some("p_dlg".into()),
            scripts: Some(PlaceableScripts {
                on_open: Some("p_open".into()),
                on_inv_disturbed: Some("p_dist".into()),
                ..Default::default()
            }),
        };
        let bytes = build_blueprint(&spec).unwrap().to_bytes().unwrap();
        let parsed = GffFile::parse(&bytes, "sec_chest.utp").unwrap();
        let extracted = extract_blueprint(&parsed).unwrap();
        assert_eq!(extracted, spec);
        assert_eq!(
            build_blueprint(&extracted).unwrap().to_bytes().unwrap(),
            bytes
        );
    }
}
