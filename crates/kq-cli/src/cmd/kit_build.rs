use std::{collections::BTreeSet, fs, path::PathBuf};

use anyhow::{ensure, Context, Result};
use kq_edit::{door::DoorGroup, model_build::rotate_binary_mdl_z, walkmesh::transform_area};
use kq_format::{
    bwm,
    layout::{check, check_walkmeshes, LytFile, VisFile},
    mdl,
};
use odyssey_formats::gff::GffFile;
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
    /// Rotation around the Z axis in degrees before translation.
    #[arg(long, allow_hyphen_values = true, default_value_t = 0.0, value_parser = angle_degrees)]
    rotate: f64,
    /// Snap a named door hook onto target world coordinates: ROOM:DOOR=X,Y,Z[,BEARING_DEG].
    #[arg(long, allow_hyphen_values = true, value_parser = parse_snap)]
    snap: Option<SnapSpec>,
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

#[derive(Clone, Debug)]
struct SnapSpec {
    room: String,
    door: String,
    target: [f32; 3],
    bearing_deg: Option<f64>,
}

fn parse_snap(input: &str) -> Result<SnapSpec, String> {
    let invalid =
        || format!("expected ROOM:DOOR=X,Y,Z[,BEARING_DEG] with finite numbers, got {input:?}");
    let (hook, coords) = input.split_once('=').ok_or_else(invalid)?;
    let (room, door) = hook.split_once(':').ok_or_else(invalid)?;
    let room = room.trim();
    let door = door.trim();
    if room.is_empty() || door.is_empty() {
        return Err(invalid());
    }
    let parts: Vec<&str> = coords.split(',').map(str::trim).collect();
    if !matches!(parts.len(), 3 | 4) {
        return Err(invalid());
    }
    let x = parts[0].parse::<f32>().map_err(|_| invalid())?;
    let y = parts[1].parse::<f32>().map_err(|_| invalid())?;
    let z = parts[2].parse::<f32>().map_err(|_| invalid())?;
    if ![x, y, z].into_iter().all(f32::is_finite) {
        return Err(invalid());
    }
    let bearing_deg = if parts.len() == 4 {
        let angle = parts[3].parse::<f64>().map_err(|_| invalid())?;
        if !angle.is_finite() {
            return Err(invalid());
        }
        Some(angle)
    } else {
        None
    };
    Ok(SnapSpec {
        room: room.to_string(),
        door: door.to_string(),
        target: [x, y, z],
        bearing_deg,
    })
}

fn quat_xyzw_yaw_rad(orientation: [f32; 4]) -> Result<f64> {
    let [qx, qy, qz, qw] = orientation.map(f64::from);
    ensure!(
        [qx, qy, qz, qw].into_iter().all(f64::is_finite),
        "door hook orientation is nonfinite"
    );
    let sin_y = 2.0 * (qw * qz + qx * qy);
    let cos_y = 1.0 - 2.0 * (qy * qy + qz * qz);
    Ok(sin_y.atan2(cos_y))
}

