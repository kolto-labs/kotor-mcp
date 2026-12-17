use anyhow::{bail, Context, Result};
use kq_edit::{area_map, to_typed_json, Doc};
use std::io;

use crate::edit_target::{commit_doc_write, load_doc, WriteFlags};
use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Area ARE to edit, specified by a file path or ResRef.
    target: String,

    /// Map calibration JSON, or '-' for stdin.
    #[arg(value_name = "JSON", allow_hyphen_values = true)]
    calibration: String,

    /// Read the original ARE from this archive or module.
    #[arg(long)]
    from: Option<String>,

    #[command(flatten)]
    write: WriteFlags,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let specification = if args.calibration == "-" {
        io::read_to_string(io::stdin().lock()).context("reading map calibration JSON from stdin")?
    } else {
        args.calibration
    };
    let calibration =
        serde_json::from_str(&specification).context("parsing map calibration JSON")?;
    let mut loaded = load_doc(ctx, &args.target, args.from.as_deref())?;
    let before = to_typed_json(&loaded.doc);
    let Doc::Gff(gff) = &mut loaded.doc else {
        bail!("map calibration requires an area ARE");
    };
    area_map::set_area_map(gff, &calibration)?;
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
