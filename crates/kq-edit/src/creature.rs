//! Odyssey creature templates and their area instances.

use crate::{item::valid_resref, EditError, Result};
use odyssey_formats::gff::{ExoLocString, FieldValue as F, GffField, GffFile, GffStruct};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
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
    #[serde(default)]
    pub conversation: Option<String>,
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
    for ability in ["Str", "Dex", "Con", "Int", "Wis", "Cha"] {
        file.root.add_field(GffField::new(ability, F::Byte(10)));
    }
    Ok(file)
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
