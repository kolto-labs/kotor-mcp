use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use anyhow::{ensure, Context, Result};
use kq_edit::{door::DoorGroup, texture_convert};
use kq_format::{
    bwm,
    layout::{check, check_walkmeshes, LytFile, VisFile},
    mdl, ResType,
};
use odyssey_formats::{gff::GffFile, walkmesh::translate_area};
use serde_json::json;

use super::kit_output::{resref, Manifest, Output, DOORS, FORMAT};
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
    /// Export a native room group with its original connections and placement order.
    #[arg(long)]
    connected: bool,
    /// Copy native TPC files with all mips, animation data, and embedded TXI.
    #[arg(long, requires = "connected")]
    preserve_tpc: bool,
    /// Drop VIS observers and targets for rooms absent from the LYT.
    #[arg(long, requires = "connected")]
    prune_vis: bool,
    /// Record and skip missing MDL/MDX pairs instead of failing.
    #[arg(long)]
    allow_missing_models: bool,
    /// Record and skip missing WOK, MDL/MDX, texture/lightmap, and UTD blueprint assets instead of failing.
    #[arg(long)]
    allow_missing_assets: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let mut output = Output::new(args.output.clone(), args.dry_run)?;
    let area = resref(&args.area)?;
    let module = resref(&args.module)?;
    let index = ctx.index()?;
    let lyt_type = resource_type("lyt");
    let lyt = if args.connected {
        ensure!(
            index
                .module_roots()
                .iter()
                .any(|root| root.eq_ignore_ascii_case(&module)),
            "module {module} is not indexed"
        );
        container::find_module_dependency(&index, Some(&module), &area, &[lyt_type])
    } else {
        container::find_in_module(&index, &area, Some(lyt_type), &module)?
    }
    .with_context(|| format!("no {area}.lyt for module {module}"))?;
    let layout = LytFile::parse(&read::read(&index, lyt)?)
        .with_context(|| format!("reading {}", index.virt_path(lyt)))?;
    ensure!(!layout.rooms.is_empty(), "{area}.lyt has no rooms");
    ensure!(
        args.connected || layout.door_hooks.is_empty(),
        "{area}.lyt contains door hooks; kit export supports rooms without door connections"
    );

    let folder = if args.connected {
        Path::new("")
    } else {
        Path::new(&area)
    };
    let mut assets = BTreeSet::new();
    let mut write_asset = |path: PathBuf, bytes: &[u8]| -> Result<()> {
        if !args.connected || assets.insert(path.to_string_lossy().into_owned()) {
            output.add(path, bytes)?;
        }
        Ok(())
    };
    let allow_missing_models = args.allow_missing_models || args.allow_missing_assets;
    let mut world_walkmeshes = Vec::new();
    let mut components = Vec::new();
    let mut rooms = BTreeMap::new();
    let mut models = Vec::new();
    let mut textures = BTreeSet::new();
    let mut lightmaps = BTreeSet::new();
    let mut missing_walkmeshes = Vec::new();
    let mut missing_textures = Vec::new();
    let mut missing_blueprints = Vec::new();
    for room in &layout.rooms {
        let name = resref(&room.model)?;
        if let Some(previous) = rooms.insert(name.clone(), room.position) {
            ensure!(
                previous == room.position,
                "room model {name} is placed at conflicting origins in {area}.lyt"
            );
            ensure!(
                !args.connected,
                "room model {name} is reused at multiple layout indices in {area}.lyt"
            );
            continue;
        }

        let wok_lookup = container::find_module_dependency(
            &index,
            Some(&module),
            &name,
            &[resource_type("wok")],
        );
        let Some(wok) = wok_lookup else {
            if args.allow_missing_assets {
                missing_walkmeshes.push(name.clone());
                if args.connected {
                    world_walkmeshes.push(None);
                }
                components.push(json!({"id": name, "name": name, "native": 1, "doorhooks": []}));
                models.push(name);
                continue;
            }
            anyhow::bail!("missing {name} (wok) for module {module}");
        };
        let wok_name = format!("{name}.wok");
        let baked = read::read(&index, wok)?;
        let wok_bytes = translate_area(&baked, room.position.map(|x| -x))
            .with_context(|| format!("converting {wok_name} to room-local coordinates"))?;
        let walkmesh = if args.connected {
            bwm::read_for_layout_audit(&baked, Path::new(&wok_name))?
        } else {
            bwm::read(&wok_bytes, Path::new(&wok_name))?
        };
        ensure!(
            walkmesh.walkmesh_type == 1 && !walkmesh.faces.is_empty(),
            "{wok_name} must contain an area walkmesh"
        );
        ensure!(
            args.connected
                || walkmesh
                    .faces
                    .iter()
                    .all(|face| face.transitions.iter().all(Option::is_none)),
            "{wok_name} contains room transitions; use --connected for a native room kit"
        );
        if args.connected {
            world_walkmeshes.push(Some(walkmesh));
        }

        write_asset(folder.join(wok_name), &wok_bytes)?;
        components.push(json!({"id": name, "name": name, "native": 1, "doorhooks": []}));
        models.push(name);
    }

    if args.connected {
        for placement in layout.tracks.iter().chain(&layout.obstacles) {
            models.push(resref(&placement.model)?);
        }
    }
    let mut included = BTreeSet::new();
    let mut missing_models = Vec::new();
    while let Some(name) = models.pop() {
        if !included.insert(name.clone()) {
            continue;
        }
        let filename = format!("{name}.mdl");
        let model = container::find_module_dependency(
            &index,
            Some(&module),
            &name,
            &[resource_type("mdl")],
        );
        let mdx = container::find_module_dependency(
            &index,
            Some(&module),
            &name,
            &[resource_type("mdx")],
        );
        if allow_missing_models && (model.is_none() || mdx.is_none()) {
            let mut missing = Vec::new();
            if model.is_none() {
                missing.push("mdl");
            }
            if mdx.is_none() {
                missing.push("mdx");
            }
            missing_models.push(json!({
                "model": name,
                "missing": missing,
            }));
            continue;
        }
        let model = model.with_context(|| format!("missing {name} (mdl) for module {module}"))?;
        let mdx = mdx.with_context(|| format!("missing {name} (mdx) for module {module}"))?;
        let mdl = read::read(&index, model)?;
        ensure!(
            mdl::sniff_binary(&mdl),
            "expected binary Odyssey model {filename}"
        );
        let references = mdl::model_references(&mdl);
        if args.connected {
            for dependency in references
                .supermodels
                .into_iter()
                .chain(references.attached_models)
            {
                models.push(resref(&dependency)?);
            }
        } else {
            ensure!(
                references.supermodels.is_empty(),
                "{filename} depends on an animation parent; kit export supports standalone room models"
            );
            ensure!(
                references.attached_models.is_empty(),
                "{filename} references other models; use --connected to include those dependencies"
            );
        }
        write_asset(folder.join(filename), &mdl)?;
        write_asset(
            folder.join(format!("{name}.mdx")),
            &read::read(&index, mdx)?,
        )?;
        textures.extend(references.textures);
        lightmaps.extend(references.lightmaps);
    }

    for (folder, names) in [("textures", textures), ("lightmaps", lightmaps)] {
        for name in names {
            let name = resref(&name)?;
            let tga = resource_type("tga");
            let tpc = resource_type("tpc");
            let image_lookup =
                container::find_module_dependency(&index, Some(&module), &name, &[tga, tpc]);
            let Some(image) = image_lookup else {
                if args.allow_missing_assets {
                    missing_textures.push(json!({
                        "name": name,
                        "kind": if folder == "lightmaps" { "lightmap" } else { "texture" },
                    }));
                    continue;
                }
                anyhow::bail!("missing {name} (tga/tpc) for module {module}");
            };
            let bytes = read::read(&index, image)?;
            let (extension, pixels, embedded_txi) = if image.restype == tpc && args.preserve_tpc {
                ensure!(
                    kq_format::tpc::sniff(&bytes),
                    "{name}.tpc has a truncated header"
                );
                ("tpc", bytes, Vec::new())
            } else if image.restype == tpc {
                let texture = texture_convert::Texture::parse(&bytes)
                    .with_context(|| format!("reading {name}.tpc for the kit"))?;
                let pixels = (|| {
                    if args.connected
                        && matches!(
                            texture.format,
                            texture_convert::PixelFormat::Bc1 | texture_convert::PixelFormat::Bc3
                        )
                    {
                        let mip = texture.decode_mip(0)?;
                        let base = texture_convert::Texture::new(
                            mip.width,
                            mip.height,
                            mip.format,
                            mip.pixels.into_owned(),
                        );
                        texture_convert::to_tga(&base, 0)
                    } else {
                        texture_convert::to_tga(&texture, 0)
                    }
                })()
                .with_context(|| format!("converting {name}.tpc for the kit"))?;
                ("tga", pixels, texture.txi)
            } else {
                ("tga", bytes, Vec::new())
            };
            let txi = container::find_module_dependency(
                &index,
                Some(&module),
                &name,
                &[resource_type("txi")],
            )
            .map(|resource| read::read(&index, resource))
            .transpose()?
            .unwrap_or(embedded_txi);
            let folder_path = if args.connected {
                PathBuf::new()
            } else {
                Path::new(&area).join(folder)
            };
            write_asset(folder_path.join(format!("{name}.{extension}")), &pixels)?;
            if !txi.is_empty() {
                // The Holocron loader uses uppercase texture TXI stems on case-sensitive hosts.
                let stem = if !args.connected && folder == "textures" {
                    name.to_ascii_uppercase()
                } else {
                    name
                };
                write_asset(folder_path.join(format!("{stem}.txi")), &txi)?;
            }
        }
    }

    let mut door_placements = None;
    if args.connected {
        if let Some(git) =
            container::find_module_dependency(&index, Some(&module), &area, &[resource_type("git")])
        {
            let label = index.virt_path(git);
            let git = GffFile::parse(&read::read(&index, git)?, &label)?;
            let doors = DoorGroup::from_git(&git)?;
            if !doors.is_empty() {
                let mut placement = GffFile::new_file("GIT ", DOORS);
                doors.append_at(&mut placement, [0.0; 3])?;
                for template in doors
                    .templates()
                    .map(resref)
                    .collect::<Result<BTreeSet<_>>>()?
                {
                    let file_lookup = container::find_module_dependency(
                        &index,
                        Some(&module),
                        &template,
                        &[resource_type("utd")],
                    );
                    let Some(file) = file_lookup else {
                        if args.allow_missing_assets {
                            missing_blueprints.push(template);
                            continue;
                        }
                        anyhow::bail!("missing {template} (utd) for module {module}");
                    };
                    let bytes = read::read(&index, file)?;
                    let filename = format!("{template}.utd");
                    let utd = GffFile::parse(&bytes, &filename)?;
                    ensure!(
                        utd.type_name().trim() == "UTD",
                        "{filename} is not a door blueprint"
                    );
                    write_asset(filename.into(), &bytes)?;
                }
                door_placements = Some(placement.to_bytes()?);
            }
        }
    }

    if args.connected {
        let graph = check_walkmeshes(&layout, &world_walkmeshes);
        ensure!(
            graph.invalid_transitions == 0,
            "invalid WOK transitions; run layout-check --walkmeshes"
        );
        let vis = container::find_module_dependency(
            &index,
            Some(&module),
            &area,
            &[resource_type("vis")],
        )
        .with_context(|| format!("no {area}.vis for module {module}"))?;
        let original_vis = read::read(&index, vis)?;
        let mut visibility = VisFile::parse(&original_vis)?;
        let mut vis_changed = false;
        if args.prune_vis {
            let observer_count = visibility.rooms.len();
            visibility.rooms.retain(|observer, targets| {
                let target_count = targets.len();
                targets.retain(|target| rooms.contains_key(target));
                vis_changed |= targets.len() != target_count;
                rooms.contains_key(observer)
            });
            vis_changed |= visibility.rooms.len() != observer_count;
        }
        ensure!(
            check(&layout, &visibility).missing == 0,
            "layout has missing VIS or door-hook room references; use --prune-vis to remove stale VIS references"
        );
        let vis_bytes = if vis_changed {
            visibility.to_bytes()?
        } else {
            original_vis
        };
        output.add(PathBuf::from(format!("{area}.lyt")), &layout.to_bytes()?)?;
        output.add(PathBuf::from(format!("{area}.vis")), &vis_bytes)?;
        let manifest = Manifest {
            format: FORMAT.into(),
            area: area.clone(),
            assets: assets.into_iter().collect(),
            door_placements: door_placements.is_some(),
        };
        if let Some(bytes) = door_placements {
            output.add(DOORS.into(), &bytes)?;
        }
        output.add("kit.json".into(), &serde_json::to_vec_pretty(&manifest)?)?;
    } else {
        let manifest = json!({
            "id": area, "name": area, "ht": "2.0.2", "version": 1,
            "components": components, "doors": [],
        });
        output.add(
            PathBuf::from(format!("{area}.json")),
            &serde_json::to_vec_pretty(&manifest)?,
        )?;
    }
    let files = output.publish()?;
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
        if !missing_models.is_empty() {
            println!("Skipped {} missing model(s)", missing_models.len());
        }
        if !missing_walkmeshes.is_empty() {
            println!("Skipped {} missing walkmesh(es)", missing_walkmeshes.len());
        }
        if !missing_textures.is_empty() {
            println!(
                "Skipped {} missing texture/lightmap(s)",
                missing_textures.len()
            );
        }
        if !missing_blueprints.is_empty() {
            println!(
                "Skipped {} missing door blueprint(s)",
                missing_blueprints.len()
            );
        }
    } else {
        let mut payload = json!({
            "output": args.output,
            "dry_run": args.dry_run,
            "rooms": rooms.keys().collect::<Vec<_>>(),
            "files": files,
        });
        if allow_missing_models {
            payload["missing_models"] = json!(missing_models);
        }
        if args.allow_missing_assets {
            payload["missing_walkmeshes"] = json!(missing_walkmeshes);
            payload["missing_textures"] = json!(missing_textures);
            payload["missing_blueprints"] = json!(missing_blueprints);
        }
        ctx.out.json_value(&payload)?;
    }
    Ok(exit::OK)
}

fn resource_type(extension: &str) -> ResType {
    ResType::from_extension(extension).expect("registered Odyssey kit resource type")
}