fn angle_degrees(input: &str) -> Result<f64, String> {
    let angle = input
        .trim()
        .parse::<f64>()
        .map_err(|_| format!("expected finite rotation angle in degrees, got {input:?}"))?;
    if angle.is_finite() {
        Ok(angle)
    } else {
        Err(format!(
            "expected finite rotation angle in degrees, got {input:?}"
        ))
    }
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

    let (effective_offset, effective_rotate_deg, snap_report) = if let Some(snap) = &args.snap {
        ensure!(
            args.offset == [0.0; 3],
            "--snap cannot be combined with a non-zero --offset"
        );
        ensure!(
            snap.bearing_deg.is_none() || args.rotate == 0.0,
            "--snap with BEARING_DEG cannot be combined with a non-zero --rotate"
        );
        let matches: Vec<_> = layout
            .door_hooks
            .iter()
            .filter(|h| {
                h.room.eq_ignore_ascii_case(&snap.room) && h.door.eq_ignore_ascii_case(&snap.door)
            })
            .collect();
        ensure!(
            matches.len() == 1,
            "expected exactly one door hook {}:{} in {lyt_name}, found {}",
            snap.room,
            snap.door,
            matches.len()
        );
        let hook = matches[0];
        let rotate_deg = if let Some(target_deg) = snap.bearing_deg {
            let current_deg = quat_xyzw_yaw_rad(hook.orientation)?.to_degrees();
            target_deg - current_deg
        } else {
            args.rotate
        };
        let rad = rotate_deg.to_radians();
        let (sin_r, cos_r) = rad.sin_cos();
        let hx = f64::from(hook.position[0]);
        let hy = f64::from(hook.position[1]);
        let rx = (hx * cos_r - hy * sin_r) as f32;
        let ry = (hx * sin_r + hy * cos_r) as f32;
        let computed_offset = [
            snap.target[0] - rx,
            snap.target[1] - ry,
            snap.target[2] - hook.position[2],
        ];
        ensure!(
            computed_offset.into_iter().all(f32::is_finite),
            "computed snap offset is nonfinite"
        );
        let report = json!({
            "room": hook.room,
            "door": hook.door,
            "computed_offset": computed_offset,
            "computed_rotate_deg": rotate_deg,
        });
        (computed_offset, rotate_deg, Some(report))
    } else {
        (args.offset, args.rotate, None)
    };

    let rotate_radians = effective_rotate_deg.to_radians();
    let rotating = rotate_radians != 0.0;
    let (sin_t, cos_t) = rotate_radians.sin_cos();

    let mut rooms = BTreeSet::new();
    let mut placed_models = BTreeSet::new();
    let mut meshes = Vec::with_capacity(layout.rooms.len());
    let mut models = Vec::new();
    for placement in &mut layout.rooms {
        let room = resref(&placement.model)?;
        ensure!(
            rooms.insert(room.clone()),
            "repeated connected kit room {room}"
        );
        transform_pos(
            &mut placement.position,
            effective_offset,
            sin_t,
            cos_t,
            rotating,
        );

        let name = format!("{room}.wok");
        ensure!(assets.remove(&name), "kit manifest omits {name}");
        let data = transform_area(&load(&name)?, placement.position, rotate_radians)
            .with_context(|| format!("placing {name}"))?;
        let mesh = bwm::read_for_layout_audit(&data, &args.kit.join(&name))?;
        ensure!(
            !mesh.faces.is_empty(),
            "{name} must contain an area walkmesh"
        );
        meshes.push(Some(mesh));
        output.add(name.into(), &data)?;
        placed_models.insert(room.clone());
        models.push(room);
    }
    for placement in layout.tracks.iter_mut().chain(&mut layout.obstacles) {
        transform_pos(
            &mut placement.position,
            effective_offset,
            sin_t,
            cos_t,
            rotating,
        );
        let model = resref(&placement.model)?;
        placed_models.insert(model.clone());
        models.push(model);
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
        let mut data = load(&filename)?;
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
        if rotating && placed_models.contains(&model) {
            data = rotate_binary_mdl_z(&data, rotate_radians)
                .with_context(|| format!("rotating {filename}"))?;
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
        transform_pos(&mut hook.position, effective_offset, sin_t, cos_t, rotating);
        if rotating {
            rotate_quat_xyzw_z(&mut hook.orientation, rotate_radians)?;
        }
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
        doors.append_transformed(&mut destination, effective_offset, rotate_radians)?;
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
        let mut payload = json!({
            "output": args.output,
            "offset": effective_offset,
            "dry_run": args.dry_run,
            "files": files,
            "walkmeshes": graph,
        });
        if rotating {
            payload["rotate"] = json!(effective_rotate_deg);
        }
        if let Some(snap) = snap_report {
            payload["snap"] = snap;
        }
        ctx.out.json_value(&payload)?;
    }
    Ok(exit::OK)
}

fn transform_pos(
    position: &mut [f32; 3],
    offset: [f32; 3],
    sin_t: f64,
    cos_t: f64,
    rotating: bool,
) {
    if rotating {
        let x = f64::from(position[0]);
        let y = f64::from(position[1]);
        position[0] = (x * cos_t - y * sin_t) as f32;
        position[1] = (x * sin_t + y * cos_t) as f32;
    }
    for (coordinate, delta) in position.iter_mut().zip(offset) {
        *coordinate += delta;
    }
}

/// Rotate an LYT DoorHook quaternion (`[qx, qy, qz, qw]`) around the Z axis.
fn rotate_quat_xyzw_z(orientation: &mut [f32; 4], rotate_radians: f64) -> Result<()> {
    let [qx, qy, qz, qw] = orientation.map(f64::from);
    ensure!(
        [qx, qy, qz, qw].into_iter().all(f64::is_finite),
        "door hook orientation is nonfinite"
    );
    let (sz, cz) = (0.5 * rotate_radians).sin_cos();
    let nx = cz * qx - sz * qy;
    let ny = sz * qx + cz * qy;
    let nz = sz * qw + cz * qz;
    let nw = cz * qw - sz * qz;
    let norm = (nx * nx + ny * ny + nz * nz + nw * nw).sqrt();
    ensure!(
        norm.is_finite() && norm > 0.0,
        "door hook orientation has zero norm"
    );
    *orientation = [
        (nx / norm) as f32,
        (ny / norm) as f32,
        (nz / norm) as f32,
        (nw / norm) as f32,
    ];
    Ok(())
}
