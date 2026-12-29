use crate::{exit, Ctx};
use anyhow::{Context, Result};
use kq_edit::model_build::{
    model_build, model_build_ascii_with_statistics, model_build_document_with_options,
    ModelBuildSources, ModelDocumentOptions, ModelMeshSources, StaticMesh,
};
use kq_index::Game;
use odyssey_formats::mdl::ModelBytes;
use std::{fs, path::PathBuf};

#[derive(clap::Args)]
pub struct Args {
    /// PC Odyssey edition.
    #[arg(long, value_parser = ["k1", "k2"])]
    game: String,
    /// Path to the JSON or ASCII input.
    #[arg(long, value_name = "FILE")]
    input: PathBuf,
    /// Use json for a single mesh, ascii for Odyssey source, model-json for a decoded MDL, obj for Wavefront OBJ, gltf for glTF 2.0 JSON, or glb for binary GLB v2.
    #[arg(long, value_enum, default_value = "json")]
    input_format: InputFormat,
    /// PC binary parent named by the ASCII or model-json input.
    #[arg(long, value_name = "FILE")]
    supermodel: Option<PathBuf>,
    /// Original PC MDL that supplies metadata for unchanged controllers.
    #[arg(long, value_name = "FILE")]
    controller_metadata_from: Option<PathBuf>,
    /// Standalone original PC MDL that supplies node IDs and name order.
    #[arg(long, value_name = "FILE")]
    node_numbering_from: Option<PathBuf>,
    /// Original PC MDL with companion MDX whose physical layout receives controller edits.
    #[arg(long, value_name = "FILE", conflicts_with_all = ["controller_metadata_from", "node_numbering_from"])]
    controller_layout_from: Option<PathBuf>,
    /// Original PC pair that supplies MDX offsets and padding. Model JSON uses its stored vertex rows.
    #[arg(long, value_name = "FILE")]
    mdx_layout_from: Option<PathBuf>,
    /// Original PC MDL that supplies face planes and neighbors for unchanged geometry.
    #[arg(long, value_name = "FILE")]
    face_metadata_from: Option<PathBuf>,
    /// New directory for the MDL and MDX, under an existing parent.
    #[arg(long, value_name = "DIR")]
    output: PathBuf,
    /// Keep the bounds and radii from a decoded model JSON document.
    #[arg(long)]
    preserve_bounds: bool,
    /// Keep each decoded mesh's stored centroid and surface area.
    #[arg(long)]
    preserve_mesh_statistics: bool,
    /// Keep explicit ASCII bounds, radii, mesh centroids, and surface areas.
    #[arg(long)]
    preserve_ascii_statistics: bool,
    /// Encode and report both resources without publishing them.
    #[arg(long)]
    dry_run: bool,
    /// Accepted for compatibility with MCP write tools.
    #[arg(long)]
    no_backup: bool,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum InputFormat {
    Json,
    Ascii,
    ModelJson,
    Obj,
    Gltf,
    Glb,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let game = Game::parse(&args.game).context("unknown game edition")?;
    let bytes =
        fs::read(&args.input).with_context(|| format!("opening {}", args.input.display()))?;
    anyhow::ensure!(
        !args.preserve_bounds || matches!(args.input_format, InputFormat::ModelJson),
        "--preserve-bounds requires model-json input"
    );
    anyhow::ensure!(
        !args.preserve_ascii_statistics || matches!(args.input_format, InputFormat::Ascii),
        "--preserve-ascii-statistics requires ascii input"
    );
    anyhow::ensure!(
        !args.preserve_mesh_statistics || matches!(args.input_format, InputFormat::ModelJson),
        "--preserve-mesh-statistics requires model-json input"
    );
    if matches!(
        args.input_format,
        InputFormat::Json | InputFormat::Obj | InputFormat::Gltf | InputFormat::Glb
    ) {
        anyhow::ensure!(
            args.supermodel.is_none(),
            "--supermodel requires ascii or model-json input"
        );
        anyhow::ensure!(
            args.controller_metadata_from.is_none(),
            "--controller-metadata-from requires ascii or model-json input"
        );
        anyhow::ensure!(
            args.node_numbering_from.is_none(),
            "--node-numbering-from requires ascii or model-json input"
        );
        anyhow::ensure!(
            args.controller_layout_from.is_none(),
            "--controller-layout-from requires ascii or model-json input"
        );
        anyhow::ensure!(
            args.mdx_layout_from.is_none(),
            "--mdx-layout-from requires ascii or model-json input"
        );
        anyhow::ensure!(
            args.face_metadata_from.is_none(),
            "--face-metadata-from requires ascii or model-json input"
        );
    }
    let read_binary = |path: Option<&PathBuf>| {
        path.map(|path| fs::read(path).with_context(|| format!("opening {}", path.display())))
            .transpose()
    };
    let parent = read_binary(args.supermodel.as_ref())?;
    let metadata = read_binary(args.controller_metadata_from.as_ref())?;
    let shared_source = args.node_numbering_from == args.controller_metadata_from;
    let numbering = if shared_source {
        None
    } else {
        read_binary(args.node_numbering_from.as_ref())?
    };
    let read_pair = |path: Option<&PathBuf>| {
        path.map(|path| -> Result<_> {
            let mdx = path.with_extension("mdx");
            Ok(ModelBytes {
                mdl: fs::read(path)
                    .with_context(|| format!("opening original MDL {}", path.display()))?,
                mdx: fs::read(&mdx)
                    .with_context(|| format!("opening original MDX {}", mdx.display()))?,
            })
        })
        .transpose()
    };
    let layout = read_pair(args.controller_layout_from.as_ref())?;
    let mdx_layout = read_pair(args.mdx_layout_from.as_ref())?;
    let face_metadata = read_binary(args.face_metadata_from.as_ref())?;
    let meshes = ModelMeshSources {
        mdx_layout: mdx_layout.as_ref(),
        face_metadata: face_metadata.as_deref(),
    };
    let sources = ModelBuildSources {
        controller_layout: layout.as_ref(),
        supermodel: parent.as_deref(),
        controller_metadata: metadata.as_deref(),
        node_numbering: if shared_source {
            metadata.as_deref()
        } else {
            numbering.as_deref()
        },
    };
    let report = match args.input_format {
        InputFormat::Json => {
            let mesh: StaticMesh = serde_json::from_slice(&bytes)
                .with_context(|| format!("reading mesh JSON from {}", args.input.display()))?;
            model_build(game, &mesh, &args.output, args.dry_run)?
        }
        InputFormat::Obj => {
            let fallback = args
                .input
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("mesh");
            let text = std::str::from_utf8(&bytes)
                .with_context(|| format!("decoding OBJ UTF-8 from {}", args.input.display()))?;
            let mesh = kq_edit::obj_import::static_mesh_from_obj(text, fallback)
                .with_context(|| format!("parsing Wavefront OBJ from {}", args.input.display()))?;
            model_build(game, &mesh, &args.output, args.dry_run)?
        }
        InputFormat::Gltf => {
            let fallback = args
                .input
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("mesh");
            let mesh = kq_edit::gltf_import::parse_gltf_to_static_mesh(&bytes, fallback)
                .with_context(|| format!("parsing glTF 2.0 from {}", args.input.display()))?;
            model_build(game, &mesh, &args.output, args.dry_run)?
        }
        InputFormat::Glb => {
            let fallback = args
                .input
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("mesh");
            let mesh = kq_edit::gltf_import::parse_glb_to_static_mesh(&bytes, fallback)
                .with_context(|| format!("parsing GLB v2 from {}", args.input.display()))?;
            model_build(game, &mesh, &args.output, args.dry_run)?
        }
        InputFormat::Ascii => model_build_ascii_with_statistics(
            game,
            std::str::from_utf8(&bytes)?,
            sources,
            &args.output,
            args.dry_run,
            meshes,
            args.preserve_ascii_statistics,
        )
        .with_context(|| format!("compiling ASCII MDL from {}", args.input.display()))?,
        InputFormat::ModelJson => {
            let value: serde_json::Value = serde_json::from_slice(&bytes)
                .with_context(|| format!("reading model JSON from {}", args.input.display()))?;
            let model_value = match value {
                serde_json::Value::Object(mut fields) if fields.contains_key("content") => {
                    fields.remove("content").unwrap()
                }
                bare => bare,
            };
            if args.preserve_bounds {
                anyhow::ensure!(
                    ["bmin", "bmax", "radius"]
                        .iter()
                        .all(|key| model_value.get(key).is_some()),
                    "--preserve-bounds requires bmin, bmax and radius in the model JSON"
                );
            }
            let model: kq_format::mdl::Model =
                serde_json::from_value(model_value).with_context(|| {
                    format!("reading decoded MDL document from {}", args.input.display())
                })?;
            model_build_document_with_options(
                game,
                &model,
                sources,
                &args.output,
                args.dry_run,
                ModelDocumentOptions {
                    preserve_bounds: args.preserve_bounds,
                    preserve_mesh_statistics: args.preserve_mesh_statistics,
                    meshes,
                },
            )
            .with_context(|| format!("compiling model JSON from {}", args.input.display()))?
        }
    };
    if ctx.out.text {
        println!(
            "{} {} ({} bytes) and {} ({} bytes) in {}",
            if args.dry_run {
                "Previewing"
            } else {
                "Created"
            },
            report.mdl,
            report.mdl_bytes,
            report.mdx,
            report.mdx_bytes,
            report.output.display()
        );
    } else {
        ctx.out.json_value(&report)?;
    }
    Ok(exit::OK)
}
