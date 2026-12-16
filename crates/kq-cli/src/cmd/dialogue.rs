//! Inspect and retarget KotOR dialogue links.

mod twine;

use anyhow::{bail, Result};
use kq_edit::{path::GffPath, to_typed_json, Doc};
use odyssey_formats::dlg::{redirect_link, DialogueGraph, Link, LinkSite, Node};
use serde_json::{json, Value};

use crate::edit_target::{commit_doc_write, load_doc, WriteFlags};
use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    #[command(subcommand)]
    action: Action,
}

#[derive(clap::Subcommand)]
enum Action {
    /// List dialogue links and flag missing targets.
    Graph(Input),
    /// Export the dialogue graph as PyKotor-compatible Twine JSON.
    TwineExport(Input),
    /// Point an existing link to another node.
    Redirect(Redirect),
}

#[derive(clap::Args)]
struct Input {
    /// DLG resource name, binary file, or kq-typed-1 JSON.
    target: String,
    /// Read an indexed resource from this container.
    #[arg(long)]
    from: Option<String>,
}

#[derive(clap::Args)]
struct Redirect {
    #[command(flatten)]
    input: Input,
    /// Link path, such as StartingList[0] or EntryList[1].RepliesList[0].
    link: String,
    /// Zero-based index in the link's destination list.
    index: u32,
    #[command(flatten)]
    write: WriteFlags,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    match args.action {
        Action::Graph(input) => {
            let loaded = load_doc(ctx, &input.target, input.from.as_deref())?;
            let Doc::Gff(file) = &loaded.doc else {
                bail!("expected a DLG resource");
            };
            let graph = DialogueGraph::read(file)?;
            ctx.out.json_value(&json!({
                "source": loaded.label,
                "entry_count": graph.entry_count,
                "reply_count": graph.reply_count,
                "links": graph.links.into_iter().map(|link| {
                    let count = match link.target {
                        Node::Entry(_) => graph.entry_count,
                        Node::Reply(_) => graph.reply_count,
                    };
                    link_json(link, count)
                }).collect::<Vec<_>>(),
            }))?;
        }
        Action::TwineExport(input) => {
            let loaded = load_doc(ctx, &input.target, input.from.as_deref())?;
            let Doc::Gff(file) = &loaded.doc else {
                bail!("expected a DLG resource");
            };
            ctx.out
                .json_value(&twine::export(file, &loaded.filename)?)?;
        }
        Action::Redirect(args) => {
            let site = parse_site(&args.link)?;
            let target = match site {
                LinkSite::EntryReply { .. } => Node::Reply(args.index),
                LinkSite::Start(_) | LinkSite::ReplyEntry { .. } => Node::Entry(args.index),
            };
            let mut loaded = load_doc(ctx, &args.input.target, args.input.from.as_deref())?;
            let before = to_typed_json(&loaded.doc);
            let Doc::Gff(file) = &mut loaded.doc else {
                bail!("expected a DLG resource");
            };
            redirect_link(file, site, target)?;
            commit_doc_write(
                ctx,
                &mut loaded.doc,
                &before,
                &loaded.filename,
                &loaded.origin,
                &args.write,
                &loaded.label,
            )?;
        }
    }
    Ok(exit::OK)
}

fn link_json(link: Link, target_count: usize) -> Value {
    let (kind, index) = match link.target {
        Node::Entry(index) => ("entry", index),
        Node::Reply(index) => ("reply", index),
    };
    json!({
        "link": link.site.to_string(),
        "target": { "kind": kind, "index": index },
        "dangling": index as usize >= target_count,
    })
}

fn parse_site(raw: &str) -> Result<LinkSite> {
    let path = GffPath::parse(raw)?;
    if path.selector.is_none() {
        let segments: Vec<_> = path.segments.iter().map(String::as_str).collect();
        match segments.as_slice() {
            ["StartingList", link] => return Ok(LinkSite::Start(link.parse()?)),
            ["EntryList", entry, "RepliesList", link] => {
                return Ok(LinkSite::EntryReply {
                    entry: entry.parse()?,
                    link: link.parse()?,
                });
            }
            ["ReplyList", reply, "EntriesList", link] => {
                return Ok(LinkSite::ReplyEntry {
                    reply: reply.parse()?,
                    link: link.parse()?,
                });
            }
            _ => {}
        }
    }
    bail!("expected a DLG link path, such as StartingList[0]");
}
