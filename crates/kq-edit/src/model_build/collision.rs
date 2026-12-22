//! Flat ASCII collision nodes and their preorder AABB trees.

use std::fmt::Write;

use anyhow::{bail, ensure, Context, Result};
use kq_format::mdl::{AabbNode, Mesh, Node};
use odyssey_formats::mdl::{
    AabbEntry, AabbKind, AabbTileMesh, MeshHeaderAppearance, MeshUvAnimation, TileMeshAppearance,
    TileMeshTransform, Vertex,
};

use super::ascii::{
    has_mesh_transform, mesh_static_value, numbers, read_header_appearance, read_inline_vertex,
    read_uv_animation, rows, write_header_appearance, write_inverted_counter, write_mesh_transform,
    write_uv_animation, StoredStatistics,
};

#[derive(Default)]
pub(super) struct Collision {
    pub name: String,
    pub statistics: StoredStatistics,
    pub vertices: Vec<Vertex>,
    pub triangles: Vec<[u16; 3]>,
    pub header_appearance: MeshHeaderAppearance,
    pub has_uv1: bool,
    pub render: bool,
    pub inverted_counter: Option<u32>,
    pub uv_animation: Option<MeshUvAnimation>,
    position: [f32; 3],
    orientation: Option<[f32; 4]>,
    explicit_quaternion: bool,
    scale: Option<f32>,
    alpha: Option<f32>,
    self_illumination: Option<[f32; 3]>,
    surfaces: Vec<u32>,
    tree: Vec<AabbEntry>,
}

impl Collision {
    pub fn transform(&self, mesh_index: usize) -> Option<TileMeshTransform> {
        let orientation = self.orientation.unwrap_or([0., 0., 0., 1.]);
        (self.explicit_quaternion
            || self.scale.is_some()
            || has_mesh_transform(self.position, orientation))
        .then_some(TileMeshTransform {
            mesh_index,
            position: self.position,
            orientation,
            scale: self.scale,
        })
    }

    pub fn appearance(&self, mesh_index: usize) -> Option<TileMeshAppearance> {
        (self.alpha.is_some() || self.self_illumination.is_some()).then_some(TileMeshAppearance {
            mesh_index,
            alpha: self.alpha,
            self_illumination: self.self_illumination,
        })
    }

    pub fn as_mesh(&self) -> AabbTileMesh<'_> {
        AabbTileMesh {
            node_name: &self.name,
            vertices: &self.vertices,
            triangles: &self.triangles,
            surfaces: &self.surfaces,
            tree: &self.tree,
        }
    }
}

