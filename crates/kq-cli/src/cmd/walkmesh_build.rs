use std::fs::File;
use std::io::{stdin, BufReader, Read};
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use kq_edit::{
    walkmesh::{DoorWalkmeshState, ObjectWalkmeshSource, WalkmeshSource},
    write_to_file,
};

use crate::{edit_target::print_write_report, exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Walkmesh source JSON, ASCII, Wavefront OBJ, glTF 2.0 JSON, or binary GLB v2 file (`-` reads stdin).
    #[arg(value_name = "FILE")]
    file: String,

    /// ASCII supports area WOK, placeable PWK, and combined MDLOps DWK input; OBJ, glTF, and GLB support WOK, DWK, and PWK.
    #[arg(long, value_enum, default_value = "json")]
    input_format: InputFormat,

    /// State from combined MDLOps ASCII. Required for ASCII DWK output.
    #[arg(long)]
    door_state: Option<DoorWalkmeshState>,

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
    Obj,
    Gltf,
    Glb,
}

fn read_bytes(file: &str) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    if file == "-" {
        stdin().lock().read_to_end(&mut bytes)?;
    } else {
        bytes = std::fs::read(file).with_context(|| format!("reading {file}"))?;
    }
    Ok(bytes)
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
    let extension = extension.to_ascii_lowercase();
    if args.door_state.is_some() && (extension != "dwk" || args.input_format != InputFormat::Ascii)
    {
        bail!("--door-state applies only to ASCII DWK output");
    }
    let (bytes, vertices, triangles) = match extension.as_str() {
        "wok" => {
            let source = match args.input_format {
                InputFormat::Json => read_source(&args.file)?,
                InputFormat::Ascii => WalkmeshSource::from_ascii(&read_ascii(&args.file)?)
                    .with_context(|| format!("parsing ASCII WOK from {}", args.file))?,
                InputFormat::Obj => {
                    kq_edit::obj_import::walkmesh_from_obj(&read_ascii(&args.file)?)
                        .with_context(|| format!("parsing OBJ WOK from {}", args.file))?
                }
                InputFormat::Gltf => {
                    kq_edit::gltf_import::parse_gltf_to_walkmesh(&read_bytes(&args.file)?)
                        .with_context(|| format!("parsing glTF WOK from {}", args.file))?
                }
                InputFormat::Glb => {
                    kq_edit::gltf_import::parse_glb_to_walkmesh(&read_bytes(&args.file)?)
                        .with_context(|| format!("parsing GLB WOK from {}", args.file))?
                }
            };
            (
                source.encode()?,
                source.vertices.len(),
                source.triangles.len(),
            )
        }
        "dwk" | "pwk" => {
            let source = match args.input_format {
                InputFormat::Json => read_source(&args.file)?,
                InputFormat::Ascii if extension == "dwk" => {
                    let state = args
                        .door_state
                        .context("ASCII DWK output requires --door-state")?;
                    ObjectWalkmeshSource::from_door_ascii(&read_ascii(&args.file)?, state)
                        .with_context(|| format!("parsing ASCII DWK from {}", args.file))?
                }
                InputFormat::Ascii => {
                    ObjectWalkmeshSource::from_placeable_ascii(&read_ascii(&args.file)?)
                        .with_context(|| format!("parsing ASCII PWK from {}", args.file))?
                }
                InputFormat::Obj => {
                    kq_edit::obj_import::object_walkmesh_from_obj(&read_ascii(&args.file)?)
                        .with_context(|| format!("parsing OBJ {extension} from {}", args.file))?
                }
                InputFormat::Gltf => {
                    kq_edit::gltf_import::parse_gltf_to_object_walkmesh(&read_bytes(&args.file)?)
                        .with_context(|| format!("parsing glTF {extension} from {}", args.file))?
                }
                InputFormat::Glb => {
                    kq_edit::gltf_import::parse_glb_to_object_walkmesh(&read_bytes(&args.file)?)
                        .with_context(|| format!("parsing GLB {extension} from {}", args.file))?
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
