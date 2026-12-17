use anyhow::{bail, Context, Result};
use kq_format::{ifo, ResType};
use kq_index::{Resource, RootKind};
use odyssey_formats::gff::{GffFile, GffParseOptions};
use serde::Serialize;

use crate::{container, exit, read, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Module root in the installation. Omit for a standalone capsule.
    module: Option<String>,
    /// Check every declared area, including the entry area's membership in the IFO list.
    #[arg(long)]
    all_areas: bool,
}

#[derive(Serialize)]
struct ResourceCheck {
    resource: String,
    source: Option<String>,
    problem: Option<String>,
}

#[derive(Serialize)]
struct Report {
    module: String,
    entry_area: Option<String>,
    valid: bool,
    resources: Vec<ResourceCheck>,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let index = ctx.index()?;
    let module = match (&index.kind, &args.module) {
        (RootKind::Install, Some(module)) => module.clone(),
        (RootKind::Capsule, None) => index.root.display().to_string(),
        (RootKind::Install, None) => bail!("specify a module root, such as study"),
        _ => bail!("select an installation and module, or pass a standalone module capsule"),
    };
    let find = |resref: &str, extension: &str| -> Result<Option<&Resource>> {
        let kind = ResType::from_extension(extension).expect("registered module resource type");
        if let Some(module) = &args.module {
            container::find_in_module(&index, resref, Some(kind), module)
        } else {
            Ok(index.resolve(resref, Some(kind)))
        }
    };
    let inspect = |resref: &str,
                   extension: &str,
                   expected: &str|
     -> Result<(ResourceCheck, Option<GffFile>)> {
        let resource = format!("{resref}.{extension}");
        let Some(entry) = find(resref, extension)? else {
            return Ok((
                ResourceCheck {
                    resource,
                    source: None,
                    problem: Some("missing resource".into()),
                },
                None,
            ));
        };
        let source = index.virt_path(entry);
        let bytes = read::read(&index, entry).with_context(|| format!("reading {source}"))?;
        let (file, problem) = match GffFile::parse_with(&bytes, &source, GffParseOptions::lenient())
        {
            Ok(file) if file.type_name().trim() == expected => (Some(file), None),
            Ok(file) => (
                None,
                Some(format!(
                    "expected {expected}, found {}",
                    file.type_name().trim()
                )),
            ),
            Err(error) => (None, Some(error.to_string())),
        };
        Ok((
            ResourceCheck {
                resource,
                source: Some(source),
                problem,
            },
            file,
        ))
    };
    let (mut module_check, ifo) = inspect("module", "ifo", "IFO")?;
    let entry_area = ifo.as_ref().and_then(ifo::entry_area);
    if ifo.is_some() && entry_area.is_none() {
        module_check.problem = Some("Mod_Entry_Area must be a nonempty ResRef".into());
    }
    let mut areas = entry_area.into_iter().collect::<Vec<_>>();
    if args.all_areas {
        if let Some(ifo) = ifo.as_ref() {
            match ifo::declared_areas(ifo) {
                Ok(declared) => {
                    let entry = entry_area.unwrap_or_default();
                    if entry_area.is_some()
                        && !declared.iter().any(|area| area.eq_ignore_ascii_case(entry))
                    {
                        module_check.problem =
                            Some(format!("entry area `{entry}` is absent from Mod_Area_list"));
                    }
                    areas.extend(
                        declared
                            .into_iter()
                            .filter(|area| !area.eq_ignore_ascii_case(entry)),
                    );
                }
                Err(problem) => {
                    module_check.problem.get_or_insert(problem);
                }
            }
        }
    }
    let mut resources = vec![module_check];
    for area in areas {
        let area = area.to_ascii_lowercase();
        resources.push(inspect(&area, "are", "ARE")?.0);
        resources.push(inspect(&area, "git", "GIT")?.0);
    }
    let valid = resources.iter().all(|resource| resource.problem.is_none());
    let report = Report {
        module,
        entry_area: entry_area.map(str::to_owned),
        valid,
        resources,
    };
    if ctx.out.text {
        println!("Module {}", report.module);
        for result in &report.resources {
            println!(
                "{}: {}",
                result.resource,
                result.problem.as_deref().unwrap_or("valid")
            );
        }
    } else {
        ctx.out.json_value(&report)?;
    }
    Ok(if valid { exit::OK } else { exit::DIFFER })
}
