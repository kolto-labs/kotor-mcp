use anyhow::{ensure, Context, Result};
use odyssey_formats::mdl::{
    edit_pc_model_header, replace_pc_model_material, MaterialSlot, ModelHeaderEdit,
};
use serde::Serialize;
use serde_json::json;

use super::native_edit::{NativeEdit, NativeKind};
use crate::Ctx;

const MODEL: NativeKind = NativeKind {
    extension: "mdl",
    label: "model",
};

#[derive(clap::Args)]
pub struct HeaderArgs {
    #[command(flatten)]
    model: NativeEdit,

    /// Whether the model receives fog.
    #[arg(long, action = clap::ArgAction::Set, value_name = "BOOL")]
    affected_by_fog: Option<bool>,

    /// Scale used when looking up inherited animations.
    #[arg(long, allow_hyphen_values = true)]
    animation_scale: Option<f32>,
}

pub fn header(ctx: &Ctx, args: HeaderArgs) -> Result<i32> {
    ensure!(
        args.affected_by_fog.is_some() || args.animation_scale.is_some(),
        "specify --affected-by-fog, --animation-scale, or both"
    );
    let (source, mut bytes) = args.model.read(ctx, MODEL)?;
    edit_pc_model_header(
        &mut bytes,
        ModelHeaderEdit {
            affected_by_fog: args.affected_by_fog,
            animation_scale: args.animation_scale,
        },
    )
    .with_context(|| format!("editing {source}"))?;
    args.model.write(
        ctx,
        MODEL,
        &source,
        &bytes,
        "updated model header",
        json!({
                "affected_by_fog": args.affected_by_fog,
                "animation_scale": args.animation_scale,
        }),
    )
}

#[derive(Clone, Copy, clap::ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
enum Slot {
    Diffuse,
    Lightmap,
}

#[derive(clap::Args)]
pub struct MaterialArgs {
    #[command(flatten)]
    model: NativeEdit,

    /// Existing texture ResRef to match, ignoring case.
    old: String,

    /// Replacement texture ResRef.
    new: String,

    /// Material field to update on each matching mesh.
    #[arg(long)]
    slot: Slot,
}

pub fn material(ctx: &Ctx, args: MaterialArgs) -> Result<i32> {
    let (source, mut bytes) = args.model.read(ctx, MODEL)?;
    let slot = match args.slot {
        Slot::Diffuse => MaterialSlot::Diffuse,
        Slot::Lightmap => MaterialSlot::Lightmap,
    };
    let replacements = replace_pc_model_material(&mut bytes, slot, &args.old, &args.new)
        .with_context(|| format!("editing {source}"))?;
    args.model.write(
        ctx,
        MODEL,
        &source,
        &bytes,
        &format!("model with {replacements} material replacement(s)"),
        json!({
            "slot": args.slot,
            "old": args.old,
            "new": args.new,
            "replacements": replacements,
        }),
    )
}
