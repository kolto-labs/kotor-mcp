use crate::{exit, Ctx};
use anyhow::Result;
use std::path::PathBuf;

#[derive(clap::Args)]
pub struct Args {
    /// Input tree with one directory per BIF, containing resref.ext files.
    #[arg(long, value_name = "DIR")]
    input: PathBuf,
    /// New output directory in an existing parent, outside the input tree.
    #[arg(long, value_name = "DIR")]
    output: PathBuf,
    /// Validate input and report encoded sizes without creating files.
    #[arg(long)]
    dry_run: bool,
    /// Accepted for compatibility. The destination must be new.
    #[arg(long)]
    no_backup: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let report = kq_edit::key_pack::key_pack(&args.input, &args.output, args.dry_run)?;
    if ctx.out.text {
        println!(
            "{} {} (chitin.key, {} bytes)",
            if report.dry_run {
                "Previewing"
            } else {
                "Created"
            },
            report.output.display(),
            report.key_bytes
        );
        for archive in &report.archives {
            println!(
                "{} ({} resources, {} bytes)",
                archive.path, archive.resources, archive.bytes
            );
        }
    } else {
        ctx.out.json_value(&report)?;
    }
    Ok(exit::OK)
}
