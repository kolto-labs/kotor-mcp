//! Author a native Odyssey dialogue graph using IDs local to the blueprint.

use std::collections::HashMap;

use crate::{item::valid_resref, EditError, Result};
use odyssey_formats::gff::{ExoLocString, FieldValue as F, GffField, GffFile, GffStruct};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blueprint {
    pub resref: String,
    pub starts: Vec<Link>,
    pub entries: Vec<Node>,
    #[serde(default)]
    pub replies: Vec<Node>,
    #[serde(default)]
    pub end_script: Option<String>,
    #[serde(default)]
    pub abort_script: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub target: String,
    #[serde(default)]
    pub condition: Option<String>,
    /// Second condition for KotOR II.
    #[serde(default)]
    pub condition2: Option<String>,
    #[serde(default)]
    pub is_child: bool,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum Text {
    English(String),
    Table(TableText),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableText {
    strref: u32,
    #[serde(default)]
    english: String,
}

impl Text {
    /// A talk-table reference with optional inline English text.
    pub fn with_strref(strref: u32, english: String) -> Self {
        Self::Table(TableText { strref, english })
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: String,
    pub text: Text,
    #[serde(default)]
    pub links: Vec<Link>,
    #[serde(default)]
    pub speaker: Option<String>,
    #[serde(default)]
    pub listener: Option<String>,
    #[serde(default)]
    pub script: Option<String>,
    /// Second action for KotOR II.
    #[serde(default)]
    pub script2: Option<String>,
    #[serde(default)]
    pub sound: Option<String>,
    #[serde(default)]
    pub voice: Option<String>,
    #[serde(default)]
    pub delay: Option<u32>,
}

fn invalid(path: String, expected: impl Into<String>) -> EditError {
    EditError::InvalidValue {
        path,
        expected_type: expected.into(),
    }
}

fn put(node: &mut GffStruct, fields: impl IntoIterator<Item = (&'static str, F)>) {
    for (label, value) in fields {
        node.add_field(GffField::new(label, value));
    }
}

fn resref(
    fields: &mut GffStruct,
    label: &'static str,
    value: Option<&str>,
    path: &str,
) -> Result<()> {
    if let Some(value) = value {
        if !valid_resref(value) {
            return Err(invalid(format!("{path}.{label}"), "a valid ResRef"));
        }
        put(fields, [(label, F::ResRef(value.to_ascii_lowercase()))]);
    }
    Ok(())
}

fn check_text(text: &str, path: String) -> Result<()> {
    if text.chars().any(|c| c == '\0' || u32::from(c) > 255) {
        return Err(invalid(path, "Latin-1 text without NUL"));
    }
    Ok(())
}

fn index_nodes<'a>(nodes: &'a [Node], list: &str) -> Result<HashMap<&'a str, u32>> {
    let mut lookup = HashMap::with_capacity(nodes.len());
    for (index, node) in nodes.iter().enumerate() {
        if node.id.trim().is_empty() || lookup.insert(node.id.as_str(), index as u32).is_some() {
            return Err(invalid(
                format!("{list}[{index}].id"),
                "a nonblank ID unique to this node list",
            ));
        }
    }
    Ok(lookup)
}

fn encode_links(
    links: &[Link],
    targets: &HashMap<&str, u32>,
    path: &str,
    starting: bool,
) -> Result<Vec<GffStruct>> {
    links
        .iter()
        .enumerate()
        .map(|(index, link)| {
            let path = format!("{path}[{index}]");
            let target = targets.get(link.target.as_str()).ok_or_else(|| {
                invalid(
                    format!("{path}.target"),
                    format!("an existing destination ID, got {:?}", link.target),
                )
            })?;
            let mut fields = GffStruct::new();
            fields.type_id = index as u32;
            put(&mut fields, [("Index", F::Dword(*target))]);
            if starting && link.is_child {
                return Err(invalid(
                    format!("{path}.is_child"),
                    "false for a starting link",
                ));
            }
            if !starting {
                put(&mut fields, [("IsChild", F::Byte(u8::from(link.is_child)))]);
            }
            resref(&mut fields, "Active", link.condition.as_deref(), &path)?;
            resref(&mut fields, "Active2", link.condition2.as_deref(), &path)?;
            Ok(fields)
        })
        .collect()
}

fn encode_nodes(
    nodes: &[Node],
    opposite: &HashMap<&str, u32>,
    entries: bool,
) -> Result<Vec<GffStruct>> {
    let (list, link_list) = if entries {
        ("EntryList", "RepliesList")
    } else {
        ("ReplyList", "EntriesList")
    };
    nodes
        .iter()
        .enumerate()
        .map(|(index, node)| {
            let path = format!("{list}[{index}]");
            if !entries && node.speaker.is_some() {
                return Err(invalid(
                    format!("{path}.speaker"),
                    "an entry node for a named speaker",
                ));
            }
            let mut fields = GffStruct::new();
            fields.type_id = index as u32;
            let (strref, english) = match &node.text {
                Text::English(english) => (u32::MAX, english),
                Text::Table(text) => (text.strref, &text.english),
            };
            check_text(english, format!("{path}.text"))?;
            let mut text = ExoLocString::new(strref);
            if !english.is_empty() {
                text.add_string(0, english)?;
            }
            put(
                &mut fields,
                [
                    ("Text", F::ExoLocString(text)),
                    ("Delay", F::Dword(node.delay.unwrap_or(u32::MAX))),
                    ("PlotIndex", F::Int(-1)),
                    (
                        link_list,
                        F::List(encode_links(
                            &node.links,
                            opposite,
                            &format!("{path}.{link_list}"),
                            false,
                        )?),
                    ),
                ],
            );
            for (label, value) in [("Speaker", &node.speaker), ("Listener", &node.listener)] {
                if let Some(value) = value {
                    check_text(value, format!("{path}.{label}"))?;
                    put(&mut fields, [(label, F::ExoString(value.clone()))]);
                }
            }
            for (label, value) in [
                ("Script", &node.script),
                ("Script2", &node.script2),
                ("Sound", &node.sound),
                ("VO_ResRef", &node.voice),
            ] {
                resref(&mut fields, label, value.as_deref(), &path)?;
            }
            if node.sound.is_some() {
                put(&mut fields, [("SoundExists", F::Byte(1))]);
            }
            Ok(fields)
        })
        .collect()
}

/// Compile ordered entry/reply links into native GFF indices.
pub fn build_blueprint(spec: &Blueprint) -> Result<GffFile> {
    if !valid_resref(&spec.resref) {
        return Err(invalid("resref".into(), "a valid DLG ResRef"));
    }
    if spec.starts.is_empty() {
        return Err(invalid("starts".into(), "at least one starting link"));
    }
    let entries = index_nodes(&spec.entries, "EntryList")?;
    let replies = index_nodes(&spec.replies, "ReplyList")?;
    let mut file = GffFile::new_file("DLG ", "dialogue.dlg");
    put(
        &mut file.root,
        [
            (
                "StartingList",
                F::List(encode_links(&spec.starts, &entries, "StartingList", true)?),
            ),
            (
                "EntryList",
                F::List(encode_nodes(&spec.entries, &replies, true)?),
            ),
            (
                "ReplyList",
                F::List(encode_nodes(&spec.replies, &entries, false)?),
            ),
            ("Skippable", F::Byte(1)),
        ],
    );
    resref(
        &mut file.root,
        "EndConversation",
        spec.end_script.as_deref(),
        "dialogue",
    )?;
    resref(
        &mut file.root,
        "EndConverAbort",
        spec.abort_script.as_deref(),
        "dialogue",
    )?;
    Ok(file)
}
