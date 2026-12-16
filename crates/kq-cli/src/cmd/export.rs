//! `kq export` — export a resource as `kq-typed-1` JSON, decoded JSON, 2DA CSV, or native bytes.

use std::path::PathBuf;

use anyhow::{bail, Result};
use kq_edit::{to_typed_json, write_to_file};

use crate::edit_target::{load_doc, print_write_report};
use crate::{exit, side, Ctx};

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum ExportFormat {
    Typed,
    Json,
    Csv,
    Native,
}

#[derive(clap::Args)]
pub struct Args {
    /// Resource to export: ResRef, resource file, or `kq-typed-1` JSON.
    #[arg(value_name = "TARGET")]
    target: String,

    /// Export format (default: `typed` lossless `kq-typed-1` JSON).
    #[arg(short = 'f', long, value_enum, default_value = "typed")]
    format: ExportFormat,

    /// Read from this container label or archive path.
    #[arg(long, value_name = "NAME")]
    from: Option<String>,

    /// Write exported output to this file instead of stdout.
    #[arg(short = 'o', long, value_name = "FILE")]
    output: Option<PathBuf>,

    /// Do not back up an existing `-o` target before overwriting.
    #[arg(long)]
    no_backup: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let bytes: Vec<u8> = match args.format {
        ExportFormat::Typed => {
            let loaded = load_doc(ctx, &args.target, args.from.as_deref())?;
            let val = to_typed_json(&loaded.doc);
            if args.output.is_none() {
                if ctx.out.text {
                    println!("{}", serde_json::to_string_pretty(&val)?);
                } else {
                    ctx.out.json_value(&val)?;
                }
                return Ok(exit::OK);
            }
            serde_json::to_vec_pretty(&val)?
        }
        ExportFormat::Json => {
            let loaded = side::load(
                ctx,
                &args.target,
                args.from.as_deref().map(|f| ("--from", f)),
                true,
                None,
            )?;
            if args.output.is_none() {
                if ctx.out.text {
                    println!("{}", serde_json::to_string_pretty(&loaded.value)?);
                } else {
                    ctx.out.json_value(&loaded.value)?;
                }
                return Ok(exit::OK);
            }
            serde_json::to_vec_pretty(&loaded.value)?
        }
        ExportFormat::Csv => {
            let loaded = load_doc(ctx, &args.target, args.from.as_deref())?;
            let csv = kq_edit::csv::to_csv(&loaded.doc)?;
            if args.output.is_none() {
                print!("{csv}");
                return Ok(exit::OK);
            }
            csv.into_bytes()
        }
        ExportFormat::Native => {
            if args.output.is_none() {
                bail!("refusing to write native binary bytes to stdout; pass -o <FILE>");
            }
            let mut loaded = load_doc(ctx, &args.target, args.from.as_deref())?;
            loaded.doc.encode()?
        }
    };

    let out_path = args.output.expect("checked Some above");
    let report = write_to_file(&out_path, &bytes, args.no_backup)?;
    print_write_report(ctx, &report)?;
    Ok(exit::OK)
}
