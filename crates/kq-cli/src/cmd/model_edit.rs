use std::path::PathBuf;

use anyhow::{ensure, Context, Result};
use kq_edit::write_to_file;
use odyssey_formats::mdl::{
    edit_pc_model_header, replace_pc_model_material, MaterialSlot, ModelHeaderEdit,
};
use serde::Serialize;
use serde_json::json;

use crate::{exit, read::read_named, Ctx};

#[derive(clap::Args)]
struct ModelTarget {
    /// A PC Odyssey binary MDL path or indexed resource name.
    target: String,

    /// Source archive or module for an indexed model.
    #[arg(long)]
    from: Option<String>,

    /// Destination MDL path.
    #[arg(short = 'o', long)]
    output: PathBuf,

    /// Validate the change without writing.
    #[arg(long)]
    dry_run: bool,

    /// Skip backing up an existing destination.
    #[arg(long)]
    no_backup: bool,
}

impl ModelTarget {
    fn read(&self, ctx: &Ctx) -> Result<(String, Vec<u8>)> {
        ensure!(
            self.output
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("mdl")),
            "model output must have an .mdl extension"
        );
        read_named(ctx, &self.target, self.from.as_deref(), "mdl")
    }

    fn write(
        &self,
        ctx: &Ctx,
        source: &str,
        bytes: &[u8],
        description: &str,
        changes: impl Serialize,
    ) -> Result<i32> {
        let backup = if self.dry_run {
            None
        } else {
            write_to_file(&self.output, bytes, self.no_backup)?.backup
        };
        if ctx.out.text {
            let verb = if self.dry_run { "Would write" } else { "Wrote" };
            println!("{verb} {description} to {}", self.output.display());
            if let Some(backup) = &backup {
                println!("Backup at {}", backup.display());
            }
        } else {
            ctx.out.json_value(&ModelWriteReport {
                source,
                output: &self.output,
                dry_run: self.dry_run,
                backup,
                changes,
            })?;
        }
        Ok(exit::OK)
    }
}

#[derive(Serialize)]
struct ModelWriteReport<'a, T> {
    source: &'a str,
    output: &'a std::path::Path,
    dry_run: bool,
    backup: Option<PathBuf>,
    #[serde(flatten)]
    changes: T,
}

#[derive(clap::Args)]
pub struct HeaderArgs {
    #[command(flatten)]
    model: ModelTarget,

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
    let (source, mut bytes) = args.model.read(ctx)?;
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
    model: ModelTarget,

    /// Existing texture ResRef to match, ignoring case.
    old: String,

    /// Replacement texture ResRef.
    new: String,

    /// Material field to update on each matching mesh.
    #[arg(long)]
    slot: Slot,
}

pub fn material(ctx: &Ctx, args: MaterialArgs) -> Result<i32> {
    let (source, mut bytes) = args.model.read(ctx)?;
    let slot = match args.slot {
        Slot::Diffuse => MaterialSlot::Diffuse,
        Slot::Lightmap => MaterialSlot::Lightmap,
    };
    let replacements = replace_pc_model_material(&mut bytes, slot, &args.old, &args.new)
        .with_context(|| format!("editing {source}"))?;
    args.model.write(
        ctx,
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