pub(super) fn read<'a>(
    name: &str,
    root: &str,
    lines: &mut impl Iterator<Item = (usize, Vec<&'a str>)>,
) -> Result<Collision> {
    let mut collision = Collision {
        name: name.into(),
        ..Default::default()
    };
    let mut positions = Vec::new();
    let mut normals = None;
    let mut inline_vertices = None;
    let mut tverts = None;
    let mut face_uvs = Vec::new();
    let mut index_count = None;
    let mut position_key = None;
    let mut orientation_key = None;
    let mut parent_seen = false;
    let mut braced = false;
    let mut seen = std::collections::HashSet::new();
    while let Some((line, fields)) = lines.next() {
        let result = (|| -> Result<bool> {
            let key = fields[0].to_ascii_lowercase();
            ensure!(seen.insert(key.clone()), "duplicate AABB directive {key}");
            match (key.as_str(), &fields[1..]) {
                ("{", []) if seen.len() == 1 => braced = true,
                ("parent", [value]) if value.eq_ignore_ascii_case(root) => parent_seen = true,
                ("render", [flag]) => match *flag {
                    "0" => {}
                    "1" => collision.render = true,
                    _ => bail!("AABB render must be 0 or 1"),
                },
                (
                    "animateuv" | "uvdirectionx" | "uvdirectiony" | "uvjitter" | "uvjitterspeed",
                    values,
                ) => read_uv_animation(
                    collision
                        .uv_animation
                        .get_or_insert_with(MeshUvAnimation::default),
                    &key,
                    values,
                )?,
                ("bitmap", [value]) if value.eq_ignore_ascii_case("null") => {}
                ("position", values) => collision.position = numbers(values)?,
                (
                    "positionkey" | "orientationkey" | "scalekey" | "alphakey"
                    | "selfillumcolorkey",
                    [],
                ) if braced => {
                    let (_, row) = lines.next().context("missing static AABB controller row")?;
                    let [time, data @ ..] = row.as_slice() else {
                        bail!("missing static AABB controller time");
                    };
                    ensure!(
                        time.parse::<f32>()? == 0.,
                        "static AABB controller must use time zero"
                    );
                    let (_, end) = lines
                        .next()
                        .context("unterminated static AABB controller")?;
                    ensure!(
                        matches!(end.as_slice(), [value] if value.eq_ignore_ascii_case("endlist")),
                        "expected exactly one static AABB controller row"
                    );
                    match key.as_str() {
                        "positionkey" => position_key = Some(numbers::<3>(data)?),
                        "orientationkey" => {
                            let [x, y, z, angle] = numbers(data)?;
                            let length = x.hypot(y).hypot(z);
                            ensure!(
                                angle == 0. || (length.is_finite() && length > 0.),
                                "invalid AABB rotation axis"
                            );
                            let q = kq_format::mdl::Quat::from_axis_angle([x, y, z], angle);
                            orientation_key = Some([q.x, q.y, q.z, q.w]);
                        }
                        "scalekey" => collision.scale = Some(numbers::<1>(data)?[0]),
                        "alphakey" => collision.alpha = Some(numbers::<1>(data)?[0]),
                        "selfillumcolorkey" => collision.self_illumination = Some(numbers(data)?),
                        _ => unreachable!(),
                    }
                }
                ("orientationquat", values) => {
                    ensure!(!seen.contains("orientation"), "duplicate AABB orientation");
                    collision.orientation = Some(numbers(values)?);
                    collision.explicit_quaternion = true;
                }
                ("orientation", values) => {
                    ensure!(
                        !seen.contains("orientationquat"),
                        "duplicate AABB orientation"
                    );
                    let [x, y, z, w] = numbers(values)?;
                    if braced {
                        if [x, y, z, w] != [0., 0., 0., -1.] {
                            collision.orientation = Some([x, y, z, w]);
                        }
                    } else if w != 0. {
                        let length = x.hypot(y).hypot(z);
                        ensure!(
                            length.is_finite() && length > 0.,
                            "invalid AABB rotation axis"
                        );
                        let q = kq_format::mdl::Quat::from_axis_angle([x, y, z], w);
                        collision.orientation = Some([q.x, q.y, q.z, q.w]);
                    }
                }
                ("scale", values) => {
                    let [scale] = numbers(values)?;
                    collision.scale = Some(scale);
                }
                ("alpha", values) => {
                    let [alpha] = numbers(values)?;
                    collision.alpha = Some(alpha);
                }
                ("selfillumcolor", values) => collision.self_illumination = Some(numbers(values)?),
                ("bmin" | "bmax" | "radius" | "average" | "area", values) => {
                    collision.statistics.read(&key, values)?;
                }
                ("ambient" | "diffuse" | "transparencyhint", values) => {
                    read_header_appearance(&mut collision.header_appearance, &key, values)?;
                }
                (
                    "shadow" | "beaming" | "backgroundgeometry" | "rotatetexture" | "lightmapped",
                    ["0"],
                ) => {}
                ("inv_count", [value]) => collision.inverted_counter = Some(value.parse()?),
                ("indices_counts", [count]) if braced => {
                    index_count = Some(count.parse::<usize>()?)
                }
                ("indices_offsets", [offset]) if braced => {
                    // The encoder assigns the index buffer's address in the new MDL.
                    offset.parse::<u32>()?;
                }
                ("indices_offsets_count", ["1"]) if braced => {}
                ("verts", [count]) if braced => {
                    let mut index = 0;
                    let mut inline = None;
                    let vertices = rows(lines, count, |row| {
                        let this_inline = row.len() != 4;
                        ensure!(
                            *inline.get_or_insert(this_inline) == this_inline,
                            "AABB vertices must use the same row layout"
                        );
                        let current = index;
                        index += 1;
                        if this_inline {
                            return read_inline_vertex(row, current).map(Some);
                        }
                        let [id, xyz @ ..] = row else {
                            bail!("expected indexed collision vertex");
                        };
                        ensure!(
                            id.parse::<usize>()? == current,
                            "collision vertex indices must be sequential"
                        );
                        positions.push(numbers::<3>(xyz)?);
                        Ok(None)
                    })?;
                    if inline == Some(true) {
                        inline_vertices = Some(vertices.into_iter().flatten().collect::<Vec<_>>());
                    }
                }
                ("verts", [count]) => positions = rows(lines, count, numbers::<3>)?,
                ("normals", [count]) => normals = Some(rows(lines, count, numbers::<3>)?),
                ("tverts", [count]) => {
                    tverts = Some(rows(lines, count, |row| match row {
                        [u, v] => numbers::<2>(&[u, v]),
                        [u, v, w] => {
                            numbers::<1>(&[w])?;
                            numbers::<2>(&[u, v])
                        }
                        _ => bail!("expected two or three collision texture coordinates"),
                    })?);
                }
                ("faces", [count]) => {
                    for (indices, uv_indices, surface) in rows(lines, count, |row| {
                        let [a, b, c, group, u, v, w, surface] = row else {
                            bail!("expected eight face columns");
                        };
                        let _: u32 = group.parse()?;
                        Ok((
                            [a.parse()?, b.parse()?, c.parse()?],
                            [u.parse::<i32>()?, v.parse()?, w.parse()?],
                            surface.parse()?,
                        ))
                    })? {
                        collision.triangles.push(indices);
                        face_uvs.push(uv_indices);
                        collision.surfaces.push(surface);
                    }
                }
                ("aabb", first) => {
                    let faces = collision.triangles.len();
                    ensure!(faces > 0, "AABB tree must follow the collision faces");
                    let count = 2 * faces - 1;
                    let mut entries = Vec::with_capacity(count);
                    if let [declared] = first {
                        ensure!(
                            declared.parse::<usize>()? == count,
                            "AABB row count does not match collision faces"
                        );
                    } else {
                        entries.push(read_entry(first)?);
                    }
                    while entries.len() < count {
                        let (_, row) = lines.next().context("truncated AABB tree")?;
                        entries.push(read_entry(&row)?);
                    }
                    collision.tree = link_preorder(entries)?;
                }
                ("endnode" | "}", []) if (key == "}") == braced => return Ok(true),
                _ => bail!("unsupported AABB directive or value: {}", fields.join(" ")),
            }
            Ok(false)
        })();
        if result.with_context(|| format!("ASCII MDL line {line}"))? {
            ensure!(
                parent_seen && !collision.tree.is_empty(),
                "AABB node needs its root parent and explicit tree"
            );
            if let Some(position) = position_key {
                ensure!(
                    !seen.contains("position") || collision.position == position,
                    "AABB header and controller positions differ"
                );
                collision.position = position;
                collision.explicit_quaternion = true;
            }
            if let Some(orientation) = orientation_key {
                ensure!(
                    collision.orientation.is_none_or(|header| {
                        header == orientation || header == orientation.map(|value| -value)
                    }),
                    "AABB header and controller orientations differ"
                );
                collision.orientation = Some(orientation);
                collision.explicit_quaternion = true;
            }
            for property in ["scale", "alpha", "selfillumcolor"] {
                ensure!(
                    !seen.contains(property) || !seen.contains(&format!("{property}key")),
                    "duplicate static AABB {property} controller"
                );
            }
            if let Some(count) = index_count {
                ensure!(
                    count == collision.triangles.len() * 3,
                    "AABB index count does not match collision faces"
                );
            }
            if let Some(vertices) = inline_vertices {
                ensure!(
                    normals.is_none() && tverts.is_none(),
                    "inline AABB vertices cannot use separate normal or texture coordinate tables"
                );
                ensure!(
                    vertices.iter().all(|vertex| vertex.lightmap_uv.is_none()),
                    "AABB vertices cannot have lightmap UVs"
                );
                let has_normals = vertices
                    .first()
                    .is_some_and(|vertex| vertex.normal.is_some());
                ensure!(
                    vertices
                        .iter()
                        .all(|vertex| vertex.normal.is_some() == has_normals),
                    "inline collision vertices must all supply normals or all omit them"
                );
                ensure!(
                    collision
                        .triangles
                        .iter()
                        .zip(&face_uvs)
                        .all(|(face, uv)| { *uv == [-1; 3] || *uv == face.map(i32::from) }),
                    "inline collision UVs must follow the position indices"
                );
                positions = vertices.iter().map(|vertex| vertex.position).collect();
                let mut encoded = if has_normals {
                    vertices
                        .iter()
                        .map(|vertex| Vertex {
                            position: vertex.position,
                            normal: vertex.normal.unwrap(),
                            uv: vertex.uv,
                        })
                        .collect()
                } else {
                    vertices_with_normals(&positions, &collision.triangles)?
                };
                for (encoded, source) in encoded.iter_mut().zip(vertices) {
                    encoded.uv = source.uv;
                }
                collision.vertices = encoded;
                collision.has_uv1 = true;
                return Ok(collision);
            }
            collision.vertices = if let Some(normals) = normals {
                ensure!(
                    normals.len() == positions.len(),
                    "expected one stored normal per collision vertex"
                );
                positions
                    .into_iter()
                    .zip(normals)
                    .map(|(position, normal)| Vertex {
                        position,
                        normal,
                        uv: [0.; 2],
                    })
                    .collect()
            } else {
                vertices_with_normals(&positions, &collision.triangles)?
            };
            if let Some(tverts) = tverts {
                assign_uvs(
                    &mut collision.vertices,
                    &collision.triangles,
                    &face_uvs,
                    &tverts,
                )?;
                collision.has_uv1 = true;
            }
            return Ok(collision);
        }
    }
    bail!("unterminated AABB node")
}

