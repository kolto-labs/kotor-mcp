use anyhow::{bail, Context, Result};
use kq_edit::{camera, to_typed_json, Doc};
use std::io;

use crate::edit_target::{commit_doc_write, load_doc, WriteFlags};
use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Area GIT to edit, specified by a file path or ResRef.
    target: String,

    /// Camera JSON with its ID, position, orientation and settings, or '-' for stdin.
    #[arg(value_name = "JSON", allow_hyphen_values = true)]
    camera: String,

    /// Read the original GIT from this archive or module.
    #[arg(long)]
    from: Option<String>,

    #[command(flatten)]
    write: WriteFlags,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let specification = if args.camera == "-" {
        io::read_to_string(io::stdin().lock()).context("reading camera JSON from stdin")?
    } else {
        args.camera
    };
    let placement = serde_json::from_str(&specification).context("parsing camera JSON")?;
    let mut loaded = load_doc(ctx, &args.target, args.from.as_deref())?;
    let before = to_typed_json(&loaded.doc);
    let Doc::Gff(gff) = &mut loaded.doc else {
        bail!("camera placement requires an area GIT");
    };
    camera::add_camera(gff, &placement)?;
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
