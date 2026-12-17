use anyhow::{bail, Context, Result};
use kq_edit::{store, to_typed_json, Doc};
use std::io;

use crate::edit_target::{commit_doc_write, load_doc, WriteFlags};
use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Area GIT to edit, specified by a file path or ResRef.
    target: String,

    /// Store JSON with template, XYZ position, and bearing in radians, or '-' for stdin.
    #[arg(value_name = "JSON", allow_hyphen_values = true)]
    store: String,

    /// Read the original GIT from this archive or module.
    #[arg(long)]
    from: Option<String>,

    #[command(flatten)]
    write: WriteFlags,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let specification = if args.store == "-" {
        io::read_to_string(io::stdin().lock()).context("reading store JSON from stdin")?
    } else {
        args.store
    };
    let placement = serde_json::from_str(&specification).context("parsing store JSON")?;
    let mut loaded = load_doc(ctx, &args.target, args.from.as_deref())?;
    let before = to_typed_json(&loaded.doc);
    let Doc::Gff(gff) = &mut loaded.doc else {
        bail!("store placement requires an area GIT");
    };
    store::add_store(gff, &placement)?;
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