fn assign_uvs(
    vertices: &mut [Vertex],
    triangles: &[[u16; 3]],
    face_uvs: &[[i32; 3]],
    tverts: &[[f32; 2]],
) -> Result<()> {
    // An explicitly aligned table also supplies UVs for unreferenced vertices.
    if tverts.len() == vertices.len()
        && triangles
            .iter()
            .zip(face_uvs)
            .all(|(face, uvs)| face.map(i32::from) == *uvs)
    {
        for (vertex, uv) in vertices.iter_mut().zip(tverts) {
            vertex.uv = *uv;
        }
        return Ok(());
    }
    let mut assigned = vec![None; vertices.len()];
    for (face, uvs) in triangles.iter().zip(face_uvs) {
        for (&vertex, &index) in face.iter().zip(uvs) {
            let uv = *tverts
                .get(usize::try_from(index).context("negative collision UV index")?)
                .context("collision UV index outside texture coordinate table")?;
            let slot = &mut assigned[usize::from(vertex)];
            ensure!(
                slot.is_none_or(
                    |previous: [f32; 2]| previous.map(f32::to_bits) == uv.map(f32::to_bits)
                ),
                "collision vertex {vertex} has conflicting per-face UVs"
            );
            *slot = Some(uv);
        }
    }
    for (vertex, uv) in vertices.iter_mut().zip(assigned) {
        vertex.uv = uv.context("collision UVs must cover every stored vertex")?;
    }
    Ok(())
}

