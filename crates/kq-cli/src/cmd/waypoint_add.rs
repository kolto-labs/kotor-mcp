use anyhow::{bail, Context, Result};
use kq_edit::{to_typed_json, waypoint, Doc};
use std::io;

use crate::edit_target::{commit_doc_write, load_doc, WriteFlags};
use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Area GIT to edit, specified by a file path or ResRef.
    target: String,

    /// Waypoint JSON with a tag and XYZ position, or '-' for stdin.
    #[arg(value_name = "JSON", allow_hyphen_values = true)]
    waypoint: String,

    /// Read the original GIT from this archive or module.
    #[arg(long)]
    from: Option<String>,

    #[command(flatten)]
    write: WriteFlags,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let specification = if args.waypoint == "-" {
        io::read_to_string(io::stdin().lock()).context("reading waypoint JSON from stdin")?
    } else {
        args.waypoint
    };
    let placement = serde_json::from_str(&specification).context("parsing waypoint JSON")?;
    let mut loaded = load_doc(ctx, &args.target, args.from.as_deref())?;
    let before = to_typed_json(&loaded.doc);
    let Doc::Gff(gff) = &mut loaded.doc else {
        bail!("waypoint placement requires an area GIT");
    };
    waypoint::add_waypoint(gff, &placement)?;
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
