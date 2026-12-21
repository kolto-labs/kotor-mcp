//! Build and publish a matching PC Odyssey MDL/MDX pair from original geometry.
mod animation;
mod ascii;
mod collision;
mod emitter;
mod hierarchy;
mod light;

use crate::{fresh_root, Result};
use kq_index::Game;
use odyssey_formats::mdl::{
    encode_animated_tile, encode_static_mesh, encode_static_mesh_with_lightmap,
    encode_static_tile_hierarchy, Edition, Lightmap, ModelBytes, StaticTileMesh, TileAnimation,
    TileAnimationMesh, TileHierarchy, TileParent, Vertex,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// JSON authoring input. Vertices may be duplicated across UV seams.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StaticMesh {
    pub name: String,
    pub texture: String,
    pub vertices: Vec<MeshVertex>,
    pub triangles: Vec<[u16; 3]>,
    #[serde(default)]
    pub lightmap: Option<MeshLightmap>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeshLightmap {
    pub texture: String,
    pub coordinates: Vec<[f32; 2]>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeshVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}

impl From<&MeshVertex> for Vertex {
    fn from(vertex: &MeshVertex) -> Self {
        Self {
            position: vertex.position,
            normal: vertex.normal,
            uv: vertex.uv,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ModelReport {
    pub game: Game,
    pub output: PathBuf,
    pub mdl: String,
    pub mdx: String,
    pub mdl_bytes: usize,
    pub mdx_bytes: usize,
    pub vertices: usize,
    pub triangles: usize,
    pub dry_run: bool,
}

/// Encode both resources before publishing their fresh directory in one rename.
pub fn model_build(
    game: Game,
    mesh: &StaticMesh,
    output: &Path,
    dry_run: bool,
) -> Result<ModelReport> {
    let output = fresh_root::destination(output)?;
    let pair = encode_model(game, mesh)?;
    let report = ModelReport {
        game,
        output,
        mdl: format!("{}.mdl", mesh.name),
        mdx: format!("{}.mdx", mesh.name),
        mdl_bytes: pair.mdl.len(),
        mdx_bytes: pair.mdx.len(),
        vertices: mesh.vertices.len(),
        triangles: mesh.triangles.len(),
        dry_run,
    };
    publish_pair(report, pair)
}

/// Build ASCII tile geometry and optional clips on flat tiles.
pub fn model_build_ascii(
    game: Game,
    source: &str,
    output: &Path,
    dry_run: bool,
) -> Result<ModelReport> {
    let tile =
        ascii::parse_tile(source).map_err(|err| crate::EditError::Format(format!("{err:#}")))?;
    let name = &tile.name;
    let output = fresh_root::destination(output)?;
    let pair = encode_tile(game, &tile)?;
    let report = ModelReport {
        game,
        output,
        mdl: format!("{name}.mdl"),
        mdx: format!("{name}.mdx"),
        mdl_bytes: pair.mdl.len(),
        mdx_bytes: pair.mdx.len(),
        vertices: tile
            .meshes
            .iter()
            .map(|(_, mesh)| mesh.vertices.len())
            .sum::<usize>()
            + tile
                .collision
                .as_ref()
                .map_or(0, |mesh| mesh.vertices.len()),
        triangles: tile
            .meshes
            .iter()
            .map(|(_, mesh)| mesh.triangles.len())
            .sum::<usize>()
            + tile
                .collision
                .as_ref()
                .map_or(0, |mesh| mesh.triangles.len()),
        dry_run,
    };
    publish_pair(report, pair)
}

fn encode_tile(game: Game, tile: &ascii::TileAscii) -> Result<ModelBytes> {
    let meshes = &tile.meshes;
    let vertices: Vec<Vec<Vertex>> = meshes
        .iter()
        .map(|(_, mesh)| mesh.vertices.iter().map(Vertex::from).collect())
        .collect();
    let nodes: Vec<_> = meshes
        .iter()
        .zip(&vertices)
        .map(|((node_name, mesh), vertices)| StaticTileMesh {
            node_name,
            texture: &mesh.texture,
            vertices,
            triangles: &mesh.triangles,
            lightmap: mesh_lightmap(mesh),
        })
        .collect();
    let flares: Vec<_> = tile.lights.iter().map(light::LightSource::flares).collect();
    let lights: Vec<_> = tile
        .lights
        .iter()
        .zip(&flares)
        .map(|(light, flares)| light.as_light(flares))
        .collect();
    let controller_rows: Vec<_> = tile
        .emitters
        .iter()
        .map(emitter::EmitterSource::controller_rows)
        .collect();
    let emitters: Vec<_> = tile
        .emitters
        .iter()
        .zip(&controller_rows)
        .map(|(emitter, rows)| emitter.as_emitter(rows))
        .collect();
    let collision = tile.collision.as_ref().map(collision::Collision::as_mesh);
    if !tile.groups.is_empty() || !tile.attachments.is_empty() {
        let groups: Vec<_> = tile.groups.iter().map(hierarchy::Group::as_wire).collect();
        let attachments: Vec<_> = tile
            .attachments
            .iter()
            .map(|(node, parent)| TileParent { node, parent })
            .collect();
        let pair = encode_static_tile_hierarchy(
            edition(game),
            &tile.name,
            &nodes,
            collision.as_ref(),
            &lights,
            &emitters,
            TileHierarchy {
                groups: &groups,
                attachments: &attachments,
            },
        );
        return pair
            .and_then(|pair| pair.with_tile_settings(tile.settings))
            .map_err(|err| crate::EditError::Format(err.to_string()));
    }
    let root_tracks: Vec<_> = tile
        .animations
        .iter()
        .map(|clip| clip.root.as_tracks())
        .collect();
    let events: Vec<_> = tile
        .animations
        .iter()
        .map(animation::Clip::events)
        .collect();
    let mesh_tracks: Vec<Vec<_>> = tile
        .animations
        .iter()
        .map(|clip| {
            clip.meshes
                .iter()
                .map(|(name, tracks)| (name, tracks.as_tracks()))
                .collect()
        })
        .collect();
    let targets: Vec<Vec<_>> = mesh_tracks
        .iter()
        .map(|tracks| {
            tracks
                .iter()
                .map(|(name, tracks)| TileAnimationMesh {
                    node_name: name,
                    tracks,
                })
                .collect()
        })
        .collect();
    let clips: Vec<_> = tile
        .animations
        .iter()
        .enumerate()
        .map(|(index, clip)| TileAnimation {
            name: &clip.name,
            length: clip.length,
            transition_time: clip.transition_time,
            events: &events[index],
            root_tracks: &root_tracks[index],
            meshes: &targets[index],
        })
        .collect();
    let pair = encode_animated_tile(
        edition(game),
        &tile.name,
        &nodes,
        collision.as_ref(),
        &lights,
        &emitters,
        &clips,
    );
    pair.and_then(|pair| pair.with_tile_settings(tile.settings))
        .map_err(|err| crate::EditError::Format(err.to_string()))
}

fn publish_pair(report: ModelReport, pair: ModelBytes) -> Result<ModelReport> {
    if !report.dry_run {
        let staging = tempfile::Builder::new()
            .prefix(".kq-model-")
            .tempdir_in(report.output.parent().unwrap())?;
        let root = staging.path().join("root");
        fs::create_dir(&root)?;
        fs::write(root.join(&report.mdl), pair.mdl)?;
        fs::write(root.join(&report.mdx), pair.mdx)?;
        crate::install::publish_new_directory(&root, &report.output)?;
    }
    Ok(report)
}

/// Parse a flat ASCII model that the static tile encoder can represent.
pub fn static_mesh_from_ascii(text: &str) -> Result<StaticMesh> {
    ascii::parse(text).map_err(|err| crate::EditError::Format(format!("{err:#}")))
}

fn encode_model(game: Game, mesh: &StaticMesh) -> Result<ModelBytes> {
    let vertices: Vec<_> = mesh.vertices.iter().map(Vertex::from).collect();
    let result = if let Some(lightmap) = mesh_lightmap(mesh) {
        encode_static_mesh_with_lightmap(
            edition(game),
            &mesh.name,
            &mesh.texture,
            &vertices,
            &mesh.triangles,
            lightmap,
        )
    } else {
        encode_static_mesh(
            edition(game),
            &mesh.name,
            &mesh.texture,
            &vertices,
            &mesh.triangles,
        )
    };
    result.map_err(|err| crate::EditError::Format(err.to_string()))
}

fn edition(game: Game) -> Edition {
    match game {
        Game::K1 => Edition::K1,
        Game::K2 => Edition::K2,
    }
}

fn mesh_lightmap(mesh: &StaticMesh) -> Option<Lightmap<'_>> {
    mesh.lightmap.as_ref().map(|map| Lightmap {
        texture: &map.texture,
        coordinates: &map.coordinates,
    })
}

/// Export a static tile only when the ASCII compiler can reproduce both input files.
pub fn static_ascii_from_pair(mdl: &[u8], mdx: &[u8], path: &Path) -> Result<String> {
    ascii::export(mdl, mdx, path, false, false)
        .map_err(|err| crate::EditError::Format(format!("{err:#}")))
}

/// Export a PC tile and its supported clips only if the result recompiles exactly.
pub fn ascii_from_pair(mdl: &[u8], mdx: &[u8], path: &Path) -> Result<String> {
    ascii::export(mdl, mdx, path, true, false)
        .map_err(|err| crate::EditError::Format(format!("{err:#}")))
}

/// Export an exactly recompilable tile using the counted AABB header PyKotor reads.
pub fn pykotor_ascii_from_pair(mdl: &[u8], mdx: &[u8], path: &Path) -> Result<String> {
    ascii::export(mdl, mdx, path, true, true)
        .map_err(|err| crate::EditError::Format(format!("{err:#}")))
}