fn read_entry(row: &[&str]) -> Result<AabbEntry> {
    ensure!(
        (7..=8).contains(&row.len()),
        "expected six AABB bounds, a face index, and an optional plane"
    );
    let face: i32 = row[6].parse()?;
    let kind = if face == -1 {
        AabbKind::Branch { left: 0, right: 0 }
    } else {
        AabbKind::Face(usize::try_from(face).context("invalid AABB face")?)
    };
    let plane = row
        .get(7)
        .map(|value| value.parse())
        .transpose()?
        .unwrap_or(i32::from(face == -1));
    Ok(AabbEntry {
        min: numbers(&row[..3])?,
        max: numbers(&row[3..6])?,
        kind,
        plane,
    })
}

fn link_preorder(mut entries: Vec<AabbEntry>) -> Result<Vec<AabbEntry>> {
    let mut roots = Vec::new();
    for (index, entry) in entries.iter_mut().enumerate().rev() {
        if matches!(entry.kind, AabbKind::Branch { .. }) {
            let left = roots
                .pop()
                .context("AABB branch is missing its left child")?;
            let right = roots
                .pop()
                .context("AABB branch is missing its right child")?;
            entry.kind = AabbKind::Branch { left, right };
        }
        roots.push(index);
    }
    ensure!(roots == [0], "AABB rows must describe a single tree");
    Ok(entries)
}

