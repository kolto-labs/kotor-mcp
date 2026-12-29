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
    encode_animated_tile_hierarchy_with_source_geometry, encode_static_mesh,
    encode_static_mesh_with_lightmap, set_pc_model_bounds, set_pc_model_mesh_header_appearances,
    set_pc_model_mesh_inverted_counters, set_pc_model_mesh_statistics, set_pc_model_uv_animations,
    DanglyMesh, Edition, Lightmap, LightsaberMesh, MeshHeaderAppearance, MeshStatistics,
    ModelBounds, ModelBytes, SkinInfluence, SkinMesh, StaticTileMesh, TileAnimationNode,
    TileHierarchy, TileHierarchyAnimation, TileParent, Vertex,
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

/// Binary inputs used to bind or preserve parts of a rebuilt model.
#[derive(Clone, Copy, Default)]
pub struct ModelBuildSources<'a> {
    pub supermodel: Option<&'a [u8]>,
    pub controller_metadata: Option<&'a [u8]>,
    pub node_numbering: Option<&'a [u8]>,
    pub controller_layout: Option<&'a ModelBytes>,
}

/// Optional source data for preserving portions of a rebuilt mesh.
#[derive(Clone, Copy, Default)]
pub struct ModelMeshSources<'a> {
    pub mdx_layout: Option<&'a ModelBytes>,
    pub face_metadata: Option<&'a [u8]>,
}

/// Opt-in preservation for decoded Odyssey model JSON.
#[derive(Clone, Copy, Default)]
pub struct ModelDocumentOptions<'a> {
    pub preserve_bounds: bool,
    pub preserve_mesh_statistics: bool,
    pub meshes: ModelMeshSources<'a>,
}

/// Build ASCII tile geometry and clips.
pub fn model_build_ascii(
    game: Game,
    source: &str,
    output: &Path,
    dry_run: bool,
) -> Result<ModelReport> {
    model_build_ascii_with_supermodel(game, source, None, output, dry_run)
}

/// Build an ASCII model with the binary parent named by its setsupermodel directive.
pub fn model_build_ascii_with_supermodel(
    game: Game,
    source: &str,
    parent: Option<&[u8]>,
    output: &Path,
    dry_run: bool,
) -> Result<ModelReport> {
    model_build_ascii_with_sources(
        game,
        source,
        ModelBuildSources {
            supermodel: parent,
            ..Default::default()
        },
        output,
        dry_run,
    )
}

/// Build ASCII tile geometry with the supplied native model inputs.
pub fn model_build_ascii_with_sources(
    game: Game,
    source: &str,
    sources: ModelBuildSources<'_>,
    output: &Path,
    dry_run: bool,
) -> Result<ModelReport> {
    model_build_ascii_with_mdx_layout(game, source, sources, output, dry_run, None)
}

/// Build ASCII with optional source MDX offsets and padding.
pub fn model_build_ascii_with_mdx_layout(
    game: Game,
    source: &str,
    sources: ModelBuildSources<'_>,
    output: &Path,
    dry_run: bool,
    mdx_layout: Option<&ModelBytes>,
) -> Result<ModelReport> {
    model_build_ascii_with_mesh_sources(
        game,
        source,
        sources,
        output,
        dry_run,
        ModelMeshSources {
            mdx_layout,
            ..Default::default()
        },
    )
}

/// Build ASCII with optional source vertex layout and face metadata.
pub fn model_build_ascii_with_mesh_sources(
    game: Game,
    source: &str,
    sources: ModelBuildSources<'_>,
    output: &Path,
    dry_run: bool,
    meshes: ModelMeshSources<'_>,
) -> Result<ModelReport> {
    model_build_ascii_with_statistics(game, source, sources, output, dry_run, meshes, false)
}

/// Build ASCII and optionally keep stored model bounds and mesh statistics.
pub fn model_build_ascii_with_statistics(
    game: Game,
    source: &str,
    sources: ModelBuildSources<'_>,
    output: &Path,
    dry_run: bool,
    meshes: ModelMeshSources<'_>,
    preserve_statistics: bool,
) -> Result<ModelReport> {
    let tile =
        ascii::parse_tile(source).map_err(|err| crate::EditError::Format(format!("{err:#}")))?;
    build_tile(
        game,
        &tile,
        sources,
        output,
        dry_run,
        preserve_statistics.then_some(AuthoredHeader::Ascii),
        meshes,
    )
}

