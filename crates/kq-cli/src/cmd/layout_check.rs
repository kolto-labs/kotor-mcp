mod models;

use crate::{container, exit, read, Ctx};
use anyhow::{bail, ensure, Context, Result};
use kq_format::bwm;
use kq_format::layout::{check, check_walkmeshes, LayoutCheck, LytFile, VisFile, WalkmeshCheck};
use kq_format::ResType;
use odyssey_formats::vis::VisParseDiagnostic;
use serde::Serialize;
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

    /// Check where baked WOK edges lead in the indexed layout.
    #[arg(long, requires = "area")]
    walkmeshes: bool,

    /// Audit indexed LYT model pairs and their direct material dependencies.
    #[arg(long, requires = "area")]
    models: bool,

    /// Recover supported retail layout variants and report source diagnostics.
    #[arg(long)]
    compatible: bool,
}

pub(super) struct LayoutOptions {
    pub(super) walkmeshes: bool,
    pub(super) models: bool,
    pub(super) compatible: bool,
}

#[derive(Serialize)]
struct SourceDiagnostic {
    source: String,
    #[serde(flatten)]
    problem: SourceProblem,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum SourceProblem {
    LytTrailingData {
        line: usize,
    },
    VisMissingCount {
        line: usize,
    },
    VisCountMismatch {
        line: usize,
        declared: usize,
        observed: usize,
    },
}

#[derive(Serialize)]
pub(super) struct Report {
    #[serde(flatten)]
    layout: LayoutCheck,
    #[serde(skip_serializing_if = "Option::is_none")]
    walkmeshes: Option<WalkmeshCheck>,
    #[serde(skip_serializing_if = "Option::is_none")]
    models: Option<Vec<models::ModelCheck>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    source_diagnostics: Vec<SourceDiagnostic>,
}

impl Report {
    pub(super) fn valid(&self) -> bool {
        self.layout.missing == 0
            && self
                .walkmeshes
                .as_ref()
                .is_none_or(|walkmeshes| walkmeshes.invalid_transitions == 0)
            && self
                .models
                .as_ref()
                .is_none_or(|models| models.iter().all(|check| check.problem.is_none()))
    }