fn vertices_with_normals(positions: &[[f32; 3]], triangles: &[[u16; 3]]) -> Result<Vec<Vertex>> {
    let mut normals = vec![[0.0_f64; 3]; positions.len()];
    for triangle in triangles {
        let [a, b, c] = triangle.map(usize::from);
        ensure!(
            [a, b, c].iter().all(|&i| i < positions.len()),
            "collision vertex index out of range"
        );
        let p = positions[a].map(f64::from);
        let u = std::array::from_fn::<_, 3, _>(|i| f64::from(positions[b][i]) - p[i]);
        let v = std::array::from_fn::<_, 3, _>(|i| f64::from(positions[c][i]) - p[i]);
        let cross = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        for i in [a, b, c] {
            for (component, value) in normals[i].iter_mut().zip(cross) {
                *component += value;
            }
        }
    }
    positions
        .iter()
        .zip(normals)
        .map(|(&position, normal)| {
            let length = normal.iter().map(|x| x * x).sum::<f64>().sqrt();
            ensure!(
                length.is_finite() && length > 0.,
                "collision vertex needs an incident normal"
            );
            Ok(Vertex {
                position,
                normal: normal.map(|x| (x / length) as f32),
                uv: [0.; 2],
            })
        })
        .collect()
}

fn write_stored_normals(out: &mut String, mesh: &Mesh) -> Result<()> {
    if mesh.verts.iter().all(|vertex| vertex.normal.is_none()) {
        return Ok(());
    }
    let normals: Vec<_> = mesh
        .verts
        .iter()
        .map(|vertex| {
            let normal = vertex
                .normal
                .context("incomplete collision normal channel")?;
            Ok([normal.x, normal.y, normal.z])
        })
        .collect::<Result<_>>()?;
    let positions: Vec<_> = mesh
        .verts
        .iter()
        .map(|vertex| {
            let p = vertex.position;
            [p.x, p.y, p.z]
        })
        .collect();
    let triangles: Vec<_> = mesh
        .faces
        .iter()
        .map(|face| {
            Ok([
                u16::try_from(face.v1)?,
                u16::try_from(face.v2)?,
                u16::try_from(face.v3)?,
            ])
        })
        .collect::<Result<_>>()?;
    let derived = vertices_with_normals(&positions, &triangles);
    if derived.is_ok_and(|vertices| {
        vertices
            .iter()
            .zip(&normals)
            .all(|(vertex, normal)| vertex.normal.map(f32::to_bits) == normal.map(f32::to_bits))
    }) {
        return Ok(());
    }
    writeln!(out, "  normals {}", normals.len())?;
    for [x, y, z] in normals {
        writeln!(out, "    {x} {y} {z}")?;
    }
    Ok(())
}

