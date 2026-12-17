use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

use anyhow::{bail, ensure, Context, Result};
use kq_edit::{install::publish_new_directory, texture_convert};
use kq_format::{bwm, layout::LytFile, mdl, ResType};
use kq_index::{Index, Resource, SourceKind};
use odyssey_formats::walkmesh::translate_area;
use serde_json::json;

use crate::{container, exit, read, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Module root as reported by kq module-check.
    #[arg(long)]
    module: String,
    /// Area ResRef whose LYT identifies the kit rooms.
    #[arg(long)]
    area: String,
    /// New kit directory. Its parent must already exist.
    #[arg(short = 'o', long)]
    output: PathBuf,
    /// Read and validate the resources without creating the kit.
    #[arg(long)]
    dry_run: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    match fs::symlink_metadata(&args.output) {
        Ok(_) => bail!("output already exists: {}", args.output.display()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).context("checking kit output path"),
    }
    let parent = args
        .output
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    ensure!(parent.is_dir(), "kit output parent must be a directory");

    let area = resref(&args.area)?;
    let module = resref(&args.module)?;
    let index = ctx.index()?;
    let lyt = container::find_in_module(&index, &area, Some(resource_type("lyt")), &module)?
        .with_context(|| format!("no {area}.lyt in module {module}"))?;
    let layout = LytFile::parse(&read::read(&index, lyt)?)
        .with_context(|| format!("reading {}", index.virt_path(lyt)))?;
    ensure!(!layout.rooms.is_empty(), "{area}.lyt has no rooms");
    ensure!(
        layout.door_hooks.is_empty(),
        "{area}.lyt contains door hooks; kit export supports rooms without door connections"
    );

    let stage = if args.dry_run {
        None
    } else {
        Some(tempfile::tempdir_in(parent)?)
    };
    let destination = stage.as_ref().map(|stage| stage.path().join("kit"));
    let mut files = Vec::new();
    let mut write = |path: PathBuf, bytes: &[u8]| -> Result<()> {
        if let Some(destination) = &destination {
            let target = destination.join(&path);
            fs::create_dir_all(target.parent().expect("path inside staging directory"))?;
            fs::write(target, bytes)?;
        }
        files.push(path);
        Ok(())
    };

    let mut components = Vec::new();
    let mut rooms = BTreeMap::new();
    let mut textures = BTreeSet::new();
    let mut lightmaps = BTreeSet::new();
    for room in &layout.rooms {
        let name = resref(&room.model)?;
        if let Some(previous) = rooms.insert(name.clone(), room.position) {
            ensure!(
                previous == room.position,
                "room model {name} is placed at conflicting origins in {area}.lyt"
            );
            continue;
        }

        let filename = format!("{name}.mdl");
        let model = asset(&index, &module, &name, &[resource_type("mdl")])?;
        let mdx = asset(&index, &module, &name, &[resource_type("mdx")])?;
        let wok = asset(&index, &module, &name, &[resource_type("wok")])?;
        let mdl = read::read(&index, model)?;
        ensure!(
            mdl::sniff_binary(&mdl),
            "expected binary Odyssey model {filename}"
        );
        let references = mdl::model_references(&mdl);
        ensure!(
            references.supermodels.is_empty(),
            "{filename} depends on an animation parent; kit export supports standalone room models"
        );

        let wok_name = format!("{name}.wok");
        let wok_bytes = translate_area(&read::read(&index, wok)?, room.position.map(|x| -x))
            .with_context(|| format!("converting {wok_name} to room-local coordinates"))?;
        let walkmesh = bwm::read(&wok_bytes, Path::new(&wok_name))?;
        ensure!(
            walkmesh.walkmesh_type == 1 && !walkmesh.faces.is_empty(),
            "{wok_name} must contain an area walkmesh"
        );
        ensure!(
            walkmesh
                .faces
                .iter()
                .all(|face| face.transitions.iter().all(Option::is_none)),
            "{wok_name} contains room transitions; kit export supports standalone room walkmeshes"
        );

        write(Path::new(&area).join(&filename), &mdl)?;
        write(
            Path::new(&area).join(format!("{name}.mdx")),
            &read::read(&index, mdx)?,
        )?;
        write(Path::new(&area).join(wok_name), &wok_bytes)?;
        textures.extend(references.textures);
        lightmaps.extend(references.lightmaps);
        components.push(json!({"id": name, "name": name, "native": 1, "doorhooks": []}));
    }

    for (folder, names) in [("textures", textures), ("lightmaps", lightmaps)] {
        for name in names {
            let name = resref(&name)?;
            let tga = resource_type("tga");
            let tpc = resource_type("tpc");
            let image = asset(&index, &module, &name, &[tga, tpc])?;
            let bytes = read::read(&index, image)?;
            let (pixels, embedded_txi) = if image.restype == tpc {
                let texture = texture_convert::Texture::parse(&bytes)?;
                let pixels = texture_convert::to_tga(&texture, 0)
                    .with_context(|| format!("converting {name}.tpc for the kit"))?;
                (pixels, texture.txi)
            } else {
                (bytes, Vec::new())
            };
            let txi = find_asset(&index, &module, &name, &[resource_type("txi")])
                .map(|resource| read::read(&index, resource))
                .transpose()?
                .unwrap_or(embedded_txi);
            let folder_path = Path::new(&area).join(folder);
            write(folder_path.join(format!("{name}.tga")), &pixels)?;
            if !txi.is_empty() {
                // The Holocron loader uses uppercase texture TXI stems on case-sensitive hosts.
                let stem = if folder == "textures" {
                    name.to_ascii_uppercase()
                } else {
                    name
                };
                write(folder_path.join(format!("{stem}.txi")), &txi)?;
            }
        }
    }

    let manifest = json!({
        "id": area, "name": area, "ht": "2.0.2", "version": 1,
        "components": components, "doors": [],
    });
    write(
        PathBuf::from(format!("{area}.json")),
        &serde_json::to_vec_pretty(&manifest)?,
    )?;

    if let Some(destination) = destination {
        publish_new_directory(&destination, &args.output)
            .with_context(|| format!("publishing kit to {}", args.output.display()))?;
    }
    files.sort_unstable();
    if ctx.out.text {
        let action = if args.dry_run {
            "Would create"
        } else {
            "Created"
        };
        println!(
            "{action} a kit with {} rooms at {}",
            rooms.len(),
            args.output.display()
        );
    } else {
        ctx.out.json_value(&json!({
            "output": args.output, "dry_run": args.dry_run, "rooms": rooms.keys().collect::<Vec<_>>(), "files": files,
        }))?;
    }
    Ok(exit::OK)
}

