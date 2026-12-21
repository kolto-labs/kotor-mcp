//! Inspect and retarget KotOR dialogue links.

pub(super) mod scripts;
mod twine;

use std::{fs, io, path::PathBuf};

use anyhow::{bail, Context, Result};
use kq_edit::{camera, dialogue, path::GffPath, to_typed_json, Doc};
use odyssey_formats::dlg::{redirect_link, DialogueGraph, Link, LinkSite, Node};
use serde_json::{json, Value};

use super::script_audit::ScriptAudit;
use crate::edit_target::{commit_doc_write, load_doc, write_blueprint, WriteFlags};
use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    #[command(subcommand)]
    action: Action,
}

#[derive(clap::Subcommand)]
enum Action {
    /// Build a native dialogue from an ordered entry/reply blueprint.
    Build(Build),
    /// List links and optionally check camera IDs and compiled scripts.
    Graph(Graph),
    /// Export the dialogue graph as PyKotor-compatible Twine JSON.
    TwineExport(Input),
    /// Build a new native dialogue from a Twine JSON graph.
    TwineImport(TwineImport),
    /// Apply passage text and retarget existing links from an edited Twine export.
    TwineApply(TwineApply),
    /// Point an existing link to another node.
    Redirect(Redirect),
}

#[derive(clap::Args)]
struct Build {
    /// Blueprint JSON, or '-' to read from stdin.
    #[arg(value_name = "JSON", allow_hyphen_values = true)]
    blueprint: String,
    #[command(flatten)]
    write: WriteFlags,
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
struct Graph {
    #[command(flatten)]
    input: Input,

    /// Area GIT file or ResRef to check for static camera IDs.
    #[arg(long)]
    camera_area: Option<String>,

    /// Select the container for an indexed area GIT.
    #[arg(long, requires = "camera_area")]
    camera_from: Option<String>,

    /// Audit action, condition, end, and abort script references.
    #[arg(long)]
    scripts: bool,

    /// Module where the dialogue runs. Defaults to the indexed DLG's module.
    #[arg(long, requires = "scripts")]
    script_module: Option<String>,
}

#[derive(clap::Args)]
struct TwineImport {
    /// Twine JSON file, or '-' to read from stdin.
    story: PathBuf,
    /// ResRef for the new DLG, without the extension.
    resref: String,
    #[command(flatten)]
    write: WriteFlags,
}

#[derive(clap::Args)]
struct TwineApply {
    #[command(flatten)]
    input: Input,
    /// Edited Twine JSON from kq dialogue twine-export.
    story: PathBuf,
    #[command(flatten)]
    write: WriteFlags,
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
        Action::Build(args) => {
            let json = if args.blueprint == "-" {
                io::read_to_string(io::stdin().lock())?
            } else {
                args.blueprint
            };
            let spec: dialogue::Blueprint =
                serde_json::from_str(&json).context("parsing dialogue blueprint JSON")?;
            let filename = format!("{}.dlg", spec.resref.to_ascii_lowercase());
            let doc = Doc::Gff(dialogue::build_blueprint(&spec)?);
            return write_blueprint(ctx, &args.write, &filename, doc);
        }
        Action::Graph(args) => {
            let loaded = load_doc(ctx, &args.input.target, args.input.from.as_deref())?;
            let Doc::Gff(file) = &loaded.doc else {
                bail!("expected a DLG resource");
            };
            let graph = DialogueGraph::read(file)?;
            let mut report = json!({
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
            });
            if let Some(target) = args.camera_area {
                let loaded = load_doc(ctx, &target, args.camera_from.as_deref())?;
                let Doc::Gff(area) = &loaded.doc else {
                    bail!("expected an area GIT resource");
                };
                report["static_cameras"] = json!({
                    "area_source": loaded.label,
                    "check": camera::check_dialogue_cameras(file, area)?,
                });
            }
            let mut exit_code = exit::OK;
            if args.scripts {
                let index = ctx.index()?;
                let module = args
                    .script_module
                    .as_deref()
                    .or(loaded.module_root.as_deref());
                scripts::check_scope(&index, module)?;
                let mut audit = ScriptAudit::new(&index, module);
                scripts::scan(&mut audit, &loaded.label, file)?;
                let bindings = audit.checks;
                if bindings.iter().any(|binding| !binding.valid()) {
                    exit_code = exit::DIFFER;
                }
                report["scripts"] = json!({"valid": exit_code == exit::OK, "bindings": bindings});
            }
            ctx.out.json_value(&report)?;
            return Ok(exit_code);
        }
        Action::TwineExport(input) => {
            let loaded = load_doc(ctx, &input.target, input.from.as_deref())?;
            let Doc::Gff(file) = &loaded.doc else {
                bail!("expected a DLG resource");
            };
            ctx.out
                .json_value(&twine::export(file, &loaded.filename)?)?;
        }
        Action::TwineImport(args) => {
            let json = if args.story.as_os_str() == "-" {
                io::read_to_string(io::stdin().lock())?
            } else {
                fs::read_to_string(&args.story)
                    .with_context(|| format!("cannot read {}", args.story.display()))?
            };
            let spec = twine::import(&json, args.resref)?;
            let filename = format!("{}.dlg", spec.resref.to_ascii_lowercase());
            let doc = Doc::Gff(dialogue::build_blueprint(&spec)?);
            return write_blueprint(ctx, &args.write, &filename, doc);
        }
        Action::TwineApply(args) => {
            edit(ctx, args.input, &args.write, |file| {
                let bytes = fs::read(&args.story)
                    .with_context(|| format!("cannot read {}", args.story.display()))?;
                let story = serde_json::from_slice(&bytes)
                    .with_context(|| format!("invalid Twine JSON in {}", args.story.display()))?;
                twine::apply(file, &story)
            })?;
        }
        Action::Redirect(args) => {
            let site = parse_site(&args.link)?;
            let target = match site {
                LinkSite::EntryReply { .. } => Node::Reply(args.index),
                LinkSite::Start(_) | LinkSite::ReplyEntry { .. } => Node::Entry(args.index),
            };
            edit(ctx, args.input, &args.write, |file| {
                Ok(redirect_link(file, site, target)?)
            })?;
        }
    }
    Ok(exit::OK)
}

fn edit(
    ctx: &Ctx,
    input: Input,
    write: &WriteFlags,
    change: impl FnOnce(&mut odyssey_formats::gff::GffFile) -> Result<()>,
) -> Result<()> {
    let mut loaded = load_doc(ctx, &input.target, input.from.as_deref())?;
    let before = to_typed_json(&loaded.doc);
    let Doc::Gff(file) = &mut loaded.doc else {
        bail!("expected a DLG resource");
    };
    change(file)?;
    commit_doc_write(
        ctx,
        &mut loaded.doc,
        &before,
        &loaded.filename,
        &loaded.origin,
        write,
        &loaded.label,
    )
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
