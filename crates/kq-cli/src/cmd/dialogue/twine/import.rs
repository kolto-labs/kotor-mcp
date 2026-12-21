//! Build a native DLG blueprint from a Twine passage graph.

use std::collections::{HashMap, HashSet};

use anyhow::{ensure, Context, Result};
use kq_edit::dialogue::{Blueprint, Link, Node, Text};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(untagged)]
enum StringOrNumber {
    Number(u64),
    String(String),
}

impl StringOrNumber {
    fn into_string(self) -> String {
        match self {
            Self::Number(id) => id.to_string(),
            Self::String(id) => id,
        }
    }
}

#[derive(Deserialize)]
struct Story {
    passages: Vec<Passage>,
    startnode: Option<StringOrNumber>,
    #[serde(rename = "kq-startnodes")]
    startnodes: Option<Vec<StringOrNumber>>,
}

#[derive(Deserialize)]
struct Passage {
    name: String,
    pid: StringOrNumber,
    tags: Vec<String>,
    text: String,
    #[serde(default)]
    metadata: Metadata,
}

#[derive(Default, Deserialize)]
struct Metadata {
    #[serde(default)]
    custom: Custom,
}

#[derive(Default, Deserialize)]
struct Custom {
    strref: Option<StringOrNumber>,
    speaker: Option<String>,
    sound: Option<String>,
    vo_resref: Option<String>,
}

pub(in crate::cmd::dialogue) fn import(json: &str, resref: String) -> Result<Blueprint> {
    let story: Story = serde_json::from_str(json).context("parsing Twine JSON")?;
    let mut entries = Vec::new();
    let mut replies = Vec::new();
    let mut ids = HashMap::new();
    let mut names = HashSet::new();
    for passage in story.passages {
        let entry = passage.tags.iter().any(|tag| tag == "entry");
        let reply = passage.tags.iter().any(|tag| tag == "reply");
        ensure!(
            entry != reply,
            "passage {:?} needs one entry or reply tag",
            passage.name
        );

        let pid = passage.pid.into_string();
        ensure!(
            !pid.trim().is_empty(),
            "passage {:?} has a blank PID",
            passage.name
        );
        ensure!(
            names.insert(passage.name.clone()),
            "duplicate passage name {:?}",
            passage.name
        );
        ensure!(
            ids.insert(pid.clone(), passage.name.clone()).is_none(),
            "duplicate passage PID {pid:?}"
        );

        let node_name = passage.name.clone();
        let node = build_node(passage.name, &passage.text, passage.metadata.custom)
            .with_context(|| format!("invalid passage {node_name:?}"))?;
        if entry {
            entries.push(node);
        } else {
            replies.push(node);
        }
    }

    let primary = story.startnode.map(StringOrNumber::into_string);
    let starts = match story.startnodes {
        Some(starts) => {
            let starts: Vec<_> = starts
                .into_iter()
                .map(StringOrNumber::into_string)
                .collect();
            ensure!(
                primary.as_ref().is_none_or(|id| starts.first() == Some(id)),
                "startnode must match the first PID in kq-startnodes"
            );
            starts
        }
        None => vec![primary.context("missing startnode")?],
    };
    let starts = starts
        .into_iter()
        .map(|pid| {
            let name = ids
                .get(&pid)
                .with_context(|| format!("unknown starting PID {pid:?}"))?;
            Ok(link(name))
        })
        .collect::<Result<_>>()?;
    Ok(Blueprint {
        resref,
        starts,
        entries,
        replies,
        end_script: None,
        abort_script: None,
    })
}

fn build_node(id: String, text: &str, custom: Custom) -> Result<Node> {
    let (english, mut markup) = match text.find("[[") {
        Some(offset) => {
            let (line, markup) = text.split_at(offset);
            (line.strip_suffix(' ').unwrap_or(line), markup)
        }
        None => (text, ""),
    };
    let mut links = Vec::new();
    while !markup.is_empty() {
        let (label, rest) = markup
            .strip_prefix("[[")
            .and_then(|text| text.split_once("]]"))
            .context("expected a trailing Twine link")?;
        let target = if let Some((_, target)) = label.split_once("->") {
            target
        } else if let Some((target, _)) = label.split_once("<-") {
            target
        } else if let Some((_, target)) = label.split_once('|') {
            target
        } else {
            label
        };
        ensure!(
            !target.trim().is_empty() && !label.contains("[["),
            "invalid Twine link {label:?}"
        );
        links.push(link(target));
        markup = rest.trim_start();
    }
    let text = match custom.strref.map(StringOrNumber::into_string) {
        None => Text::English(english.into()),
        Some(strref) => {
            let strref: u32 = strref
                .parse()
                .context("strref must be an unsigned 32-bit integer")?;
            Text::with_strref(strref, english.into())
        }
    };
    let nonempty = |value: Option<String>| value.filter(|value| !value.is_empty());
    Ok(Node {
        id,
        text,
        links,
        speaker: nonempty(custom.speaker),
        listener: None,
        script: None,
        script2: None,
        sound: nonempty(custom.sound),
        voice: nonempty(custom.vo_resref),
        delay: None,
        static_camera_id: None,
    })
}

fn link(target: &str) -> Link {
    Link {
        target: target.into(),
        condition: None,
        condition2: None,
        is_child: false,
    }
}
