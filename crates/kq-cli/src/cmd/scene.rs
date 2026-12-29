//! `kq scene` — list, transform, and remove placed Odyssey area GIT entities.

use anyhow::{bail, Context, Result};
use kq_edit::scene::{list_entities, remove_entity, transform_entity, EntityKind, TransformSpec};
use kq_edit::{to_typed_json, Doc};
use serde_json::json;

use crate::edit_target::{commit_doc_write, load_doc, WriteFlags};
use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    #[command(subcommand)]
    action: Action,
}

#[derive(clap::Subcommand)]
enum Action {
    /// List placed entities in an area GIT.
    List(ListArgs),
    /// Move or rotate an existing placed entity in an area GIT.
    Transform(TransformArgs),
    /// Remove a placed entity from an area GIT by kind and index.
    Remove(RemoveArgs),
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum KindArg {
    Creature,
    Door,
    Placeable,
    Waypoint,
    Trigger,
    Sound,
    Store,
    Encounter,
    Camera,
}

impl From<KindArg> for EntityKind {
    fn from(value: KindArg) -> Self {
        match value {
            KindArg::Creature => Self::Creature,
            KindArg::Door => Self::Door,
            KindArg::Placeable => Self::Placeable,
            KindArg::Waypoint => Self::Waypoint,
            KindArg::Trigger => Self::Trigger,
            KindArg::Sound => Self::Sound,
            KindArg::Store => Self::Store,
            KindArg::Encounter => Self::Encounter,
            KindArg::Camera => Self::Camera,
        }
    }
}

#[derive(clap::Args)]
struct ListArgs {
    /// Area GIT resource name, binary file, or kq-typed-1 JSON.
    target: String,
    /// Read the GIT from this archive or module container.
    #[arg(long)]
    from: Option<String>,
    /// Filter to one entity category.
    #[arg(long, value_enum)]
    kind: Option<KindArg>,
}

#[derive(clap::Args)]
struct TransformArgs {
    /// Area GIT resource name, binary file, or kq-typed-1 JSON.
    target: String,
    /// Entity category to modify.
    #[arg(long, value_enum)]
    kind: KindArg,
    /// Zero-based index inside that entity list.
    #[arg(long)]
    index: usize,
    /// Absolute XYZ position as `X,Y,Z`.
    #[arg(
        long,
        value_name = "X,Y,Z",
        allow_hyphen_values = true,
        conflicts_with = "translate"
    )]
    position: Option<String>,
    /// Relative XYZ offset as `DX,DY,DZ`.
    #[arg(
        long,
        value_name = "DX,DY,DZ",
        allow_hyphen_values = true,
        conflicts_with = "position"
    )]
    translate: Option<String>,
    /// Facing angle in radians (door, placeable, creature, waypoint, store).
    #[arg(long, value_name = "RAD", allow_hyphen_values = true)]
    bearing: Option<f32>,
    /// Quaternion orientation as `X,Y,Z,W` (camera only).
    #[arg(long, value_name = "X,Y,Z,W", allow_hyphen_values = true)]
    orientation: Option<String>,
    /// Read the original GIT from this archive or module container.
    #[arg(long)]
    from: Option<String>,
    #[command(flatten)]
    write: WriteFlags,
}

#[derive(clap::Args)]
struct RemoveArgs {
    /// Area GIT resource name, binary file, or kq-typed-1 JSON.
    target: String,
    /// Entity category to remove from.
    #[arg(long, value_enum)]
    kind: KindArg,
    /// Zero-based index inside that entity list.
    #[arg(long)]
    index: usize,
    /// Read the original GIT from this archive or module container.
    #[arg(long)]
    from: Option<String>,
    #[command(flatten)]
    write: WriteFlags,
}

fn parse_vec3(raw: &str, name: &str) -> Result<[f32; 3]> {
    let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
    if parts.len() != 3 {
        bail!("--{name} requires three comma-separated numbers (got `{raw}`)");
    }
    Ok([
        parts[0]
            .parse::<f32>()
            .with_context(|| format!("parsing --{name} X"))?,
        parts[1]
            .parse::<f32>()
            .with_context(|| format!("parsing --{name} Y"))?,
        parts[2]
            .parse::<f32>()
            .with_context(|| format!("parsing --{name} Z"))?,
    ])
}

fn parse_vec4(raw: &str, name: &str) -> Result<[f32; 4]> {
    let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
    if parts.len() != 4 {
        bail!("--{name} requires four comma-separated numbers (got `{raw}`)");
    }
    Ok([
        parts[0]
            .parse::<f32>()
            .with_context(|| format!("parsing --{name} X"))?,
        parts[1]
            .parse::<f32>()
            .with_context(|| format!("parsing --{name} Y"))?,
        parts[2]
            .parse::<f32>()
            .with_context(|| format!("parsing --{name} Z"))?,
        parts[3]
            .parse::<f32>()
            .with_context(|| format!("parsing --{name} W"))?,
    ])
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    match args.action {
        Action::List(args) => {
            let loaded = load_doc(ctx, &args.target, args.from.as_deref())?;
            let Doc::Gff(file) = &loaded.doc else {
                bail!("scene listing requires an area GIT");
            };
            let entities = list_entities(file, args.kind.map(Into::into))?;
            if ctx.out.text {
                for entity in &entities {
                    let id = entity
                        .tag
                        .as_deref()
                        .or(entity.resref.as_deref())
                        .map(str::to_string)
                        .or_else(|| entity.camera_id.map(|c| format!("camera:{c}")))
                        .unwrap_or_else(|| "-".into());
                    let pos = entity
                        .position
                        .map(|[x, y, z]| format!("({x}, {y}, {z})"))
                        .unwrap_or_else(|| "(-)".into());
                    println!("{:?}[{}] {id} {pos}", entity.kind, entity.index);
                }
            } else {
                ctx.out.json_value(&json!({
                    "source": loaded.label,
                    "count": entities.len(),
                    "entities": entities,
                }))?;
            }
            Ok(exit::OK)
        }
        Action::Transform(args) => {
            let spec = TransformSpec {
                position: args
                    .position
                    .as_deref()
                    .map(|raw| parse_vec3(raw, "position"))
                    .transpose()?,
                translate: args
                    .translate
                    .as_deref()
                    .map(|raw| parse_vec3(raw, "translate"))
                    .transpose()?,
                bearing: args.bearing,
                orientation: args
                    .orientation
                    .as_deref()
                    .map(|raw| parse_vec4(raw, "orientation"))
                    .transpose()?,
            };
            let mut loaded = load_doc(ctx, &args.target, args.from.as_deref())?;
            let before = to_typed_json(&loaded.doc);
            let Doc::Gff(file) = &mut loaded.doc else {
                bail!("scene transform requires an area GIT");
            };
            transform_entity(file, args.kind.into(), args.index, &spec)?;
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
        Action::Remove(args) => {
            let mut loaded = load_doc(ctx, &args.target, args.from.as_deref())?;
            let before = to_typed_json(&loaded.doc);
            let Doc::Gff(file) = &mut loaded.doc else {
                bail!("scene remove requires an area GIT");
            };
            remove_entity(file, args.kind.into(), args.index)?;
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
    }
}