enum AuthoredHeader<'a> {
    Ascii,
    Document {
        model: &'a kq_format::mdl::Model,
        bounds: bool,
        mesh_statistics: bool,
        geometry_source: Option<&'a ModelBytes>,
    },
}

fn build_tile(
    game: Game,
    tile: &ascii::TileAscii,
    sources: ModelBuildSources<'_>,
    output: &Path,
    dry_run: bool,
    authored_header: Option<AuthoredHeader<'_>>,
    meshes: ModelMeshSources<'_>,
) -> Result<ModelReport> {
    let name = &tile.name;
    let output = fresh_root::destination(output)?;
    let geometry_source = match authored_header {
        Some(AuthoredHeader::Document {
            geometry_source, ..
        }) => geometry_source,
        _ => None,
    };
    let mut pair = encode_tile_with_supermodel(game, tile, sources.supermodel, geometry_source)?;
    match authored_header {
        Some(AuthoredHeader::Ascii) => tile
            .apply_stored_statistics(&mut pair.mdl)
            .map_err(|error| crate::EditError::Format(format!("{error:#}")))?,
        Some(AuthoredHeader::Document {
            model,
            bounds,
            mesh_statistics,
            ..
        }) if bounds || mesh_statistics => {
            apply_document_header(&mut pair.mdl, model, bounds, mesh_statistics)?;
        }
        Some(AuthoredHeader::Document { .. }) | None => {}
    }
    if let Some(source) = sources.controller_metadata {
        pair = pair
            .with_source_controller_metadata(source)
            .map_err(|error| crate::EditError::Format(error.to_string()))?;
    }
    if let Some(source) = sources.node_numbering {
        pair = pair
            .with_source_node_numbering(source)
            .map_err(|error| crate::EditError::Format(error.to_string()))?;
    }
    if geometry_source.is_none() {
        if let Some(source) = meshes.mdx_layout {
            pair = pair
                .with_source_mdx_layout(source)
                .map_err(|error| crate::EditError::Format(error.to_string()))?;
        }
        if let Some(source) = meshes.face_metadata {
            pair = pair
                .with_source_face_metadata(source)
                .map_err(|error| crate::EditError::Format(error.to_string()))?;
        }
    }
    if let Some(original) = sources.controller_layout {
        pair = apply_controller_layout(original, &pair, &output.join(format!("{name}.mdl")))?;
    }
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

fn apply_controller_layout(
    original: &ModelBytes,
    rebuilt: &ModelBytes,
    path: &Path,
) -> Result<ModelBytes> {
    if original.mdx != rebuilt.mdx {
        return Err(crate::EditError::Format(
            "controller layout requires an unchanged MDX".into(),
        ));
    }
    let mut pair = ModelBytes {
        mdl: original.mdl.clone(),
        mdx: original.mdx.clone(),
    };
    let aligned;
    let rebuilt = if let Err(error) = pair.apply_controller_data_from(&rebuilt.mdl) {
        aligned = ModelBytes {
            mdl: rebuilt.mdl.clone(),
            mdx: rebuilt.mdx.clone(),
        }
        .with_source_node_numbering(&original.mdl)
        .map_err(|_| crate::EditError::Format(error.to_string()))?;
        pair.apply_controller_data_from(&aligned.mdl)
            .map_err(|error| crate::EditError::Format(error.to_string()))?;
        &aligned
    } else {
        rebuilt
    };
    if controller_layout_projection(&pair, path)? != controller_layout_projection(rebuilt, path)? {
        return Err(crate::EditError::Format(
            "controller layout would discard a non-controller model change".into(),
        ));
    }
    Ok(pair)
}

fn controller_layout_projection(pair: &ModelBytes, path: &Path) -> Result<kq_format::mdl::Model> {
    let mut model = kq_format::mdl::read_with_mdx(&pair.mdl, &pair.mdx, path)
        .map_err(|error| crate::EditError::Format(error.to_string()))?;
    // Both trees were already matched by name and shape. Numbering identifies
    // each model's own slots, so it is not part of the semantic comparison.
    let mut nodes: Vec<_> = model
        .root
        .iter_mut()
        .map(Box::as_mut)
        .chain(model.animations.iter_mut().flat_map(|clip| &mut clip.nodes))
        .collect();
    while let Some(node) = nodes.pop() {
        node.node_id = 0;
        if !node.aabb.is_empty() {
            let children = collision::binary_children(&node.aabb)
                .map_err(|error| crate::EditError::Format(error.to_string()))?;
            for (entry, links) in node.aabb.iter_mut().zip(children) {
                if let Some((left, right)) = links {
                    entry.left = left as i32;
                    entry.right = right as i32;
                }
            }
        }
        nodes.extend(&mut node.children);
    }
    Ok(model)
}

/// Build an editable MDL document with the supported PC Odyssey writer.
pub fn model_build_document(
    game: Game,
    model: &kq_format::mdl::Model,
    parent: Option<&[u8]>,
    output: &Path,
    dry_run: bool,
) -> Result<ModelReport> {
    model_build_document_with_bounds(game, model, parent, output, dry_run, false)
}

/// Build a decoded model, optionally writing its explicit model and mesh bounds.
pub fn model_build_document_with_bounds(
    game: Game,
    model: &kq_format::mdl::Model,
    parent: Option<&[u8]>,
    output: &Path,
    dry_run: bool,
    preserve_bounds: bool,
) -> Result<ModelReport> {
    model_build_document_with_sources(
        game,
        model,
        ModelBuildSources {
            supermodel: parent,
            ..Default::default()
        },
        output,
        dry_run,
        preserve_bounds,
    )
}

/// Build decoded model JSON with optional source controller metadata and bounds.
pub fn model_build_document_with_sources(
    game: Game,
    model: &kq_format::mdl::Model,
    sources: ModelBuildSources<'_>,
    output: &Path,
    dry_run: bool,
    preserve_bounds: bool,
) -> Result<ModelReport> {
    model_build_document_with_mdx_layout(
        game,
        model,
        sources,
        output,
        dry_run,
        preserve_bounds,
        None,
    )
}

/// Build decoded JSON with optional source MDX offsets and stored vertex rows.
pub fn model_build_document_with_mdx_layout(
    game: Game,
    model: &kq_format::mdl::Model,
    sources: ModelBuildSources<'_>,
    output: &Path,
    dry_run: bool,
    preserve_bounds: bool,
    mdx_layout: Option<&ModelBytes>,
) -> Result<ModelReport> {
    model_build_document_with_mesh_sources(
        game,
        model,
        sources,
        output,
        dry_run,
        preserve_bounds,
        ModelMeshSources {
            mdx_layout,
            ..Default::default()
        },
    )
}

/// Build decoded JSON with optional source vertex layout and face metadata.
pub fn model_build_document_with_mesh_sources(
    game: Game,
    model: &kq_format::mdl::Model,
    sources: ModelBuildSources<'_>,
    output: &Path,
    dry_run: bool,
    preserve_bounds: bool,
    meshes: ModelMeshSources<'_>,
) -> Result<ModelReport> {
    model_build_document_with_options(
        game,
        model,
        sources,
        output,
        dry_run,
        ModelDocumentOptions {
            preserve_bounds,
            meshes,
            ..Default::default()
        },
    )
}

pub fn model_build_document_with_options(
    game: Game,
    model: &kq_format::mdl::Model,
    sources: ModelBuildSources<'_>,
    output: &Path,
    dry_run: bool,
    options: ModelDocumentOptions<'_>,
) -> Result<ModelReport> {
    let geometry_source = match (
        sources.controller_layout,
        options.meshes.mdx_layout,
        options.meshes.face_metadata,
    ) {
        (Some(layout), Some(mdx), Some(faces))
            if layout.mdl == mdx.mdl && layout.mdx == mdx.mdx && layout.mdl == faces =>
        {
            Some(layout)
        }
        _ => None,
    };
    let tile = ascii::parse_model(
        model,
        options.meshes.mdx_layout.is_some(),
        geometry_source.is_some(),
    )
    .map_err(|error| crate::EditError::Format(format!("{error:#}")))?;
    build_tile(
        game,
        &tile,
        sources,
        output,
        dry_run,
        Some(AuthoredHeader::Document {
            model,
            bounds: options.preserve_bounds,
            mesh_statistics: options.preserve_mesh_statistics,
            geometry_source,
        }),
        options.meshes,
    )
}

fn apply_document_header(
    mdl: &mut [u8],
    model: &kq_format::mdl::Model,
    preserve_bounds: bool,
    preserve_mesh_statistics: bool,
) -> Result<()> {
    fn components(point: kq_format::mdl::Vec3) -> [f32; 3] {
        [point.x, point.y, point.z]
    }

    let mut pending: Vec<_> = model.root.iter().map(Box::as_ref).collect();
    let mut bounds = Vec::new();
    let mut statistics = Vec::new();
    while let Some(node) = pending.pop() {
        pending.extend(&node.children);
        let Some(mesh) = &node.mesh else { continue };
        if preserve_bounds {
            match (mesh.bmin, mesh.bmax) {
                (None, None) => {}
                (Some(min), Some(max)) => bounds.push((
                    node.name.as_str(),
                    ModelBounds {
                        min: components(min),
                        max: components(max),
                        radius: mesh.radius,
                    },
                )),
                _ => {
                    return Err(crate::EditError::Format(format!(
                        "mesh {} needs both bmin and bmax to preserve bounds",
                        node.name
                    )))
                }
            }
        }
        if preserve_mesh_statistics {
            if let Some(average) = mesh.average {
                statistics.push((
                    node.name.as_str(),
                    MeshStatistics {
                        centroid: Some(components(average)),
                        surface_area: Some(mesh.area),
                    },
                ));
            }
        }
    }
    if preserve_bounds {
        let model_bounds = ModelBounds {
            min: components(model.bmin),
            max: components(model.bmax),
            radius: model.radius,
        };
        set_pc_model_bounds(mdl, Some(model_bounds), &bounds)
            .map_err(|error| crate::EditError::Format(error.to_string()))?;
    }
    if preserve_mesh_statistics {
        set_pc_model_mesh_statistics(mdl, &statistics)
            .map_err(|error| crate::EditError::Format(error.to_string()))?;
    }
    Ok(())
}

fn encode_tile_with_supermodel(
    game: Game,
    tile: &ascii::TileAscii,
    parent: Option<&[u8]>,
    geometry_source: Option<&ModelBytes>,
) -> Result<ModelBytes> {
    match (tile.supermodel.as_deref(), parent) {
        (Some(name), Some(parent)) => encode_tile_with_geometry(game, tile, geometry_source)?
            .with_supermodel(name, parent)
            .map_err(|err| crate::EditError::Format(err.to_string())),
        (Some(name), None) => Err(crate::EditError::Format(format!(
            "supply the binary parent {name}.mdl with --supermodel"
        ))),
        (None, Some(_)) => Err(crate::EditError::Format(
            "the ASCII model does not name a supermodel".into(),
        )),
        (None, None) => encode_tile_with_geometry(game, tile, geometry_source),
    }
}

#[cfg(test)]
fn encode_tile(game: Game, tile: &ascii::TileAscii) -> Result<ModelBytes> {
    encode_tile_with_geometry(game, tile, None)
}

fn encode_tile_with_geometry(
    game: Game,
    tile: &ascii::TileAscii,
    geometry_source: Option<&ModelBytes>,
) -> Result<ModelBytes> {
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
    let references: Vec<_> = tile
        .references
        .iter()
        .map(hierarchy::ReferenceSource::as_wire)
        .collect();
    let groups: Vec<_> = tile.groups.iter().map(hierarchy::Group::as_wire).collect();
    let attachments: Vec<_> = tile
        .attachments
        .iter()
        .map(|(node, parent)| TileParent { node, parent })
        .collect();
    let events: Vec<_> = tile
        .animations
        .iter()
        .map(animation::Clip::events)
        .collect();
    let tracks: Vec<Vec<_>> = tile
        .animations
        .iter()
        .map(|clip| {
            clip.nodes
                .iter()
                .map(|(name, tracks)| (name, tracks.as_tracks()))
                .collect()
        })
        .collect();
    let targets: Vec<Vec<_>> = tracks
        .iter()
        .map(|tracks| {
            tracks
                .iter()
                .map(|(name, tracks)| TileAnimationNode {
                    node_name: name,
                    tracks,
                })
                .collect()
        })
        .collect();
    let clips: Vec<_> = tile
        .animations
        .iter()
        .zip(&events)
        .zip(&targets)
        .map(|((clip, events), nodes)| TileHierarchyAnimation {
            name: &clip.name,
            length: clip.length,
            transition_time: clip.transition_time,
            events,
            nodes,
        })
        .collect();
    let dangly: Vec<_> = tile
        .dangly
        .iter()
        .map(|(mesh_index, deformation)| DanglyMesh {
            mesh_index: *mesh_index,
            displacement: deformation.displacement,
            tightness: deformation.tightness,
            period: deformation.period,
            constraints: &deformation.constraints,
        })
        .collect();
    let influences: Vec<Vec<Vec<_>>> = tile
        .skins
        .iter()
        .map(|(_, weights)| {
            weights
                .iter()
                .map(|row| {
                    row.influences
                        .iter()
                        .map(|(bone, weight)| SkinInfluence {
                            bone,
                            weight: *weight,
                        })
                        .collect()
                })
                .collect()
        })
        .collect();
    let rows: Vec<Vec<_>> = influences
        .iter()
        .map(|weights| weights.iter().map(Vec::as_slice).collect())
        .collect();
    let skins: Vec<_> = tile
        .skins
        .iter()
        .zip(&rows)
        .map(|((mesh_index, _), weights)| SkinMesh {
            mesh_index: *mesh_index,
            weights,
        })
        .collect();
    let blade_vertices: Vec<Vec<_>> = tile
        .lightsabers
        .iter()
        .map(|(_, blade)| {
            blade
                .vertices
                .iter()
                .map(|vertex| Vertex {
                    position: vertex.position,
                    normal: vertex.normal,
                    uv: vertex.uv,
                })
                .collect()
        })
        .collect();
    let lightsabers: Vec<_> = tile
        .lightsabers
        .iter()
        .zip(&blade_vertices)
        .map(|((mesh_index, blade), vertices)| LightsaberMesh {
            mesh_index: *mesh_index,
            vertices,
            sequence_counters: blade.sequence_counters,
        })
        .collect();
    let face_materials: Vec<_> = tile
        .face_materials
        .iter()
        .map(
            |(mesh_index, materials)| odyssey_formats::mdl::TileFaceMaterials {
                mesh_index: *mesh_index,
                materials,
            },
        )
        .collect();
    let mut collision_options = odyssey_formats::mdl::TileCollisionOptions::default();
    if let Some(node) = &tile.collision {
        collision_options.uv1 = node.has_uv1;
        collision_options.render = node.render;
    }
    let pair = encode_animated_tile_hierarchy_with_source_geometry(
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
        &clips,
        &dangly,
        &skins,
        &lightsabers,
        &references,
        odyssey_formats::mdl::TileMeshProperties {
            transforms: &tile.mesh_transforms,
            face_materials: &face_materials,
        },
        &tile.mesh_appearance,
        collision_options,
        geometry_source,
    );
    pair.and_then(|pair| pair.with_tile_settings(tile.header.settings))
        .and_then(|pair| pair.with_classification(tile.header.class, tile.header.subclass))
        .and_then(|mut pair| {
            let targets: Vec<_> = tile
                .uv_animations
                .iter()
                .map(|(index, settings)| (tile.meshes[*index].0.as_str(), *settings))
                .chain(tile.collision.iter().filter_map(|node| {
                    node.uv_animation
                        .map(|settings| (node.name.as_str(), settings))
                }))
                .collect();
            set_pc_model_uv_animations(&mut pair.mdl, &targets)?;
            let counters: Vec<_> = tile
                .inverted_counters
                .iter()
                .map(|(name, counter)| (name.as_str(), *counter))
                .collect();
            set_pc_model_mesh_inverted_counters(&mut pair.mdl, &counters)?;
            let appearances: Vec<_> = tile
                .mesh_header_appearances
                .iter()
                .map(|(name, settings)| (name.as_str(), *settings))
                .chain(tile.collision.iter().filter_map(|node| {
                    (node.header_appearance != MeshHeaderAppearance::default())
                        .then_some((node.name.as_str(), node.header_appearance))
                }))
                .collect();
            set_pc_model_mesh_header_appearances(&mut pair.mdl, &appearances)?;
            let orientations: Vec<_> = tile
                .mesh_controller_orientations
                .iter()
                .map(|(name, orientation)| (name.as_str(), *orientation))
                .collect();
            pair.set_mesh_orientation_controllers(&orientations)?;
            let light_orientations: Vec<_> = tile
                .lights
                .iter()
                .filter_map(|light| Some((light.name.as_str(), light.rest_orientation?)))
                .collect();
            pair.set_light_rest_orientations(&light_orientations)?;
            Ok(pair)
        })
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

/// Export a linked PC MDL/MDX pair only when it recompiles with the supplied binary parent.
pub fn ascii_from_pair_with_supermodel(
    mdl: &[u8],
    mdx: &[u8],
    path: &Path,
    supermodel: &[u8],
    pykotor: bool,
) -> Result<String> {
    ascii::export_with_supermodel(mdl, mdx, path, true, pykotor, Some(supermodel))
        .map_err(|err| crate::EditError::Format(format!("{err:#}")))
}

/// Rotate a binary PC Odyssey MDL around the Z axis by `rotate_radians`.
///
/// Updates the root node orientation quaternion (`[ow, ox, oy, oz]` at
/// `12 + root_off + 28`) and recomputes the axis-aligned model bounds (`bmin`/`bmax`
/// at `12 + 104`) from the rotated bounding-box corners. When `rotate_radians == 0.0`,
/// returns `bytes` unchanged.
pub fn rotate_binary_mdl_z(bytes: &[u8], rotate_radians: f64) -> Result<Vec<u8>> {
    const PREAMBLE: usize = 12;
    const GEOM_HEADER: usize = 80;
    const NODE_HEADER: usize = 80;
    const ROOT_OFF_FIELD: usize = PREAMBLE + 40;
    const BOUNDS_FIELD: usize = PREAMBLE + 104;
    const ROOT_ORIENT_OFFSET: usize = 28;

    if !rotate_radians.is_finite() {
        return Err(crate::EditError::Format("nonfinite model rotation".into()));
    }
    if !kq_format::mdl::sniff_binary(bytes) {
        return Err(crate::EditError::Format(
            "expected binary Odyssey MDL".into(),
        ));
    }
    if bytes.len() < PREAMBLE + GEOM_HEADER + NODE_HEADER {
        return Err(crate::EditError::Format("truncated binary MDL".into()));
    }
    if rotate_radians == 0.0 {
        return Ok(bytes.to_vec());
    }

    let read_f32 = |data: &[u8], off: usize| -> f32 {
        f32::from_le_bytes(data[off..off + 4].try_into().unwrap())
    };
    let root_off = u32::from_le_bytes(
        bytes[ROOT_OFF_FIELD..ROOT_OFF_FIELD + 4]
            .try_into()
            .unwrap(),
    ) as usize;
    let orient_at = PREAMBLE
        .checked_add(root_off)
        .and_then(|base| base.checked_add(ROOT_ORIENT_OFFSET))
        .filter(|off| off.checked_add(16).is_some_and(|end| end <= bytes.len()))
        .ok_or_else(|| crate::EditError::Format("binary MDL root node out of bounds".into()))?;
    if bytes.len() < BOUNDS_FIELD + 28 {
        return Err(crate::EditError::Format(
            "binary MDL bounds out of bounds".into(),
        ));
    }

    let ow = f64::from(read_f32(bytes, orient_at));
    let ox = f64::from(read_f32(bytes, orient_at + 4));
    let oy = f64::from(read_f32(bytes, orient_at + 8));
    let oz = f64::from(read_f32(bytes, orient_at + 12));
    if ![ow, ox, oy, oz].into_iter().all(f64::is_finite) {
        return Err(crate::EditError::Format(
            "binary MDL root orientation is nonfinite".into(),
        ));
    }

    let (sz, cz) = (0.5 * rotate_radians).sin_cos();
    let nw = cz * ow - sz * oz;
    let nx = cz * ox - sz * oy;
    let ny = sz * ox + cz * oy;
    let nz = sz * ow + cz * oz;
    let norm = (nw * nw + nx * nx + ny * ny + nz * nz).sqrt();
    if !norm.is_finite() || norm == 0.0 {
        return Err(crate::EditError::Format(
            "binary MDL root orientation has zero norm".into(),
        ));
    }
    let rotated_orient = [
        (nw / norm) as f32,
        (nx / norm) as f32,
        (ny / norm) as f32,
        (nz / norm) as f32,
    ];

    let bmin = [
        read_f32(bytes, BOUNDS_FIELD),
        read_f32(bytes, BOUNDS_FIELD + 4),
        read_f32(bytes, BOUNDS_FIELD + 8),
    ];
    let bmax = [
        read_f32(bytes, BOUNDS_FIELD + 12),
        read_f32(bytes, BOUNDS_FIELD + 16),
        read_f32(bytes, BOUNDS_FIELD + 20),
    ];
    let radius = read_f32(bytes, BOUNDS_FIELD + 24);

    let mut out = bytes.to_vec();
    for (slot, value) in out[orient_at..orient_at + 16]
        .chunks_exact_mut(4)
        .zip(rotated_orient)
    {
        slot.copy_from_slice(&value.to_le_bytes());
    }

    if bmin
        .into_iter()
        .chain(bmax)
        .chain([radius])
        .all(f32::is_finite)
        && radius >= 0.0
        && bmin[0] <= bmax[0]
        && bmin[1] <= bmax[1]
        && bmin[2] <= bmax[2]
    {
        let (sin_t, cos_t) = rotate_radians.sin_cos();
        let mut rmin = [f32::INFINITY; 3];
        let mut rmax = [f32::NEG_INFINITY; 3];
        for x in [bmin[0], bmax[0]] {
            for y in [bmin[1], bmax[1]] {
                let rx = (f64::from(x) * cos_t - f64::from(y) * sin_t) as f32;
                let ry = (f64::from(x) * sin_t + f64::from(y) * cos_t) as f32;
                rmin[0] = rmin[0].min(rx);
                rmax[0] = rmax[0].max(rx);
                rmin[1] = rmin[1].min(ry);
                rmax[1] = rmax[1].max(ry);
            }
        }
        rmin[2] = bmin[2];
        rmax[2] = bmax[2];
        let bounds = ModelBounds {
            min: rmin,
            max: rmax,
            radius,
        };
        set_pc_model_bounds(&mut out, Some(bounds), &[])
            .map_err(|err| crate::EditError::Format(err.to_string()))?;
    }

    Ok(out)
}

#[cfg(test)]
mod rotate_tests {
    use super::*;

    #[test]
    fn rotate_binary_mdl_z_updates_root_quaternion_and_bounds() {
        let mesh = StaticMesh {
            name: "box_room".into(),
            texture: "wall".into(),
            vertices: vec![
                MeshVertex {
                    position: [0.0, 0.0, 0.0],
                    normal: [0.0, 0.0, 1.0],
                    uv: [0.0, 0.0],
                },
                MeshVertex {
                    position: [4.0, 0.0, 0.0],
                    normal: [0.0, 0.0, 1.0],
                    uv: [1.0, 0.0],
                },
                MeshVertex {
                    position: [4.0, 2.0, 0.0],
                    normal: [0.0, 0.0, 1.0],
                    uv: [1.0, 1.0],
                },
            ],
            triangles: vec![[0, 1, 2]],
            lightmap: None,
        };
        let pair = encode_model(Game::K1, &mesh).unwrap();
        assert_eq!(rotate_binary_mdl_z(&pair.mdl, 0.0).unwrap(), pair.mdl);

        let rotated = rotate_binary_mdl_z(&pair.mdl, std::f64::consts::FRAC_PI_2).unwrap();
        let parsed =
            kq_format::mdl::read_with_mdx(&rotated, &pair.mdx, Path::new("box_room.mdl")).unwrap();
        let q = parsed.root.unwrap().orientation;
        let expected_half = std::f32::consts::FRAC_PI_4;
        assert!((q.w - expected_half.cos()).abs() < 1e-5, "w={}", q.w);
        assert!(q.x.abs() < 1e-5, "x={}", q.x);
        assert!(q.y.abs() < 1e-5, "y={}", q.y);
        assert!((q.z - expected_half.sin()).abs() < 1e-5, "z={}", q.z);
        assert!(
            (parsed.bmin.x - -2.0).abs() < 1e-4,
            "bmin.x={}",
            parsed.bmin.x
        );
        assert!(
            (parsed.bmax.x - 0.0).abs() < 1e-4,
            "bmax.x={}",
            parsed.bmax.x
        );
        assert!(
            (parsed.bmin.y - 0.0).abs() < 1e-4,
            "bmin.y={}",
            parsed.bmin.y
        );
        assert!(
            (parsed.bmax.y - 4.0).abs() < 1e-4,
            "bmax.y={}",
            parsed.bmax.y
        );
    }
}