    pub(super) fn print(&self) {
        println!(
            "{} room placements, {} missing references",
            self.layout.rooms, self.layout.missing
        );
        for d in &self.layout.diagnostics {
            println!(
                "{} {} refers to missing room {}",
                d.reference, d.owner, d.room
            );
        }
        if let Some(model_checks) = &self.models {
            for check in model_checks {
                check.print();
            }
        }
        for diagnostic in &self.source_diagnostics {
            let source = &diagnostic.source;
            match diagnostic.problem {
                SourceProblem::LytTrailingData { line } => {
                    println!("{source}:{line}: ignored text after donelayout");
                }
                SourceProblem::VisMissingCount { line } => {
                    println!("{source}:{line}: observer count missing");
                }
                SourceProblem::VisCountMismatch {
                    line,
                    declared,
                    observed,
                } => {
                    println!("{source}:{line}: expected {declared} targets, read {observed}");
                }
            }
        }
        if let Some(walkmeshes) = &self.walkmeshes {
            println!(
                "{} WOK transitions, {} invalid, {} without a matching reverse edge",
                walkmeshes.transitions.len(),
                walkmeshes.invalid_transitions,
                walkmeshes.unpaired_transitions
            );
            for &room in &walkmeshes.rooms_without_walkmesh {
                println!("{}: no WOK", walkmeshes.room_order[room]);
            }
            for link in &walkmeshes.transitions {
                if let Some(problem) = link.problem {
                    println!(
                        "{} edge {}: {problem} ({})",
                        walkmeshes.room_order[link.room], link.edge, link.target
                    );
                } else if !link.matching_reverse {
                    println!(
                        "{} edge {} -> {}: no matching reverse edge",
                        walkmeshes.room_order[link.room],
                        link.edge,
                        walkmeshes.room_order[link.target as usize]
                    );
                }
            }
        }
    }
}

#[derive(Serialize)]
pub(super) struct IndexedReport {
    pub(super) lyt_source: String,
    pub(super) vis_source: String,
    #[serde(flatten)]
    pub(super) report: Report,
}

pub(super) fn check_indexed(
    index: &kq_index::Index,
    area: &str,
    module: Option<&str>,
    LayoutOptions {
        walkmeshes,
        models,
        compatible,
    }: LayoutOptions,
) -> Result<IndexedReport> {
    let load = |ext: &str| {
        let kind = ResType::from_extension(ext).expect("registered layout resource type");
        let resource = if walkmeshes && index.kind == kq_index::RootKind::Install {
            container::find_module_dependency(index, module, area, &[kind])
                .with_context(|| format!("no {area}.{ext} in the requested resource scope"))?
        } else if let Some(module) = module {
            container::find_in_module(index, area, Some(kind), module)?
                .with_context(|| format!("no {area}.{ext} in module {module}"))?
        } else {
            index
                .resolve(area, Some(kind))
                .with_context(|| format!("no indexed resource {area}.{ext}"))?
        };
        let source = index.virt_path(resource);
        let bytes = read::read(index, resource).with_context(|| format!("reading {source}"))?;
        Ok::<_, anyhow::Error>((source, bytes))
    };
    let lyt = load("lyt")?;
    let vis = load("vis")?;
    if let Some(module) = module.filter(|_| walkmeshes) {
        ensure!(
            index
                .module_roots()
                .iter()
                .any(|root| root.eq_ignore_ascii_case(module)),
            "module {module} is not indexed"
        );
    }
    let report = check_pair(
        &lyt,
        &vis,
        Some((index, module)),
        LayoutOptions {
            walkmeshes,
            models,
            compatible,
        },
    )?;
    Ok(IndexedReport {
        lyt_source: lyt.0,
        vis_source: vis.0,
        report,
    })
}

fn check_pair(
    (lyt_source, lyt): &(String, Vec<u8>),
    (vis_source, vis): &(String, Vec<u8>),
    indexed: Option<(&kq_index::Index, Option<&str>)>,
    LayoutOptions {
        walkmeshes,
        models,
        compatible,
    }: LayoutOptions,
) -> Result<Report> {
    let (layout, trailing_line) = if compatible {
        LytFile::parse_compatible(lyt)
    } else {
        LytFile::parse(lyt).map(|layout| (layout, None))
    }
    .with_context(|| format!("invalid LYT {lyt_source}"))?;
    let (vis, recovered_counts) = if compatible {
        VisFile::parse_compatible(vis)
    } else {
        VisFile::parse(vis).map(|vis| (vis, Vec::new()))
    }
    .with_context(|| format!("invalid VIS {vis_source}"))?;
    let source_diagnostics = trailing_line
        .into_iter()
        .map(|line| SourceDiagnostic {
            source: lyt_source.clone(),
            problem: SourceProblem::LytTrailingData { line },
        })
        .chain(
            recovered_counts
                .into_iter()
                .map(|diagnostic| SourceDiagnostic {
                    source: vis_source.clone(),
                    problem: match diagnostic {
                        VisParseDiagnostic::MissingCount { line } => {
                            SourceProblem::VisMissingCount { line }
                        }
                        VisParseDiagnostic::CountMismatch {
                            line,
                            declared,
                            observed,
                        } => SourceProblem::VisCountMismatch {
                            line,
                            declared,
                            observed,
                        },
                    },
                }),
        )
        .collect();
    let walkmeshes = indexed
        .filter(|_| walkmeshes)
        .map(|(index, module)| -> Result<_> {
            let kind = ResType::from_extension("wok").expect("registered Odyssey WOK type");
            let walkmeshes = layout
                .rooms
                .iter()
                .map(|room| {
                    container::find_module_dependency(index, module, &room.model, &[kind])
                        .map(|resource| {
                            let label = index.virt_path(resource);
                            let bytes = read::read(index, resource)
                                .with_context(|| format!("reading {label}"))?;
                            let mesh =
                                bwm::read_for_layout_audit(&bytes, std::path::Path::new(&label))
                                    .with_context(|| format!("invalid WOK {label}"))?;
                            ensure!(mesh.walkmesh_type == 1, "{label} is not an area walkmesh");
                            Ok(mesh)
                        })
                        .transpose()
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(check_walkmeshes(&layout, &walkmeshes))
        })
        .transpose()?;
    Ok(Report {
        layout: check(&layout, &vis),
        walkmeshes,
        models: indexed
            .filter(|_| models)
            .map(|(index, module)| models::check(index, module, &layout)),
        source_diagnostics,
    })
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let report = if let Some(area) = args.area {
        check_indexed(
            &ctx.index()?,
            &area.to_ascii_lowercase(),
            args.module.as_deref(),
            LayoutOptions {
                walkmeshes: args.walkmeshes,
                models: args.models,
                compatible: args.compatible,
            },
        )?
        .report
    } else if let (Some(lyt), Some(vis)) = (args.lyt, args.vis) {
        let load = |path: PathBuf| {
            let source = path.display().to_string();
            let bytes = fs::read(&path).with_context(|| source.clone())?;
            Ok::<_, anyhow::Error>((source, bytes))
        };
        check_pair(
            &load(lyt)?,
            &load(vis)?,
            None,
            LayoutOptions {
                walkmeshes: false,
                models: false,
                compatible: args.compatible,
            },
        )?
    } else {
        bail!("specify LYT and VIS paths or --area RESREF");
    };
    if ctx.out.text {
        report.print();
    } else {
        ctx.out.json_value(&report)?;
    }
    Ok(if report.valid() {
        exit::OK
    } else {
        exit::DIFFER
    })
}
