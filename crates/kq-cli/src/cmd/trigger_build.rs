use crate::edit_target::{commit_doc_write, TargetOrigin, WriteFlags};
use crate::{exit, resolve, Ctx};
use anyhow::{bail, Context, Result};
use kq_edit::{trigger, Doc};
use std::io;

#[derive(clap::Args)]
pub struct Args {
    /// Blueprint JSON (set transition=true for a module transition), or '-' to read JSON from stdin.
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
    let spec: trigger::Blueprint =
        serde_json::from_str(&json).context("parsing trigger blueprint JSON")?;
    let filename = format!("{}.utt", spec.resref.to_ascii_lowercase());
    let mut doc = Doc::Gff(trigger::build_blueprint(&spec)?);
    let install_root = match resolve::resolve_target(ctx.install.as_ref()) {
        Ok(resolve::Target::Install(root)) => Some(root),
        _ => None,
    };
    if install_root.is_none() && args.write.output.is_none() && !args.write.dry_run {
        bail!("no install resolved for `{filename}`; pass -o <FILE> or --install <ROOT>");
    }
    commit_doc_write(
        ctx,
        &mut doc,
        &serde_json::json!({}),
        &filename,
        &TargetOrigin::Indexed { install_root },
        &args.write,
        &filename,
    )?;
    Ok(exit::OK)
}
