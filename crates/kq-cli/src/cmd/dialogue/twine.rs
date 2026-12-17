//! A dialogue graph projection using PyKotor's Twine JSON interchange.

mod apply;
mod import;

pub(super) use apply::apply;
pub(super) use import::import;

use std::fmt::Write as _;

use anyhow::{ensure, Result};
use odyssey_formats::{
    dlg::{DialogueGraph, LinkSite, Node},
    gff::{ExoLocString, FieldValue, GffFile, GffStruct, SubString},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub(super) fn export(file: &GffFile, title: &str) -> Result<Value> {
    let graph = DialogueGraph::read(file)?;
    if let Some(link) = graph.dangling_links().next() {
        anyhow::bail!("cannot export dangling dialogue link {}", link.site);
    }
    let mut entries = vec![Vec::new(); graph.entry_count];
    let mut replies = vec![Vec::new(); graph.reply_count];
    let mut starters = Vec::new();
    for link in graph.links {
        match link.site {
            LinkSite::Start(_) => starters.push(link.target),
            LinkSite::EntryReply { entry, .. } => entries[entry].push(link.target),
            LinkSite::ReplyEntry { reply, .. } => replies[reply].push(link.target),
        }
    }

    let mut passages = Vec::with_capacity(entries.len() + replies.len());
    let mut append = |label, kind, links: Vec<Vec<Node>>| -> Result<()> {
        if let Some(FieldValue::List(nodes)) = file.root.field(label).map(|field| &field.value) {
            for (index, (node, links)) in nodes.iter().zip(links).enumerate() {
                passages.push(passage(node, kind, index, passages.len() + 1, &links)?);
            }
        }
        Ok(())
    };
    append("EntryList", "entry", entries)?;
    append("ReplyList", "reply", replies)?;

    let start_nodes: Vec<_> = starters
        .into_iter()
        .map(|node| match node {
            Node::Entry(index) => (u64::from(index) + 1).to_string(),
            Node::Reply(_) => unreachable!("DialogueGraph only allows entry starters"),
        })
        .collect();
    Ok(json!({
        "name": title,
        "ifid": stable_ifid(&file.to_bytes()?)?,
        "format": "Harlowe",
        "format-version": "3.3.7",
        "zoom": 1.0,
        "creator": "kq",
        "creator-version": env!("CARGO_PKG_VERSION"),
        "startnode": start_nodes.first().map_or("", String::as_str),
        "kq-startnodes": start_nodes,
        "passages": passages,
    }))
}

fn passage(
    node: &GffStruct,
    kind: &str,
    index: usize,
    pid: usize,
    links: &[Node],
) -> Result<Value> {
    let mut text = String::new();
    let mut custom = serde_json::Map::new();
    if let Some(FieldValue::ExoLocString(localized)) = node.field("Text").map(|field| &field.value)
    {
        if let Some(line) = projected_line(localized) {
            ensure!(
                !line.text.contains("[["),
                "{kind} {index}: dialogue text contains the Twine link delimiter [["
            );
            text.clone_from(&line.text);
        }
        if localized.strref != u32::MAX {
            custom.insert("strref".into(), json!(localized.strref.to_string()));
        }
    }
    for (label, key) in [
        ("Speaker", "speaker"),
        ("VO_ResRef", "vo_resref"),
        ("Sound", "sound"),
    ] {
        if let Some(FieldValue::ExoString(value) | FieldValue::ResRef(value)) =
            node.field(label).map(|field| &field.value)
        {
            if !value.is_empty() {
                custom.insert(key.into(), json!(value));
            }
        }
    }
    for &target in links {
        if !text.is_empty() {
            text.push(' ');
        }
        match target {
            Node::Entry(target) => write!(text, "[[entry {target}]]"),
            Node::Reply(target) => write!(text, "[[reply {target}]]"),
        }?;
    }
    Ok(json!({
        "name": format!("{kind} {index}"),
        "pid": pid.to_string(),
        "tags": [kind],
        "text": text,
        "metadata": { "position": "0,0", "size": "100,100", "custom": custom },
    }))
}

fn projected_line(localized: &ExoLocString) -> Option<&SubString> {
    localized
        .substrings
        .iter()
        .find(|line| line.string_id == 0)
        .or_else(|| localized.substrings.first())
}

fn stable_ifid(bytes: &[u8]) -> Result<String, std::fmt::Error> {
    let mut hash = Sha256::digest(bytes);
    hash[6] = (hash[6] & 0x0f) | 0x80;
    hash[8] = (hash[8] & 0x3f) | 0x80;
    let mut id = String::with_capacity(36);
    for (index, byte) in hash[..16].iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            id.push('-');
        }
        write!(id, "{byte:02x}")?;
    }
    Ok(id)
}
