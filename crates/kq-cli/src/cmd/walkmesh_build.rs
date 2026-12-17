use std::fs::File;
use std::io::{stdin, BufReader, Read};
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use kq_edit::{
    walkmesh::{ObjectWalkmeshSource, WalkmeshSource},
    write_to_file,
};

use crate::{edit_target::print_write_report, exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Walkmesh source JSON or ASCII file (`-` reads stdin).
    #[arg(value_name = "FILE")]
    file: String,

    /// ASCII is supported for area WOK or placeable PWK output.
    #[arg(long, value_enum, default_value = "json")]
    input_format: InputFormat,

    /// Output area, door, or placeable walkmesh path (.wok, .dwk, or .pwk).
    #[arg(short = 'o', long, value_name = "MESH")]
    output: PathBuf,

    /// Validate and report the encoded size without writing.
    #[arg(long)]
    dry_run: bool,

    /// Do not create a backup copy before overwriting an existing walkmesh.
    #[arg(long)]
    no_backup: bool,
}

#[derive(Clone, Copy, clap::ValueEnum, PartialEq, Eq)]
enum InputFormat {
    Json,
    Ascii,
}

fn read_ascii(file: &str) -> Result<String> {
    let mut text = String::new();
    if file == "-" {
        stdin().lock().read_to_string(&mut text)?;
    } else {
        text = std::fs::read_to_string(file).with_context(|| format!("reading {file}"))?;
    }
    Ok(text)
}

fn read_source<T: serde::de::DeserializeOwned>(file: &str) -> Result<T> {
    if file == "-" {
        serde_json::from_reader(stdin().lock()).context("parsing walkmesh JSON from stdin")
    } else {
        let input = File::open(file).with_context(|| format!("cannot read {file}"))?;
        serde_json::from_reader(BufReader::new(input))
            .with_context(|| format!("parsing walkmesh JSON from {file}"))
    }
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let extension = args
        .output
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default();
    let (bytes, vertices, triangles) = match extension.to_ascii_lowercase().as_str() {
        "wok" => {
            let source = match args.input_format {
                InputFormat::Json => read_source(&args.file)?,
                InputFormat::Ascii => WalkmeshSource::from_ascii(&read_ascii(&args.file)?)
                    .with_context(|| format!("parsing ASCII WOK from {}", args.file))?,
            };
            (
                source.encode()?,
                source.vertices.len(),
                source.triangles.len(),
            )
        }
        "dwk" if args.input_format == InputFormat::Ascii => {
            bail!("ASCII walkmesh input requires .wok or .pwk output");
        }
        "dwk" | "pwk" => {
            let source = match args.input_format {
                InputFormat::Json => read_source(&args.file)?,
                InputFormat::Ascii => {
                    ObjectWalkmeshSource::from_placeable_ascii(&read_ascii(&args.file)?)
                        .with_context(|| format!("parsing ASCII PWK from {}", args.file))?
                }
            };
            (
                source.encode()?,
                source.vertices.len(),
                source.triangles.len(),
            )
        }
        _ => bail!("walkmesh output must have a .wok, .dwk, or .pwk extension"),
    };
    if args.dry_run {
        if ctx.out.text {
            println!(
                "dry-run: would write {vertices} vertices and {triangles} triangles to {} ({} bytes)",
                args.output.display(),
                bytes.len()
            );
        } else {
            ctx.out.json_value(&serde_json::json!({
                "dry_run": true,
                "output": args.output,
                "vertices": vertices,
                "triangles": triangles,
                "bytes": bytes.len()
            }))?;
        }
    } else {
        let report = write_to_file(&args.output, &bytes, args.no_backup)?;
        print_write_report(ctx, &report)?;
    }
    Ok(exit::OK)
}