pub(super) fn write(out: &mut String, root: &str, node: &Node, counted: bool) -> Result<()> {
    let mesh = node
        .mesh
        .as_ref()
        .context("AABB node has no collision geometry")?;
    ensure!(!node.aabb.is_empty(), "AABB node has no tree");
    ensure!(matches!(mesh.render, 0 | 1), "AABB render must be 0 or 1");
    writeln!(
        out,
        "node aabb {}\n  parent {root}\n  render {}\n  bitmap NULL",
        node.name, mesh.render
    )?;
    write_header_appearance(out, mesh)?;
    write_uv_animation(out, mesh)?;
    write_inverted_counter(out, node)?;
    let position = [node.position.x, node.position.y, node.position.z];
    let q = node.orientation;
    let orientation = [q.x, q.y, q.z, q.w];
    let position_row = mesh_static_value::<3>(node, 8, "position")?;
    let orientation_row = mesh_static_value::<4>(node, 20, "orientation")?;
    let has_header_transform = has_mesh_transform(position, orientation);
    let has_scale = mesh_static_value::<1>(node, 36, "scale")?.is_some();
    if position_row.is_some() || orientation_row.is_some() || has_header_transform || has_scale {
        ensure!(
            position_row.map(|values| values.map(f32::to_bits)) == Some(position.map(f32::to_bits))
                && orientation_row.map(|values| values.map(f32::to_bits))
                    == Some(orientation.map(f32::to_bits)),
            "AABB node {} has position or orientation controllers that differ from its header",
            node.name,
        );
        if !has_header_transform && !has_scale && !counted {
            writeln!(out, "  orientationquat {} {} {} {}", q.x, q.y, q.z, q.w)?;
        }
    }
    write_mesh_transform(out, node, counted)?;
    writeln!(out, "  verts {}", mesh.verts.len())?;
    for vertex in &mesh.verts {
        let p = vertex.position;
        writeln!(out, "    {} {} {}", p.x, p.y, p.z)?;
    }
    if !counted {
        write_stored_normals(out, mesh)?;
    }
    let has_uv1 = !mesh.tverts.is_empty();
    if has_uv1 {
        ensure!(
            mesh.tverts.len() == mesh.verts.len(),
            "incomplete collision UV channel"
        );
        writeln!(out, "  tverts {}", mesh.tverts.len())?;
        for uv in &mesh.tverts {
            writeln!(out, "    {} {} 0", uv.x, uv.y)?;
        }
    }
    writeln!(out, "  faces {}", mesh.faces.len())?;
    for face in &mesh.faces {
        let [u, v, w] = if has_uv1 {
            [face.v1, face.v2, face.v3]
        } else {
            [0; 3]
        };
        writeln!(
            out,
            "    {} {} {} 1 {u} {v} {w} {}",
            face.v1, face.v2, face.v3, face.material
        )?;
    }
    let children = binary_children(&node.aabb)?;
    let mut pending = vec![0];
    let mut prefix = if counted {
        writeln!(out, "  aabb {}", node.aabb.len())?;
        "      "
    } else {
        "  aabb"
    };
    while let Some(index) = pending.pop() {
        let AabbNode {
            bmin,
            bmax,
            face,
            most_significant,
            ..
        } = node.aabb[index];
        write!(
            out,
            "{prefix} {} {} {} {} {} {} {face}",
            bmin.x, bmin.y, bmin.z, bmax.x, bmax.y, bmax.z
        )?;
        if most_significant != i32::from(face == -1) {
            write!(out, " {most_significant}")?;
        }
        out.push('\n');
        prefix = "      ";
        if let Some((left, right)) = children[index] {
            pending.extend([right, left]);
        }
    }
    writeln!(out, "endnode")?;
    Ok(())
}

