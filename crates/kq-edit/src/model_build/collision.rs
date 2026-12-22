//! Flat ASCII collision nodes and their preorder AABB trees.

use std::fmt::Write;

use anyhow::{bail, ensure, Context, Result};
use kq_format::mdl::{AabbNode, Node};
use odyssey_formats::mdl::{
    AabbEntry, AabbKind, AabbTileMesh, MeshHeaderAppearance, TileMeshAppearance, TileMeshTransform,
    Vertex,
};

use super::ascii::{
    has_mesh_transform, mesh_static_value, numbers, read_header_appearance, rows,
    write_header_appearance, write_mesh_transform,
};

#[derive(Default)]
pub(super) struct Collision {
    pub name: String,
    pub vertices: Vec<Vertex>,
    pub triangles: Vec<[u16; 3]>,
    pub header_appearance: MeshHeaderAppearance,
    pub has_uv1: bool,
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
    let mut tverts = None;
    let mut face_uvs = Vec::new();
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
                ("render", ["0"]) => {}
                ("bitmap", [value]) if value.eq_ignore_ascii_case("null") => {}
                ("position", values) => collision.position = numbers(values)?,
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
                ("bmin" | "bmax" | "average", values) => {
                    numbers::<3>(values)?;
                }
                ("radius" | "area", values) => {
                    numbers::<1>(values)?;
                }
                ("ambient" | "diffuse" | "transparencyhint", values) => {
                    read_header_appearance(&mut collision.header_appearance, &key, values)?;
                }
                (
                    "shadow" | "beaming" | "backgroundgeometry" | "rotatetexture" | "lightmapped",
                    ["0"],
                ) => {}
                ("verts", [count]) if braced => {
                    let mut index = 0;
                    positions = rows(lines, count, |row| {
                        let [id, xyz @ ..] = row else {
                            bail!("expected indexed collision vertex");
                        };
                        ensure!(
                            id.parse::<usize>()? == index,
                            "collision vertex indices must be sequential"
                        );
                        index += 1;
                        numbers::<3>(xyz)
                    })?;
                }
                ("verts", [count]) => positions = rows(lines, count, numbers::<3>)?,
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
            collision.vertices = vertices_with_normals(&positions, &collision.triangles)?;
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

pub(super) fn write(out: &mut String, root: &str, node: &Node, counted: bool) -> Result<()> {
    let mesh = node
        .mesh
        .as_ref()
        .context("AABB node has no collision geometry")?;
    ensure!(!node.aabb.is_empty(), "AABB node has no tree");
    writeln!(
        out,
        "node aabb {}\n  parent {root}\n  render 0\n  bitmap NULL",
        node.name
    )?;
    write_header_appearance(out, mesh)?;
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
    // The binary reader visits right before left. Reconstruct the shape
    // before emitting the left-first preorder used by flat ASCII.
    let mut children = vec![None; node.aabb.len()];
    let mut roots = Vec::new();
    for (index, entry) in node.aabb.iter().enumerate().rev() {
        if entry.face == -1 {
            let right = roots.pop().context("missing right AABB child")?;
            let left = roots.pop().context("missing left AABB child")?;
            children[index] = Some((left, right));
        }
        roots.push(index);
    }
    ensure!(roots == [0], "binary AABB rows must describe a single tree");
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
