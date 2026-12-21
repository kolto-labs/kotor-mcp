use anyhow::{bail, Context, Result};
use kq_edit::{area_lighting, to_typed_json, Doc};
use std::io;

use crate::edit_target::{commit_doc_write, load_doc, WriteFlags};
use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Area ARE to edit, specified by a file path or ResRef.
    target: String,

    /// Area lighting JSON, or '-' for stdin.
    #[arg(value_name = "JSON", allow_hyphen_values = true)]
    lighting: String,

    /// Read the original ARE from this archive or module.
    #[arg(long)]
    from: Option<String>,

    #[command(flatten)]
    write: WriteFlags,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let specification = if args.lighting == "-" {
        io::read_to_string(io::stdin().lock()).context("reading area lighting JSON from stdin")?
    } else {
        args.lighting
    };
    let lighting = serde_json::from_str(&specification).context("parsing area lighting JSON")?;
    let mut loaded = load_doc(ctx, &args.target, args.from.as_deref())?;
    let before = to_typed_json(&loaded.doc);
    let Doc::Gff(gff) = &mut loaded.doc else {
        bail!("area lighting requires an area ARE");
    };
    area_lighting::set_area_lighting(gff, &lighting)?;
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
