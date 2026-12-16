//! `kq set` — update a field, 2DA cell, TLK field, or SSF slot.

use anyhow::Result;
use kq_edit::{to_typed_json, GffType};

use crate::edit_target::{commit_doc_write, load_doc, WriteFlags};
use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Resource to modify: ResRef, file path, or `kq-typed-1` JSON.
    #[arg(value_name = "TARGET")]
    target: String,

    /// Path to set (`A.B[3].C`, `FirstName(lang0)`, `row.col`, `0.text`, `Battlecry 1`).
    #[arg(value_name = "PATH")]
    path: String,

    /// Value to assign.
    #[arg(value_name = "VALUE", allow_hyphen_values = true)]
    value: String,

    /// Explicit GFF field type when creating a missing field (Byte, Short, Int, Float, ExoString, ResRef, ...).
    #[arg(long = "type", value_name = "TYPE")]
    gff_type: Option<String>,

    /// Read the starting resource from this container label.
    #[arg(long, value_name = "NAME")]
    from: Option<String>,

    #[command(flatten)]
    write: WriteFlags,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let gff_ty: Option<GffType> = args.gff_type.as_deref().map(str::parse).transpose()?;

    let mut loaded = load_doc(ctx, &args.target, args.from.as_deref())?;
    let before = to_typed_json(&loaded.doc);
    kq_edit::ops::set(&mut loaded.doc, &args.path, &args.value, gff_ty)?;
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