// The binary reader visits right before left. Recover each child from that
// traversal so semantic comparisons need not depend on native offsets.
pub(super) fn binary_children(entries: &[AabbNode]) -> Result<Vec<Option<(usize, usize)>>> {
    let mut children = vec![None; entries.len()];
    let mut roots = Vec::new();
    for (index, entry) in entries.iter().enumerate().rev() {
        if entry.face == -1 {
            ensure!(
                entry.left > 0 && entry.right > 0,
                "missing binary AABB child offset"
            );
            let right = roots.pop().context("missing right AABB child")?;
            let left = roots.pop().context("missing left AABB child")?;
            children[index] = Some((left, right));
        }
        roots.push(index);
    }
    ensure!(roots == [0], "binary AABB rows must describe a single tree");
    Ok(children)
}

#[cfg(test)]
mod tests {
    use super::super::{ascii, encode_tile};

    #[test]
    fn explicit_ascii_statistics_update_model_and_collision_headers() {
        let text = "newmodel room\nclassification Tile\nbeginmodelgeom room\n\
                    bmin -10 -20 -30\nbmax 10 20 30\nradius 42\n\
                    node dummy room\nparent NULL\nendnode\n\
                    node aabb walk\nparent room\nrender 0\nbitmap NULL\n\
                    bmin -1 -2 -3\nbmax 1 2 3\nradius 7\naverage -0.5 0.25 0\narea 9\n\
                    verts 3\n0 0 0\n1 0 0\n0 1 0\nfaces 1\n0 1 2 0 0 0 0 4\n\
                    aabb 0 0 0 1 1 0 0 0\nendnode\nendmodelgeom room\ndonemodel room\n";
        let tile = ascii::parse_tile(text).unwrap();
        let path = std::path::Path::new("room.mdl");
        for game in [kq_index::Game::K1, kq_index::Game::K2] {
            let mut pair = encode_tile(game, &tile).unwrap();
            let default = kq_format::mdl::read_with_mdx(&pair.mdl, &pair.mdx, path).unwrap();
            assert_ne!(default.radius, 42.);

            let original = pair.mdl.clone();
            let invalid = ascii::parse_tile(&text.replace("radius 7\n", "")).unwrap();
            assert!(invalid.apply_stored_statistics(&mut pair.mdl).is_err());
            assert_eq!(pair.mdl, original);

            tile.apply_stored_statistics(&mut pair.mdl).unwrap();
            let preserved = kq_format::mdl::read_with_mdx(&pair.mdl, &pair.mdx, path).unwrap();
            assert_eq!(preserved.radius, 42.);
            assert_eq!(preserved.bmin.z, -30.);
            assert_eq!(preserved.bmax.y, 20.);
            let mesh = preserved.root.unwrap().children.remove(0).mesh.unwrap();
            assert_eq!(mesh.radius, 7.);
            assert_eq!(mesh.bmin.unwrap().y, -2.);
            assert_eq!(mesh.bmax.unwrap().z, 3.);
            assert_eq!(mesh.average.unwrap().x, -0.5);
            assert_eq!(mesh.area, 9.);
        }
    }

