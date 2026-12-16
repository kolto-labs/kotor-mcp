use crate::{exit, Ctx};
use anyhow::{Context, Result};
use kq_format::layout::{check, LytFile, VisFile};
use std::{fs, path::PathBuf};

#[derive(clap::Args)]
pub struct Args {
    /// Room placement file.
    lyt: PathBuf,
    /// Room visibility file.
    vis: PathBuf,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let layout =
        LytFile::parse(&fs::read(&args.lyt).with_context(|| args.lyt.display().to_string())?)
            .with_context(|| format!("invalid LYT {}", args.lyt.display()))?;
    let vis = VisFile::parse(&fs::read(&args.vis).with_context(|| args.vis.display().to_string())?)
        .with_context(|| format!("invalid VIS {}", args.vis.display()))?;
    let report = check(&layout, &vis);
    if ctx.out.text {
        println!(
            "{} room placements, {} missing references",
            report.rooms, report.missing
        );
        for d in &report.diagnostics {
            println!(
                "{} {} refers to missing room {}",
                d.reference, d.owner, d.room
            );
        }
    } else {
        ctx.out.json_value(&report)?;
    }
    Ok(if report.missing == 0 {
        exit::OK
    } else {
        exit::DIFFER
    })
}
