//! Build paired native LYT/VIS resources in a fresh directory.
use crate::{EditError, Result};
use odyssey_formats::{
    lyt::{DoorHook, LytFile, Placement},
    vis::VisFile,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlacementSource {
    pub model: String,
    pub position: [f32; 3],
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DoorHookSource {
    pub room: String,
    pub door: String,
    #[serde(default)]
    pub reserved: f32,
    pub position: [f32; 3],
    pub orientation: [f32; 4],
}

/// LYT row order is retained. Directed VIS edges are lowercase and sorted.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayoutSource {
    pub resref: String,
    #[serde(default)]
    pub file_dependency: Option<String>,
    pub rooms: Vec<PlacementSource>,
    #[serde(default)]
    pub tracks: Vec<PlacementSource>,
    #[serde(default)]
    pub obstacles: Vec<PlacementSource>,
    #[serde(default)]
    pub door_hooks: Vec<DoorHookSource>,
    #[serde(default)]
    pub visibility: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub output: PathBuf,
    pub resref: String,
    pub rooms: usize,
    pub tracks: usize,
    pub obstacles: usize,
    pub door_hooks: usize,
    pub visibility_edges: usize,
    pub lyt_bytes: usize,
    pub vis_bytes: usize,
    pub dry_run: bool,
}

fn invalid(message: impl Into<String>) -> EditError {
    EditError::Schema(message.into())
}
fn placement(p: PlacementSource) -> Placement {
    Placement {
        model: p.model,
        position: p.position,
    }
}

/// Validate and encode both resources before publishing. Never replaces an existing destination.
pub fn layout_build(source: LayoutSource, output: &Path, dry_run: bool) -> Result<Report> {
    if !(1..=16).contains(&source.resref.len())
        || !source
            .resref
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(invalid(
            "resref must contain 1-16 ASCII letters, digits or underscores",
        ));
    }
    let mut names = BTreeSet::new();
    for room in &source.rooms {
        if !names.insert(room.model.to_ascii_lowercase()) {
            return Err(invalid("duplicate room model ignoring ASCII case"));
        }
    }
    let check_room = |name: &str| -> Result<()> {
        if !names.contains(&name.to_ascii_lowercase()) {
            return Err(invalid(format!("unknown room reference: {name}")));
        }
        Ok(())
    };
    let mut vis = VisFile::default();
    for (observer, targets) in source.visibility {
        check_room(&observer)?;
        let mut edges = BTreeSet::new();
        for target in targets {
            check_room(&target)?;
            edges.insert(target.to_ascii_lowercase());
        }
        if vis
            .rooms
            .insert(observer.to_ascii_lowercase(), edges)
            .is_some()
        {
            return Err(invalid("duplicate visibility observer ignoring ASCII case"));
        }
    }
    for hook in &source.door_hooks {
        check_room(&hook.room)?;
    }
    let layout = LytFile {
        file_dependency: source.file_dependency,
        rooms: source.rooms.into_iter().map(placement).collect(),
        tracks: source.tracks.into_iter().map(placement).collect(),
        obstacles: source.obstacles.into_iter().map(placement).collect(),
        door_hooks: source
            .door_hooks
            .into_iter()
            .map(|h| DoorHook {
                room: h.room,
                door: h.door,
                reserved: h.reserved,
                position: h.position,
                orientation: h.orientation,
            })
            .collect(),
    };
    let lyt_bytes = layout.to_bytes()?;
    let vis_bytes = vis.to_bytes()?;
    let report = Report {
        output: crate::fresh_root::destination(output)?,
        resref: source.resref.to_ascii_lowercase(),
        rooms: layout.rooms.len(),
        tracks: layout.tracks.len(),
        obstacles: layout.obstacles.len(),
        door_hooks: layout.door_hooks.len(),
        visibility_edges: vis.rooms.values().map(BTreeSet::len).sum(),
        lyt_bytes: lyt_bytes.len(),
        vis_bytes: vis_bytes.len(),
        dry_run,
    };
    if !dry_run {
        let staging = tempfile::Builder::new()
            .prefix(".kq-layout-")
            .tempdir_in(report.output.parent().unwrap())?;
        let root = staging.path().join("root");
        fs::create_dir(&root)?;
        fs::write(root.join(format!("{}.lyt", report.resref)), lyt_bytes)?;
        fs::write(root.join(format!("{}.vis", report.resref)), vis_bytes)?;
        crate::install::publish_new_directory(&root, &report.output)?;
    }
    Ok(report)
}
