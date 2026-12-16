//! Apply passage edits without rebuilding the underlying DLG or its links.

use std::collections::HashMap;

use anyhow::{bail, ensure, Context, Result};
use odyssey_formats::gff::{FieldValue, GffFile, GffStruct};
use serde_json::Value;

use super::{export, projected_line};

pub(in crate::cmd::dialogue) fn apply(file: &mut GffFile, story: &Value) -> Result<()> {
    let original = export(file, "")?;
    ensure!(
        story["ifid"] == original["ifid"],
        "the Twine story does not match this DLG; export the current dialogue first"
    );
    ensure!(
        story["startnode"] == original["startnode"]
            && story["kq-startnodes"] == original["kq-startnodes"],
        "Twine apply requires the original starting passages"
    );
    let expected = original["passages"]
        .as_array()
        .context("missing exported passages")?;
    let passages = story["passages"].as_array().context("missing passages")?;
    ensure!(
        passages.len() == expected.len(),
        "passages cannot be added or removed"
    );

    let mut by_name = HashMap::new();
    for passage in passages {
        let name = passage["name"].as_str().context("missing passage name")?;
        ensure!(
            by_name.insert(name, passage).is_none(),
            "duplicate passage {name}"
        );
    }

    let mut expected = expected.iter();
    for (list, links, destination, target_list) in [
        ("EntryList", "RepliesList", "reply ", "ReplyList"),
        ("ReplyList", "EntriesList", "entry ", "EntryList"),
    ] {
        let target_count = match file.root.field(target_list).map(|field| &field.value) {
            Some(FieldValue::List(nodes)) => nodes.len(),
            _ => 0,
        };
        if let Some(FieldValue::List(nodes)) = file.root.field_mut(list).map(|f| &mut f.value) {
            for node in nodes {
                let original = expected.next().context("missing exported passage")?;
                let name = original["name"]
                    .as_str()
                    .context("missing exported passage name")?;
                let passage = by_name
                    .get(name)
                    .with_context(|| format!("missing passage {name}"))?;
                ensure!(
                    passage["pid"] == original["pid"] && passage["tags"] == original["tags"],
                    "{name}: keep the original passage ID and tags"
                );
                ensure!(
                    passage["metadata"]["custom"] == original["metadata"]["custom"],
                    "{name}: edit dialogue metadata through the typed GFF API"
                );
                let text = passage["text"]
                    .as_str()
                    .with_context(|| format!("{name}: missing text"))?;
                apply_passage(node, text, links, destination, target_count)
                    .with_context(|| format!("invalid passage {name}"))?;
            }
        }
    }
    Ok(())
}

fn apply_passage(
    node: &mut GffStruct,
    passage: &str,
    link_label: &str,
    destination: &str,
    target_count: usize,
) -> Result<()> {
    let (text, mut markup) = match passage.find("[[") {
        Some(offset) => {
            let text = &passage[..offset];
            let text = if text.is_empty() {
                text
            } else {
                text.strip_suffix(' ')
                    .context("separate the text and trailing links with a space")?
            };
            (text, &passage[offset..])
        }
        None => (passage, ""),
    };
    let links = match node.field_mut(link_label).map(|f| &mut f.value) {
        Some(FieldValue::List(links)) => links.as_mut_slice(),
        _ => &mut [],
    };
    for link in links {
        let (label, rest) = markup
            .strip_prefix("[[")
            .and_then(|markup| markup.split_once("]]"))
            .context("each original link must have a trailing Twine link")?;
        let name = label.split_once("->").map_or(label, |(_, target)| target);
        let index: u32 = name
            .strip_prefix(destination)
            .context("invalid link target kind")?
            .parse()
            .context("invalid destination index")?;
        ensure!(
            (index as usize) < target_count && name[destination.len()..] == index.to_string(),
            "missing dialogue destination {name}"
        );
        let field = link.field_mut("Index").context("missing link index")?;
        field.value = FieldValue::Dword(index);
        markup = rest.trim_start();
    }
    ensure!(
        markup.is_empty(),
        "links must match the original slots in order"
    );

    match node.field_mut("Text").map(|f| &mut f.value) {
        Some(FieldValue::ExoLocString(localized)) => {
            let line = projected_line(localized);
            if text != line.map_or("", |line| line.text.as_str()) {
                ensure!(
                    localized.strref == u32::MAX,
                    "edit this talk-table reference through the typed GFF or TLK API"
                );
                ensure!(
                    text.chars().all(|c| c != '\0' && u32::from(c) <= 0xff),
                    "dialogue text must fit the GFF codec's single-byte character encoding"
                );
                localized.set_string_by_id(line.map_or(0, |line| line.string_id), text, true)?;
            }
        }
        _ if !text.is_empty() => bail!("this node has no editable localized Text field"),
        _ => {}
    }
    Ok(())
}
