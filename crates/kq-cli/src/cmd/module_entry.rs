use anyhow::{bail, ensure, Context, Result};
use kq_edit::{module_entry, to_typed_json, Dest, Doc};
use std::io;

use crate::edit_target::{commit_doc_write, load_doc, parse_dest, TargetOrigin, WriteFlags};
use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Module IFO file or indexed resource name.
    target: String,

    /// Module metadata, entry area, XYZ position, and facing in degrees as JSON, or '-' for stdin.
    #[arg(value_name = "JSON", allow_hyphen_values = true)]
    entry: String,

    /// Read the original IFO from this module archive.
    #[arg(long)]
    from: Option<String>,

    #[command(flatten)]
    write: WriteFlags,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let json = if args.entry == "-" {
        io::read_to_string(io::stdin().lock()).context("reading module entry JSON from stdin")?
    } else {
        args.entry
    };
    let edit = serde_json::from_str(&json).context("parsing module entry JSON")?;
    if let Some(destination) = &args.write.to {
        ensure!(
            matches!(parse_dest(destination)?, Dest::Module(_)),
            "an IFO must be written to an explicit module or file"
        );
    }
    let mut loaded = load_doc(ctx, &args.target, args.from.as_deref())?;
    if matches!(&loaded.origin, TargetOrigin::Indexed { .. }) {
        ensure!(args.from.is_some(), "select the source module with --from");
        ensure!(
            args.write.to.is_some() || args.write.output.is_some(),
            "select a module with --to module:<name> or a file with --output"
        );
    }
    let before = to_typed_json(&loaded.doc);
    let Doc::Gff(ifo) = &mut loaded.doc else {
        bail!("module entry editing requires an IFO");
    };
    module_entry::set_entry_point(ifo, &edit)?;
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