    #[test]
    fn pykotor_aabb_rows_preserve_stored_vertex_data() {
        let source = "newmodel room\nclassification Tile\nbeginmodelgeom room\n\
                      node dummy room\nparent NULL\nendnode\n\
                      node aabb walk\n{\nparent room\nrender 0\nbitmap NULL\n\
                      position 0 0 1\norientation 0 0 0 1\ninv_count 62\nverts 3\n\
                      0 0 0 0 1 0 0 0.25 0.5\n1 1 0 0 0 -1 0 -0.25 0.5\n\
                      2 0 1 0 -0 0 1 0.75 -0.5\nfaces 1\n0 1 2 0 -1 -1 -1 4\n\
                      indices_counts 3\nindices_offsets 4096\nindices_offsets_count 1\n\
                      aabb 1\n0 0 0 1 1 0 0\npositionkey\n0 0 0 1\nendlist\n\
                      orientationkey\n0 1 0 0 0\nendlist\n}\nendmodelgeom room\ndonemodel room\n";
        let parsed = ascii::parse_tile(source).unwrap();
        for game in [kq_index::Game::K1, kq_index::Game::K2] {
            let pair = encode_tile(game, &parsed).unwrap();
            let native = ascii::export(
                &pair.mdl,
                &pair.mdx,
                std::path::Path::new("room.mdl"),
                false,
                false,
            )
            .unwrap();
            assert!(native.contains("inv_count 62"));
            assert!(native.contains("normals 3"));
            assert!(native.contains("tverts 3"));
            let rebuilt = encode_tile(game, &ascii::parse_tile(&native).unwrap()).unwrap();
            assert_eq!((rebuilt.mdl, rebuilt.mdx), (pair.mdl, pair.mdx));
        }
        for (old, new) in [
            ("indices_counts 3", "indices_counts 4"),
            ("1 1 0 0 0 -1 0 -0.25 0.5", "1 1 0 0"),
            ("positionkey\n0 0 0 1", "positionkey\n0 0 0 2"),
        ] {
            assert!(ascii::parse_tile(&source.replace(old, new)).is_err());
        }
    }

    #[test]
    fn native_ascii_round_trips_stored_collision_normals() {
        let input = "newmodel room\nclassification Tile\nbeginmodelgeom room\n\
                     node dummy room\nparent NULL\nendnode\n\
                     node aabb walk\nparent room\nrender 0\nbitmap NULL\nverts 3\n\
                     0 0 0\n1 0 0\n0 1 0\nfaces 1\n0 1 2 1 0 0 0 4\n\
                     aabb 0 0 0 1 1 0 0 0\nendnode\nendmodelgeom room\ndonemodel room\n";
        let with_normals = input.replace("faces 1", "normals 3\n1 0 0\n0 -1 0\n-0 0 1\nfaces 1");
        let path = std::path::Path::new("room.mdl");

        for game in [kq_index::Game::K1, kq_index::Game::K2] {
            let plain = encode_tile(game, &ascii::parse_tile(input).unwrap()).unwrap();
            let stored = encode_tile(game, &ascii::parse_tile(&with_normals).unwrap()).unwrap();
            assert_eq!(plain.mdl, stored.mdl);
            assert_ne!(plain.mdx, stored.mdx);
            let with_header = with_normals.replace(
                "render 0",
                "render 1\nanimateuv 0\nuvdirectionx -0.25\nuvdirectiony 0.125\nuvjitter 2\nuvjitterspeed -0.5",
            );
            let header = encode_tile(game, &ascii::parse_tile(&with_header).unwrap()).unwrap();
            assert_eq!(header.mdx, stored.mdx);
            let source = ascii::export(&header.mdl, &header.mdx, path, false, false).unwrap();
            assert!(source.contains("render 1"));
            assert!(source.contains("  animateuv 0\n  uvdirectionx -0.25"));
            let rebuilt = encode_tile(game, &ascii::parse_tile(&source).unwrap()).unwrap();
            assert_eq!((rebuilt.mdl, rebuilt.mdx), (header.mdl, header.mdx));
            let plain_source = ascii::export(&plain.mdl, &plain.mdx, path, false, false).unwrap();
            assert!(!plain_source.contains("normals "));
            let source = ascii::export(&stored.mdl, &stored.mdx, path, false, false).unwrap();
            assert!(source.contains("normals 3"));
            let rebuilt = encode_tile(game, &ascii::parse_tile(&source).unwrap()).unwrap();
            assert_eq!((rebuilt.mdl, rebuilt.mdx), (stored.mdl, stored.mdx));
        }
        let missing = with_normals.replace("normals 3\n1 0 0\n", "normals 2\n");
        assert!(ascii::parse_tile(&missing).is_err());
    }
}