fn resref(value: &str) -> Result<String> {
    ensure!(
        (1..=16).contains(&value.len())
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')),
        "invalid kit resource name {value:?}"
    );
    Ok(value.to_ascii_lowercase())
}

fn resource_type(extension: &str) -> ResType {
    ResType::from_extension(extension).expect("registered Odyssey kit resource type")
}

fn asset<'a>(
    index: &'a Index,
    module: &str,
    name: &str,
    kinds: &[ResType],
) -> Result<&'a Resource> {
    find_asset(index, module, name, kinds).with_context(|| {
        let extensions = kinds
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("/");
        format!("missing {name} ({extensions}) for module {module}")
    })
}

fn find_asset<'a>(
    index: &'a Index,
    module: &str,
    name: &str,
    kinds: &[ResType],
) -> Option<&'a Resource> {
    index
        .lookup(name)
        .iter()
        .map(|&id| &index.resources[id as usize])
        .find(|resource| {
            let source = index.source(resource);
            kinds.contains(&resource.restype)
                && (matches!(
                    source.kind,
                    SourceKind::Override | SourceKind::TexturePack | SourceKind::Chitin
                ) || source
                    .module_root
                    .as_deref()
                    .is_some_and(|root| root.eq_ignore_ascii_case(module)))
        })
}
