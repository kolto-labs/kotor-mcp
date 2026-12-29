//! Odyssey creature templates and their area instances.

use std::collections::BTreeMap;

use crate::{
    item::{inventory_entry, valid_resref},
    EditError, Result,
};
use odyssey_formats::gff::{ExoLocString, FieldValue as F, GffField, GffFile, GffStruct};
use serde::{Deserialize, Serialize};

/// Six base ability scores stored on a UTC root struct.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Attributes {
    #[serde(default = "default_ability")]
    pub str: u8,
    #[serde(default = "default_ability")]
    pub dex: u8,
    #[serde(default = "default_ability")]
    pub con: u8,
    #[serde(default = "default_ability")]
    pub int: u8,
    #[serde(default = "default_ability")]
    pub wis: u8,
    #[serde(default = "default_ability")]
    pub cha: u8,
}

const fn default_ability() -> u8 {
    10
}

impl Default for Attributes {
    fn default() -> Self {
        Self {
            str: 10,
            dex: 10,
            con: 10,
            int: 10,
            wis: 10,
            cha: 10,
        }
    }
}

/// Standard creature event script hooks stored on a UTC root struct.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CreatureScripts {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_heartbeat: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_notice: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_spell_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_attacked: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_damaged: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_disturbed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_end_round: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_dialogue: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_spawn: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_rested: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_death: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_user_defined: Option<String>,
}

