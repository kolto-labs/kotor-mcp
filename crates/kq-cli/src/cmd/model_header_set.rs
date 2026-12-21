use std::path::PathBuf;

use anyhow::{ensure, Context, Result};
use kq_edit::write_to_file;
use odyssey_formats::mdl::{edit_pc_model_header, ModelHeaderEdit};
use serde_json::json;

use crate::{exit, read::read_named, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// A PC Odyssey binary MDL path or indexed resource name.
    target: String,

    /// Source archive or module for an indexed model.
    #[arg(long)]
    from: Option<String>,

    /// Whether the model receives fog.
    #[arg(long, action = clap::ArgAction::Set, value_name = "BOOL")]
    affected_by_fog: Option<bool>,

    /// Scale used when looking up inherited animations.
    #[arg(long, allow_hyphen_values = true)]
    animation_scale: Option<f32>,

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

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    ensure!(
        args.affected_by_fog.is_some() || args.animation_scale.is_some(),
        "specify --affected-by-fog, --animation-scale, or both"
    );
    ensure!(
        args.output
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("mdl")),
        "model output must have an .mdl extension"
    );
    let (source, mut bytes) = read_named(ctx, &args.target, args.from.as_deref(), "mdl")?;
    edit_pc_model_header(
        &mut bytes,
        ModelHeaderEdit {
            affected_by_fog: args.affected_by_fog,
            animation_scale: args.animation_scale,
        },
    )
    .with_context(|| format!("editing {source}"))?;

    let backup = if args.dry_run {
        None
    } else {
        write_to_file(&args.output, &bytes, args.no_backup)?.backup
    };
    if ctx.out.text {
        let verb = if args.dry_run { "Would write" } else { "Wrote" };
        println!("{verb} updated model header to {}", args.output.display());
        if let Some(backup) = &backup {
            println!("Backup at {}", backup.display());
        }
    } else {
        ctx.out.json_value(&json!({
            "source": source,
            "output": args.output,
            "affected_by_fog": args.affected_by_fog,
            "animation_scale": args.animation_scale,
            "dry_run": args.dry_run,
            "backup": backup,
        }))?;
    }
    Ok(exit::OK)
}
