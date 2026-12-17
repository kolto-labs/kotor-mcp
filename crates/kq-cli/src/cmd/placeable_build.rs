use crate::edit_target::{write_blueprint, WriteFlags};
use crate::Ctx;
use anyhow::{Context, Result};
use kq_edit::{placeable, Doc};
use std::io;

#[derive(clap::Args)]
pub struct Args {
    /// Blueprint JSON, or '-' to read JSON from stdin.
    #[arg(value_name = "JSON", allow_hyphen_values = true)]
    blueprint: String,
    #[command(flatten)]
    write: WriteFlags,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let json = if args.blueprint == "-" {
        io::read_to_string(io::stdin().lock())?
    } else {
        args.blueprint
    };
    let spec: placeable::Blueprint =
        serde_json::from_str(&json).context("parsing placeable blueprint JSON")?;
    let filename = format!("{}.utp", spec.resref.to_ascii_lowercase());
    let doc = Doc::Gff(placeable::build_blueprint(&spec)?);
    write_blueprint(ctx, &args.write, &filename, doc)
}
