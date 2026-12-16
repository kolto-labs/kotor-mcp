//! `kq unset` — delete a GFF field/list item, reset a 2DA cell, clear an SSF slot, or remove an archive member.

use anyhow::Result;
use kq_edit::to_typed_json;

use crate::edit_target::{commit_doc_write, load_doc, WriteFlags};
use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Resource to modify: ResRef, file path, or `kq-typed-1` JSON.
    #[arg(value_name = "TARGET")]
    target: String,

    /// Path to remove or clear.
    #[arg(value_name = "PATH")]
    path: String,

    /// Read the starting resource from this container label.
    #[arg(long, value_name = "NAME")]
    from: Option<String>,

    #[command(flatten)]
    write: WriteFlags,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let mut loaded = load_doc(ctx, &args.target, args.from.as_deref())?;
    let before = to_typed_json(&loaded.doc);
    kq_edit::ops::unset(&mut loaded.doc, &args.path)?;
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
