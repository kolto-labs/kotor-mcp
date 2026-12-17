use anyhow::{bail, Context, Result};
use kq_edit::{to_typed_json, trigger, Doc};
use std::io;

use crate::edit_target::{commit_doc_write, load_doc, WriteFlags};
use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Area GIT to edit, specified by a file path or ResRef.
    target: String,

    /// Trigger JSON with tag, UTT template, XYZ position, relative geometry and optional transition, or '-' for stdin.
    #[arg(value_name = "JSON", allow_hyphen_values = true)]
    trigger: String,

    /// Read the original GIT from this archive or module.
    #[arg(long)]
    from: Option<String>,

    #[command(flatten)]
    write: WriteFlags,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let specification = if args.trigger == "-" {
        io::read_to_string(io::stdin().lock()).context("reading trigger JSON from stdin")?
    } else {
        args.trigger
    };
    let placement = serde_json::from_str(&specification).context("parsing trigger JSON")?;
    let mut loaded = load_doc(ctx, &args.target, args.from.as_deref())?;
    let before = to_typed_json(&loaded.doc);
    let Doc::Gff(gff) = &mut loaded.doc else {
        bail!("trigger placement requires an area GIT");
    };
    trigger::add_trigger(gff, &placement)?;
    commit_doc_write(
        ctx,
        &mut loaded.doc,
        &before,
        &loaded.filename,
        &loaded.origin,
        &args.write,
        &loaded.label,
    )?;
    Ok(exit::OK)
}
