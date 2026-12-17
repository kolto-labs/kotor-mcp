use crate::{container, exit, read, Ctx};
use anyhow::{bail, Context, Result};
use kq_format::layout::{check, LytFile, VisFile};
use kq_format::ResType;
use std::{fs, path::PathBuf};

#[derive(clap::Args)]
pub struct Args {
    /// Room placement file.
    #[arg(required_unless_present = "area", requires = "vis")]
    lyt: Option<PathBuf>,

    /// Room visibility file.
    #[arg(required_unless_present = "area", requires = "lyt")]
    vis: Option<PathBuf>,

    /// Read the LYT and VIS with this ResRef from an indexed installation.
    #[arg(long, conflicts_with_all = ["lyt", "vis"])]
    area: Option<String>,

    /// Limit indexed lookup to this module's resources.
    #[arg(long, requires = "area")]
    module: Option<String>,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let ((lyt_source, lyt), (vis_source, vis)) = if let Some(area) = args.area {
        let index = ctx.index()?;
        let area = area.to_ascii_lowercase();
        let load = |ext: &str| {
            let kind = ResType::from_extension(ext).expect("registered layout resource type");
            let resource = if let Some(module) = &args.module {
                container::find_in_module(&index, &area, Some(kind), module)?
                    .with_context(|| format!("no {area}.{ext} in module {module}"))?
            } else {
                index
                    .resolve(&area, Some(kind))
                    .with_context(|| format!("no indexed resource {area}.{ext}"))?
            };
            Ok::<_, anyhow::Error>((index.virt_path(resource), read::read(&index, resource)?))
        };
        (load("lyt")?, load("vis")?)
    } else if let (Some(lyt), Some(vis)) = (args.lyt, args.vis) {
        let load = |path: PathBuf| {
            let source = path.display().to_string();
            let bytes = fs::read(&path).with_context(|| source.clone())?;
            Ok::<_, anyhow::Error>((source, bytes))
        };
        (load(lyt)?, load(vis)?)
    } else {
        bail!("specify LYT and VIS paths or --area RESREF");
    };

    let layout = LytFile::parse(&lyt).with_context(|| format!("invalid LYT {lyt_source}"))?;
    let vis = VisFile::parse(&vis).with_context(|| format!("invalid VIS {vis_source}"))?;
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
