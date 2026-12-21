use std::{collections::BTreeSet, fs, path::PathBuf};

use anyhow::{ensure, Context, Result};
use kq_edit::door::DoorGroup;
use kq_format::{
    bwm,
    layout::{check, check_walkmeshes, LytFile, VisFile},
    mdl,
};
use odyssey_formats::{gff::GffFile, walkmesh::translate_area};
use serde_json::json;

use super::kit_output::{resref, Manifest, Output, DOORS, FORMAT};
use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// Connected kit directory created by kit-export --connected.
    kit: PathBuf,
    /// Translation as X,Y,Z relative to the source layout.
    #[arg(long, allow_hyphen_values = true, default_value = "0,0,0", value_parser = offset)]
    offset: [f32; 3],
    /// New directory receiving native scene resources.
    #[arg(short = 'o', long)]
    output: PathBuf,
    /// Append the kit doors to a copy of this existing area GIT.
    #[arg(long)]
    base_git: Option<PathBuf>,
    /// Validate and describe the scene without writing.
    #[arg(long)]
    dry_run: bool,
}

fn offset(input: &str) -> Result<[f32; 3], String> {
    let invalid = || format!("expected three finite coordinates X,Y,Z, got {input:?}");
    let coordinates = input
        .split(',')
        .map(|part| part.trim().parse::<f32>().map_err(|_| invalid()))
        .collect::<Result<Vec<_>, _>>()?;
    let result: [f32; 3] = coordinates.try_into().map_err(|_| invalid())?;
    if result.into_iter().all(f32::is_finite) {
        Ok(result)
    } else {
        Err(invalid())
    }
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let mut output = Output::new(args.output.clone(), args.dry_run)?;
    let load = |name: &str| {
        let path = args.kit.join(name);
        let metadata =
            fs::symlink_metadata(&path).with_context(|| format!("checking {}", path.display()))?;
        ensure!(
            metadata.is_file(),
            "{} must be a regular kit file",
            path.display()
        );
        fs::read(&path).with_context(|| format!("reading {}", path.display()))
    };
    let manifest: Manifest = serde_json::from_slice(&load("kit.json")?)?;
    ensure!(
        manifest.format == FORMAT,
        "expected a connected Odyssey room kit"
    );
    let area = resref(&manifest.area)?;
    let lyt_name = format!("{area}.lyt");
    let vis_name = format!("{area}.vis");
    let mut layout = LytFile::parse(&load(&lyt_name)?)?;
    let vis = load(&vis_name)?;
    let visibility = VisFile::parse(&vis)?;
    ensure!(
        !layout.rooms.is_empty(),
        "connected kit layout has no rooms"
    );
    ensure!(
        check(&layout, &visibility).missing == 0,
        "visibility references a missing room"
    );

    let mut assets = BTreeSet::new();
    for name in &manifest.assets {
        let (stem, extension) = kq_edit::doc::split_resref_ext(name)?;
        ensure!(
            matches!(
                extension,
                "mdl" | "mdx" | "wok" | "tga" | "tpc" | "txi" | "utd"
            ) && format!("{}.{extension}", resref(stem)?) == *name,
            "invalid connected kit asset name {name:?}"
        );
        ensure!(
            assets.insert(name.clone()),
            "duplicate connected kit asset {name}"
        );
    }

    let mut rooms = BTreeSet::new();
    let mut meshes = Vec::with_capacity(layout.rooms.len());
    let mut models = Vec::new();
    for placement in &mut layout.rooms {
        let room = resref(&placement.model)?;
        ensure!(
            rooms.insert(room.clone()),
            "repeated connected kit room {room}"
        );
        shift(&mut placement.position, args.offset);

        let name = format!("{room}.wok");
        ensure!(assets.remove(&name), "kit manifest omits {name}");
        let data = translate_area(&load(&name)?, placement.position)
            .with_context(|| format!("placing {name}"))?;
        let mesh = bwm::read_for_layout_audit(&data, &args.kit.join(&name))?;
        ensure!(
            !mesh.faces.is_empty(),
            "{name} must contain an area walkmesh"
        );
        meshes.push(Some(mesh));
        output.add(name.into(), &data)?;
        models.push(room);
    }
    for placement in layout.tracks.iter_mut().chain(&mut layout.obstacles) {
        shift(&mut placement.position, args.offset);
        models.push(resref(&placement.model)?);
    }
    let mut included = BTreeSet::new();
    while let Some(model) = models.pop() {
        if !included.insert(model.clone()) {
            continue;
        }
        let filename = format!("{model}.mdl");
        let extension = format!("{model}.mdx");
        for name in [&filename, &extension] {
            ensure!(assets.remove(name), "kit manifest omits {name}");
        }
        let data = load(&filename)?;
        ensure!(
            mdl::sniff_binary(&data),
            "expected binary Odyssey model {filename}"
        );
        let references = mdl::model_references(&data);
        for dependency in references
            .supermodels
            .into_iter()
            .chain(references.attached_models)
        {
            models.push(resref(&dependency)?);
        }
        for texture in references.textures.into_iter().chain(references.lightmaps) {
            let texture = resref(&texture)?;
            ensure!(
                assets.contains(&format!("{texture}.tga"))
                    || assets.contains(&format!("{texture}.tpc")),
                "kit omits texture {texture} required by {filename}"
            );
        }
        output.add(filename.into(), &data)?;
        let mdx = load(&extension)?;
        output.add(extension.into(), &mdx)?;
    }
    let graph = check_walkmeshes(&layout, &meshes);
    ensure!(
        graph.invalid_transitions == 0,
        "connected kit has invalid room transitions"
    );
    for hook in &mut layout.door_hooks {
        shift(&mut hook.position, args.offset);
    }
    ensure!(
        manifest.door_placements || args.base_git.is_none(),
        "--base-git requires a kit with placed doors"
    );
    if manifest.door_placements {
        let source = GffFile::parse(&load(DOORS)?, DOORS)?;
        let doors = DoorGroup::from_git(&source)?;
        ensure!(!doors.is_empty(), "{DOORS} contains no doors");
        for template in doors
            .templates()
            .map(resref)
            .collect::<Result<BTreeSet<_>>>()?
        {
            let filename = format!("{template}.utd");
            ensure!(assets.remove(&filename), "kit manifest omits {filename}");
            let bytes = load(&filename)?;
            let utd = GffFile::parse(&bytes, &filename)?;
            ensure!(
                utd.type_name().trim() == "UTD",
                "{filename} is not a door blueprint"
            );
            output.add(filename.into(), &bytes)?;
        }
        let name = format!("{area}.git");
        let mut destination = if let Some(base) = &args.base_git {
            let bytes = fs::read(base).with_context(|| format!("reading {}", base.display()))?;
            GffFile::parse(&bytes, &base.display().to_string())?
        } else {
            GffFile::new_file("GIT ", &name)
        };
        doors.append_at(&mut destination, args.offset)?;
        output.add(name.into(), &destination.to_bytes()?)?;
    }
    for name in assets {
        ensure!(
            name.ends_with(".tga") || name.ends_with(".tpc") || name.ends_with(".txi"),
            "kit asset {name} does not belong to a room"
        );
        let data = load(&name)?;
        if name.ends_with(".tpc") {
            ensure!(
                kq_format::tpc::sniff(&data),
                "{name} has a truncated header"
            );
        }
        output.add(name.into(), &data)?;
    }
    output.add(lyt_name.into(), &layout.to_bytes()?)?;
    output.add(vis_name.into(), &vis)?;
    let files = output.publish()?;
    if ctx.out.text {
        let action = if args.dry_run { "Would build" } else { "Built" };
        println!(
            "{action} {} rooms at {}",
            rooms.len(),
            args.output.display()
        );
    } else {
        ctx.out.json_value(&json!({
            "output": args.output,
            "offset": args.offset,
            "dry_run": args.dry_run,
            "files": files,
            "walkmeshes": graph,
        }))?;
    }
    Ok(exit::OK)
}

fn shift(position: &mut [f32; 3], offset: [f32; 3]) {
    for (coordinate, delta) in position.iter_mut().zip(offset) {
        *coordinate += delta;
    }
}
