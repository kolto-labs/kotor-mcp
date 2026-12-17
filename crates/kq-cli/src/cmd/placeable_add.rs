use anyhow::{bail, Context, Result};
use kq_edit::{placeable, to_typed_json, Doc};
use std::io;

use crate::edit_target::{commit_doc_write, load_doc, WriteFlags};
use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Area GIT to edit, specified by a file path or ResRef.
    target: String,

    /// Placeable JSON with template, XYZ position, and bearing in radians, or '-' for stdin.
    #[arg(value_name = "JSON", allow_hyphen_values = true)]
    placeable: String,

    /// Read the original GIT from this archive or module.
    #[arg(long)]
    from: Option<String>,

    #[command(flatten)]
    write: WriteFlags,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let specification = if args.placeable == "-" {
        io::read_to_string(io::stdin().lock()).context("reading placeable JSON from stdin")?
    } else {
        args.placeable
    };
    let placement = serde_json::from_str(&specification).context("parsing placeable JSON")?;
    let mut loaded = load_doc(ctx, &args.target, args.from.as_deref())?;
    let before = to_typed_json(&loaded.doc);
    let Doc::Gff(gff) = &mut loaded.doc else {
        bail!("placeable placement requires an area GIT");
    };
    placeable::add_placeable(gff, &placement)?;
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
