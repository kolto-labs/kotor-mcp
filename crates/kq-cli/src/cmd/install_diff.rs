//! Compare indexed resource copies across two installations.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{ensure, Context, Result};
use kq_index::{Index, Resource, SourceKind};
use serde::Serialize;

use crate::{exit, filter::Filter, read, resolve, Ctx};

#[derive(clap::Args)]
pub struct Args {
    #[command(flatten)]
    view: super::delta::inventory::Inventory,
    /// Path to the second installation.
    other: PathBuf,

    /// Optional ResRef pattern.
    pattern: Option<String>,

    #[command(flatten)]
    filter: Filter,
}

#[derive(Serialize)]
struct Change<'a> {
    path: &'a str,
    type_id: u16,
    source: &'a str,
    change: &'static str,
    before_size: Option<u64>,
    after_size: Option<u64>,
}

type Resources<'a> = BTreeMap<(String, u16), &'a Resource>;

fn open(path: &Path) -> Result<Index> {
    // A cached index can be useful for searching, but a diff needs current ranges.
    let (_, index, _) = kq_index::open(path, false, false)?;
    ensure!(
        index.warnings.is_empty(),
        "cannot compare incomplete index for {}: {}",
        index.root.display(),
        index.warnings.join("; ")
    );
    Ok(index)
}

fn inventory<'a>(index: &'a Index, filter: &Filter, pattern: &str) -> Result<Resources<'a>> {
    let mut resources = BTreeMap::new();
    for id in filter.select(index, pattern)? {
        let resource = &index.resources[id as usize];
        let path = index.virt_path(resource).to_ascii_lowercase();
        ensure!(
            resources
                .insert((path.clone(), resource.restype.0), resource)
                .is_none(),
            "ambiguous resource {path} in {}",
            index.root.display()
        );
    }
    Ok(resources)
}

/// Keep one mapping per side as the comparison walks archive paths in order.
#[derive(Default)]
struct PayloadReader {
    current: Option<(u32, Option<memmap2::Mmap>)>,
}

impl PayloadReader {
    fn payload<'a>(&'a mut self, index: &Index, resource: &Resource) -> Result<&'a [u8]> {
        let path = index.file(resource);
        if self
            .current
            .as_ref()
            .is_none_or(|(id, _)| *id != resource.file)
        {
            let metadata = std::fs::metadata(path)
                .with_context(|| format!("reading metadata for {}", path.display()))?;
            let mapping = if metadata.len() == 0 {
                None
            } else {
                Some(read::map_file(path)?)
            };
            self.current = Some((resource.file, mapping));
        }
        let bytes = self
            .current
            .as_ref()
            .and_then(|(_, map)| map.as_deref())
            .unwrap_or(&[]);
        let start = usize::try_from(resource.offset)?;
        let size = usize::try_from(resource.size)?;
        start
            .checked_add(size)
            .and_then(|end| bytes.get(start..end))
            .with_context(|| {
                format!(
                    "{} extends beyond {}",
                    index.virt_path(resource),
                    path.display()
                )
            })
    }
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    for source in &args.filter.sources {
        let source = source.to_ascii_lowercase();
        serde_json::from_value::<SourceKind>(source.clone().into())
            .with_context(|| format!("unknown resource source {source}"))?;
    }
    let resolve::Target::Install(root) = resolve::resolve_target(ctx.install.as_ref())? else {
        anyhow::bail!("select a KotOR installation with --install");
    };
    let before = open(&root)?;
    let after = open(&args.other)?;
    let pattern = args.pattern.as_deref().unwrap_or("");
    let (before, after) = if args.view.reverse {
        (after, before)
    } else {
        (before, after)
    };
    let left = inventory(&before, &args.filter, pattern)?;
    let right = inventory(&after, &args.filter, pattern)?;
    let keys: BTreeSet<_> = left.keys().chain(right.keys()).collect();
    let mut left_reader = PayloadReader::default();
    let mut right_reader = PayloadReader::default();
    let mut changes = Vec::new();
    for key in keys {
        let prior = left.get(key).copied();
        let next = right.get(key).copied();
        let prior_bytes = prior
            .map(|resource| left_reader.payload(&before, resource))
            .transpose()?;
        let next_bytes = next
            .map(|resource| right_reader.payload(&after, resource))
            .transpose()?;
        let (change, source) = match (prior, next) {
            (Some(_), Some(_)) if prior_bytes == next_bytes => continue,
            (Some(_), Some(next)) => ("modified", after.source(next)),
            (Some(prior), None) => ("removed", before.source(prior)),
            (None, Some(next)) => ("added", after.source(next)),
            (None, None) => unreachable!("resource key was selected from an installation"),
        };
        changes.push(Change {
            path: &key.0,
            type_id: key.1,
            source: source.kind.as_str(),
            change,
            before_size: prior.map(|r| r.size),
            after_size: next.map(|r| r.size),
        });
    }

    changes.retain(|row| args.view.accepts(row.before_size, row.after_size));
    let code = if changes.is_empty() {
        exit::OK
    } else {
        exit::DIFFER
    };
    if args.view.render(
        changes
            .iter()
            .map(|row| (row.path, row.before_size, row.after_size)),
    )? {
        return Ok(code);
    }
    if ctx.out.text {
        println!("--- {}", before.root.display());
        println!("+++ {}", after.root.display());
        for change in &changes {
            println!("{} {}", change.change, change.path);
        }
        println!("{} changed resources", changes.len());
    } else {
        ctx.out.json_value(&serde_json::json!({
            "left": before.root,
            "right": after.root,
            "before_count": left.len(),
            "after_count": right.len(),
            "equal": changes.is_empty(),
            "changes": changes,
        }))?;
    }
    Ok(code)
}
