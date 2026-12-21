use std::{collections::BTreeSet, path::Path};

use kq_format::{layout::LytFile, mdl, ResType};
use kq_index::{Index, Resource};
use serde::Serialize;

use crate::{container::find_module_dependency, read};

#[derive(Serialize)]
pub(super) struct ModelCheck {
    model: String,
    kind: &'static str,
    resource: String,
    source: Option<String>,
    pub problem: Option<String>,
}

impl ModelCheck {
    pub fn print(&self) {
        println!(
            "{} {} {}{}: {}",
            self.model,
            self.kind,
            self.resource,
            self.source
                .as_deref()
                .map_or_else(String::new, |source| format!(" -> {source}")),
            self.problem.as_deref().unwrap_or("valid"),
        );
    }
}

pub(super) fn check(index: &Index, module: Option<&str>, layout: &LytFile) -> Vec<ModelCheck> {
    let names: BTreeSet<_> = layout
        .rooms
        .iter()
        .chain(&layout.tracks)
        .chain(&layout.obstacles)
        .map(|placement| placement.model.to_ascii_lowercase())
        // Native non-rendering slots can contain a placeholder instead of a model.
        .filter(|model| !model.is_empty() && model != "****")
        .collect();
    let mut checks = Vec::new();
    let mdl_kind = resource("mdl");
    let mdx_kind = resource("mdx");
    let image_kinds = [resource("tga"), resource("tpc")];
    let find = |name: &str, kinds: &[ResType]| find_module_dependency(index, module, name, kinds);
    for name in names {
        let entry = find(&name, &[mdl_kind]);
        let mut model = finding(index, &name, "model", format!("{name}.mdl"), entry);
        let Some(entry) = entry else {
            checks.push(model);
            continue;
        };
        let dependencies = read::read(index, entry)
            .map_err(|error| error.to_string())
            .and_then(|bytes| {
                let path = Path::new(model.source.as_deref().expect("indexed source"));
                mdl::read_binary_dependencies(&bytes, path).map_err(|error| error.to_string())
            });
        let (expected_mdx, references) = match dependencies {
            Ok(dependencies) => dependencies,
            Err(error) => {
                model.problem = Some(error);
                checks.push(model);
                continue;
            }
        };
        checks.push(model);

        let companion = find(&name, &[mdx_kind]);
        let mut mdx = finding(
            index,
            &name,
            "vertex_buffer",
            format!("{name}.mdx"),
            companion,
        );
        if let Some(companion) = companion {
            if u64::from(expected_mdx) > companion.size {
                mdx.problem = Some(format!(
                    "MDL declares {expected_mdx} MDX bytes, but only {} are available",
                    companion.size
                ));
            }
        }
        checks.push(mdx);
        for (kind, assets, types) in [
            ("texture", references.textures, image_kinds.as_slice()),
            ("lightmap", references.lightmaps, image_kinds.as_slice()),
            ("supermodel", references.supermodels, &[mdl_kind]),
            ("attached_model", references.attached_models, &[mdl_kind]),
        ] {
            for asset in assets {
                let entry = find(&asset, types);
                checks.push(finding(index, &name, kind, asset, entry));
            }
        }
    }
    checks
}

fn resource(extension: &str) -> ResType {
    ResType::from_extension(extension).expect("registered model asset type")
}

fn finding(
    index: &Index,
    model: &str,
    kind: &'static str,
    resource: String,
    entry: Option<&Resource>,
) -> ModelCheck {
    ModelCheck {
        model: model.into(),
        kind,
        resource,
        source: entry.map(|entry| index.virt_path(entry)),
        problem: entry
            .is_none()
            .then(|| "resource not found in scope".into()),
    }
}
