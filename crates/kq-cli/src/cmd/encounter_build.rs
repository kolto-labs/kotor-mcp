use anyhow::{Context, Result};
use kq_edit::{encounter, Doc};
use std::io;

use crate::edit_target::{write_blueprint, WriteFlags};
use crate::Ctx;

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
    let spec: encounter::Blueprint =
        serde_json::from_str(&json).context("parsing encounter blueprint JSON")?;
    let filename = format!("{}.ute", spec.resref.to_ascii_lowercase());
    let doc = Doc::Gff(encounter::build_blueprint(&spec)?);
    write_blueprint(ctx, &args.write, &filename, doc)
}