const SCRIPT_HOOKS: [(&str, &str); 12] = [
    ("scripts.on_heartbeat", "ScriptHeartbeat"),
    ("scripts.on_notice", "ScriptOnNotice"),
    ("scripts.on_spell_at", "ScriptSpellAt"),
    ("scripts.on_attacked", "ScriptAttacked"),
    ("scripts.on_damaged", "ScriptDamaged"),
    ("scripts.on_disturbed", "ScriptDisturbed"),
    ("scripts.on_end_round", "ScriptEndRound"),
    ("scripts.on_dialogue", "ScriptDialogue"),
    ("scripts.on_spawn", "ScriptSpawn"),
    ("scripts.on_rested", "ScriptRested"),
    ("scripts.on_death", "ScriptDeath"),
    ("scripts.on_user_defined", "ScriptUserDefine"),
];

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Blueprint {
    pub resref: String,
    pub tag: String,
    pub name: String,
    pub appearance: u16,
    pub faction: u16,
    pub race: u8,
    pub gender: u8,
    pub class: u8,
    pub level: i16,
    pub hit_points: i16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subrace: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub soundset: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alignment_good_evil: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alignment_law_chaos: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attributes: Option<Attributes>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub natural_ac: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub walk_rate: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perception_range: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plot: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_1_hp: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disarmable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_perm_death: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scripts: Option<CreatureScripts>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub feats: Vec<u16>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inventory: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub equipment: BTreeMap<u32, String>,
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

fn set_fields(node: &mut GffStruct, fields: impl IntoIterator<Item = (&'static str, F)>) {
    for (label, value) in fields {
        node.add_field(GffField::new(label, value));
    }
}

/// Build a single-class NPC with explicit game table rows and an optional DLG.
pub fn build_blueprint(spec: &Blueprint) -> Result<GffFile> {
    if !valid_resref(&spec.resref) {
        return Err(invalid("resref", "a valid UTC ResRef"));
    }
    if spec
        .conversation
        .as_deref()
        .is_some_and(|value| !valid_resref(value))
    {
        return Err(invalid("conversation", "a valid DLG ResRef"));
    }
    for (field, value) in [("tag", &spec.tag), ("name", &spec.name)] {
        if value.trim().is_empty() || value.chars().any(|c| c == '\0' || u32::from(c) > 255) {
            return Err(invalid(field, "nonblank Latin-1 text without NUL"));
        }
    }
    if spec.level < 1 {
        return Err(invalid("level", "a positive class level"));
    }
    if spec.hit_points < 1 {
        return Err(invalid("hit_points", "positive hit points"));
    }
    let mut name = ExoLocString::new(u32::MAX);
    name.add_string(0, &spec.name)?;

    let mut class = GffStruct::new();
    class.type_id = 2;
    set_fields(
        &mut class,
        [
            ("Class", F::Int(i32::from(spec.class))),
            ("ClassLevel", F::Short(spec.level)),
            ("KnownList0", F::List(Vec::new())),
        ],
    );
    let mut skill = GffStruct::new();
    skill.add_field(GffField::new("Rank", F::Byte(0)));
    let mut file = GffFile::new_file("UTC ", "creature.utc");
    set_fields(
        &mut file.root,
        [
            (
                "TemplateResRef",
                F::ResRef(spec.resref.to_ascii_lowercase()),
            ),
            ("Tag", F::ExoString(spec.tag.clone())),
            ("FirstName", F::ExoLocString(name)),
            ("LastName", F::ExoLocString(ExoLocString::new(u32::MAX))),
            ("Appearance_Type", F::Word(spec.appearance)),
            ("FactionID", F::Word(spec.faction)),
            ("Race", F::Byte(spec.race)),
            ("Gender", F::Byte(spec.gender)),
            ("ClassList", F::List(vec![class])),
            ("SkillList", F::List(vec![skill; 8])),
            ("HitPoints", F::Short(spec.hit_points)),
            ("CurrentHitPoints", F::Short(spec.hit_points)),
            ("MaxHitPoints", F::Short(spec.hit_points)),
            ("IsPC", F::Byte(0)),
            (
                "Conversation",
                F::ResRef(
                    spec.conversation
                        .as_deref()
                        .unwrap_or_default()
                        .to_ascii_lowercase(),
                ),
            ),
        ],
    );
    let attrs = spec.attributes.unwrap_or_default();
    for (ability, score) in [
        ("Str", attrs.str),
        ("Dex", attrs.dex),
        ("Con", attrs.con),
        ("Int", attrs.int),
        ("Wis", attrs.wis),
        ("Cha", attrs.cha),
    ] {
        file.root.add_field(GffField::new(ability, F::Byte(score)));
    }
    for (label, value) in [
        ("SubraceIndex", spec.subrace.map(F::Byte)),
        ("SoundSetFile", spec.soundset.map(F::Word)),
        ("GoodEvil", spec.alignment_good_evil.map(F::Byte)),
        ("LawfulChaotic", spec.alignment_law_chaos.map(F::Byte)),
        ("NaturalAC", spec.natural_ac.map(F::Byte)),
        ("WalkRate", spec.walk_rate.map(F::Int)),
        ("PerceptionRange", spec.perception_range.map(F::Byte)),
        ("Plot", spec.plot.map(|v| F::Byte(u8::from(v)))),
        ("Min1HP", spec.min_1_hp.map(|v| F::Byte(u8::from(v)))),
        ("Disarmable", spec.disarmable.map(|v| F::Byte(u8::from(v)))),
        (
            "NoPermDeath",
            spec.no_perm_death.map(|v| F::Byte(u8::from(v))),
        ),
    ] {
        if let Some(value) = value {
            file.root.add_field(GffField::new(label, value));
        }
    }
    if let Some(scripts) = &spec.scripts {
        let vals = [
            scripts.on_heartbeat.as_deref(),
            scripts.on_notice.as_deref(),
            scripts.on_spell_at.as_deref(),
            scripts.on_attacked.as_deref(),
            scripts.on_damaged.as_deref(),
            scripts.on_disturbed.as_deref(),
            scripts.on_end_round.as_deref(),
            scripts.on_dialogue.as_deref(),
            scripts.on_spawn.as_deref(),
            scripts.on_rested.as_deref(),
            scripts.on_death.as_deref(),
            scripts.on_user_defined.as_deref(),
        ];
        for ((path, label), value) in SCRIPT_HOOKS.into_iter().zip(vals) {
            if let Some(raw) = value.filter(|s| !s.is_empty()) {
                if !valid_resref(raw) {
                    return Err(invalid(path, "a valid script ResRef"));
                }
                file.root
                    .add_field(GffField::new(label, F::ResRef(raw.to_ascii_lowercase())));
            }
        }
    }
    if !spec.feats.is_empty() {
        let list = spec
            .feats
            .iter()
            .map(|&feat| {
                let mut entry = GffStruct::new();
                entry.type_id = 1;
                entry.add_field(GffField::new("Feat", F::Word(feat)));
                entry
            })
            .collect();
        file.root
            .add_field(GffField::new("FeatList", F::List(list)));
    }
    if !spec.inventory.is_empty() {
        let list = spec
            .inventory
            .iter()
            .enumerate()
            .map(|(idx, resref)| inventory_entry(idx, resref))
            .collect::<Result<Vec<_>>>()?;
        file.root
            .add_field(GffField::new("ItemList", F::List(list)));
    }
    if !spec.equipment.is_empty() {
        let mut list = Vec::with_capacity(spec.equipment.len());
        for (&slot, resref) in &spec.equipment {
            if !valid_resref(resref) {
                return Err(invalid(&format!("equipment.{slot}"), "a valid UTI ResRef"));
            }
            let mut entry = GffStruct::new();
            entry.type_id = slot;
            entry.add_field(GffField::new(
                "EquippedRes",
                F::ResRef(resref.to_ascii_lowercase()),
            ));
            list.push(entry);
        }
        file.root
            .add_field(GffField::new("Equip_ItemList", F::List(list)));
    }
    Ok(file)
}

/// Extract a [`Blueprint`] from an existing native `UTC ` GFF file for round-trip editing.
pub fn extract_blueprint(gff: &GffFile) -> Result<Blueprint> {
    if gff.type_name().trim() != "UTC" {
        return Err(EditError::TypeMismatch {
            path: "UTC".into(),
            message: format!("expected UTC GFF, found {:?}", gff.type_name().trim()),
        });
    }
    let root = &gff.root;
    let resref = match root.field("TemplateResRef").map(|f| &f.value) {
        Some(F::ResRef(s)) => s.clone(),
        _ => String::new(),
    };
    let tag = match root.field("Tag").map(|f| &f.value) {
        Some(F::ExoString(s)) => s.clone(),
        _ => String::new(),
    };
    let name = match root.field("FirstName").map(|f| &f.value) {
        Some(F::ExoLocString(loc)) => loc
            .substrings
            .iter()
            .find(|s| s.string_id == 0)
            .or_else(|| loc.substrings.first())
            .map(|s| s.text.clone())
            .unwrap_or_default(),
        _ => String::new(),
    };
    let byte = |k| match root.field(k).map(|f| &f.value) {
        Some(F::Byte(v)) => Some(*v),
        _ => None,
    };
    let word = |k| match root.field(k).map(|f| &f.value) {
        Some(F::Word(v)) => Some(*v),
        _ => None,
    };
    let short = |k| match root.field(k).map(|f| &f.value) {
        Some(F::Short(v)) => Some(*v),
        _ => None,
    };
    let int = |k| match root.field(k).map(|f| &f.value) {
        Some(F::Int(v)) => Some(*v),
        _ => None,
    };
    let resref_opt = |k| match root.field(k).map(|f| &f.value) {
        Some(F::ResRef(s)) if !s.is_empty() => Some(s.clone()),
        _ => None,
    };
    let (class, level) = match root.field("ClassList").map(|f| &f.value) {
        Some(F::List(rows)) if !rows.is_empty() => {
            let c = match rows[0].field("Class").map(|f| &f.value) {
                Some(F::Int(v)) => (*v).clamp(0, i32::from(u8::MAX)) as u8,
                _ => 0,
            };
            let l = match rows[0].field("ClassLevel").map(|f| &f.value) {
                Some(F::Short(v)) => *v,
                _ => 1,
            };
            (c, l)
        }
        _ => (0, 1),
    };
    let attributes = Some(Attributes {
        str: byte("Str").unwrap_or(10),
        dex: byte("Dex").unwrap_or(10),
        con: byte("Con").unwrap_or(10),
        int: byte("Int").unwrap_or(10),
        wis: byte("Wis").unwrap_or(10),
        cha: byte("Cha").unwrap_or(10),
    });
    let scripts_raw = CreatureScripts {
        on_heartbeat: resref_opt("ScriptHeartbeat"),
        on_notice: resref_opt("ScriptOnNotice"),
        on_spell_at: resref_opt("ScriptSpellAt"),
        on_attacked: resref_opt("ScriptAttacked"),
        on_damaged: resref_opt("ScriptDamaged"),
        on_disturbed: resref_opt("ScriptDisturbed"),
        on_end_round: resref_opt("ScriptEndRound"),
        on_dialogue: resref_opt("ScriptDialogue"),
        on_spawn: resref_opt("ScriptSpawn"),
        on_rested: resref_opt("ScriptRested"),
        on_death: resref_opt("ScriptDeath"),
        on_user_defined: resref_opt("ScriptUserDefine"),
    };
    let scripts = (scripts_raw != CreatureScripts::default()).then_some(scripts_raw);
    let feats = match root.field("FeatList").map(|f| &f.value) {
        Some(F::List(rows)) => rows
            .iter()
            .filter_map(|row| match row.field("Feat").map(|f| &f.value) {
                Some(F::Word(v)) => Some(*v),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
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
    let equipment = match root.field("Equip_ItemList").map(|f| &f.value) {
        Some(F::List(rows)) => rows
            .iter()
            .filter_map(|row| match row.field("EquippedRes").map(|f| &f.value) {
                Some(F::ResRef(s)) if !s.is_empty() => Some((row.type_id, s.clone())),
                _ => None,
            })
            .collect(),
        _ => BTreeMap::new(),
    };

    Ok(Blueprint {
        resref,
        tag,
        name,
        appearance: word("Appearance_Type").unwrap_or_default(),
        faction: word("FactionID").unwrap_or_default(),
        race: byte("Race").unwrap_or_default(),
        gender: byte("Gender").unwrap_or_default(),
        class,
        level,
        hit_points: short("HitPoints").unwrap_or(1),
        conversation: resref_opt("Conversation"),
        subrace: byte("SubraceIndex"),
        soundset: word("SoundSetFile"),
        alignment_good_evil: byte("GoodEvil"),
        alignment_law_chaos: byte("LawfulChaotic"),
        attributes,
        natural_ac: byte("NaturalAC"),
        walk_rate: int("WalkRate"),
        perception_range: byte("PerceptionRange"),
        plot: byte("Plot").map(|v| v != 0),
        min_1_hp: byte("Min1HP").map(|v| v != 0),
        disarmable: byte("Disarmable").map(|v| v != 0),
        no_perm_death: byte("NoPermDeath").map(|v| v != 0),
        scripts,
        feats,
        inventory,
        equipment,
    })
}

/// Append a creature instance while retaining existing GIT content.
pub fn add_creature(area: &mut GffFile, placement: &Placement) -> Result<usize> {
    const LIST: &str = "Creature List";
    if area.type_name().trim() != "GIT" {
        return Err(EditError::TypeMismatch {
            path: LIST.into(),
            message: "creature placement requires an area GIT".into(),
        });
    }
    if !valid_resref(&placement.template) {
        return Err(invalid("template", "a valid UTC ResRef"));
    }
    if !placement.bearing.is_finite() || !placement.position.iter().all(|value| value.is_finite()) {
        return Err(invalid(LIST, "finite position and bearing"));
    }
    let [x, y, z] = placement.position;
    // Native creature orientation vectors face +Y at zero bearing.
    let (sine, cosine) = placement.bearing.sin_cos();
    let mut entry = GffStruct::new();
    entry.type_id = 4;
    set_fields(
        &mut entry,
        [
            (
                "TemplateResRef",
                F::ResRef(placement.template.to_ascii_lowercase()),
            ),
            ("XPosition", F::Float(x)),
            ("YPosition", F::Float(y)),
            ("ZPosition", F::Float(z)),
            ("XOrientation", F::Float(-sine)),
            ("YOrientation", F::Float(cosine)),
        ],
    );
    let Some(field) = area.root.field_mut(LIST) else {
        area.root
            .add_field(GffField::new(LIST, F::List(vec![entry])));
        return Ok(0);
    };
    let F::List(entries) = &mut field.value else {
        return Err(EditError::TypeMismatch {
            path: LIST.into(),
            message: "expected a creature list".into(),
        });
    };
    let index = entries.len();
    entries.push(entry);
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rich_creature_blueprint_round_trips() {
        let mut equipment = BTreeMap::new();
        equipment.insert(1, "armor_01".into());
        equipment.insert(4, "blade_01".into());
        let spec = Blueprint {
            resref: "guard_capt".into(),
            tag: "GUARD_CAPT".into(),
            name: "Guard Captain".into(),
            appearance: 12,
            faction: 1,
            race: 6,
            gender: 1,
            class: 1,
            level: 5,
            hit_points: 60,
            conversation: Some("capt_dlg".into()),
            subrace: Some(2),
            soundset: Some(7),
            alignment_good_evil: Some(45),
            alignment_law_chaos: Some(80),
            attributes: Some(Attributes {
                str: 16,
                dex: 14,
                con: 15,
                int: 11,
                wis: 12,
                cha: 13,
            }),
            natural_ac: Some(3),
            walk_rate: Some(4),
            perception_range: Some(11),
            plot: Some(true),
            min_1_hp: Some(true),
            disarmable: Some(false),
            no_perm_death: Some(true),
            scripts: Some(CreatureScripts {
                on_spawn: Some("c_spawn".into()),
                on_death: Some("c_death".into()),
                ..Default::default()
            }),
            feats: vec![1, 42, 99],
            inventory: vec!["medpac_01".into(), "cred_01".into()],
            equipment,
        };
        let bytes = build_blueprint(&spec).unwrap().to_bytes().unwrap();
        let parsed = GffFile::parse(&bytes, "guard_capt.utc").unwrap();
        let extracted = extract_blueprint(&parsed).unwrap();
        assert_eq!(extracted, spec);
        assert_eq!(
            build_blueprint(&extracted).unwrap().to_bytes().unwrap(),
            bytes
        );
    }
}
