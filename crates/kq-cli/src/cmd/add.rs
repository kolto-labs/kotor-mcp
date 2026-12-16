//! `kq add` — append a GFF list struct, 2DA row, TLK entry, or archive member.

use anyhow::{Context, Result};
use kq_edit::to_typed_json;
use serde_json::Value;

use crate::edit_target::{commit_doc_write, load_doc, WriteFlags};
use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Resource to modify: ResRef, file path, or `kq-typed-1` JSON.
    #[arg(value_name = "TARGET")]
    target: String,

    /// Target list path (GFF), `@label` (2DA row), `""` (TLK), or `member.ext` (archive).
    #[arg(value_name = "PATH")]
    path: String,

    /// JSON payload (or `-` to read JSON from stdin).
    #[arg(value_name = "JSON", allow_hyphen_values = true)]
    payload: String,

    /// Read the starting resource from this container label.
    #[arg(long, value_name = "NAME")]
    from: Option<String>,

    #[command(flatten)]
    write: WriteFlags,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let raw = if args.payload == "-" {
        std::io::read_to_string(std::io::stdin()).context("reading JSON payload from stdin")?
    } else {
        args.payload.clone()
    };
    let payload: Value = serde_json::from_str(&raw).context("parsing JSON payload for `add`")?;

    let mut loaded = load_doc(ctx, &args.target, args.from.as_deref())?;
    let before = to_typed_json(&loaded.doc);
    let _info = kq_edit::ops::add(&mut loaded.doc, &args.path, payload)?;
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
