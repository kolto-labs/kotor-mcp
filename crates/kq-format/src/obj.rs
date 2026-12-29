//! Wavefront OBJ export for Odyssey models (`MDL`/`MDX`) and walkmeshes (`BWM`).
//!
//! Produces plain right-handed Z-up OBJ geometry matching Odyssey coordinates so
//! Blender, Godot, Unity, and Unreal can import assets without proprietary tools.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::PathBuf;

use crate::bwm::Bwm;
use crate::error::{FormatError, Result};
use crate::mdl::{Model, Node, Quat, Vec3};

fn add_vec3(a: Vec3, b: Vec3) -> Vec3 {
    Vec3 {
        x: a.x + b.x,
        y: a.y + b.y,
        z: a.z + b.z,
    }
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    Vec3 {
        x: a.y * b.z - a.z * b.y,
        y: a.z * b.x - a.x * b.z,
        z: a.x * b.y - a.y * b.x,
    }
}

fn normalize_quat(q: Quat) -> Quat {
    let len = (q.x * q.x + q.y * q.y + q.z * q.z + q.w * q.w).sqrt();
    if len == 0.0 || !len.is_finite() {
        Quat::default()
    } else {
        Quat {
            x: q.x / len,
            y: q.y / len,
            z: q.z / len,
            w: q.w / len,
        }
    }
}

fn quat_mul(a: Quat, b: Quat) -> Quat {
    Quat {
        x: a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
        y: a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
        z: a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
        w: a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
    }
}

fn rotate_vec3(q: Quat, v: Vec3) -> Vec3 {
    let qv = Vec3 {
        x: q.x,
        y: q.y,
        z: q.z,
    };
    let t0 = cross(qv, v);
    let t = Vec3 {
        x: 2.0 * t0.x,
        y: 2.0 * t0.y,
        z: 2.0 * t0.z,
    };
    let qt = cross(qv, t);
    Vec3 {
        x: v.x + q.w * t.x + qt.x,
        y: v.y + q.w * t.y + qt.y,
        z: v.z + q.w * t.z + qt.z,
    }
}

fn sanitize_name(name: &str, fallback: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return fallback.to_string();
    }
    trimmed
        .chars()
        .map(|ch| if ch.is_whitespace() { '_' } else { ch })
        .collect()
}

struct ObjWriter {
    out: String,
    v_offset: usize,
    vt_offset: usize,
    vn_offset: usize,
    face_count: usize,
}

impl ObjWriter {
    fn new(header: &str) -> Self {
        let mut out = String::new();
        let _ = writeln!(out, "{header}");
        Self {
            out,
            v_offset: 1,
            vt_offset: 1,
            vn_offset: 1,
            face_count: 0,
        }
    }

    fn write_node(&mut self, node: &Node, parent_pos: Vec3, parent_quat: Quat) -> Result<()> {
        let world_pos = add_vec3(parent_pos, rotate_vec3(parent_quat, node.position));
        let world_quat = normalize_quat(quat_mul(parent_quat, node.orientation));

        if let Some(mesh) = &node.mesh {
            if !mesh.verts.is_empty() && !mesh.faces.is_empty() {
                let obj_name = sanitize_name(&node.name, "mesh");
                let _ = writeln!(self.out, "o {obj_name}");
                let bitmap = mesh.bitmap.trim();
                if !bitmap.is_empty() && !bitmap.eq_ignore_ascii_case("null") {
                    let _ = writeln!(self.out, "usemtl {}", sanitize_name(bitmap, "material"));
                }

                for vert in &mesh.verts {
                    let p = add_vec3(world_pos, rotate_vec3(world_quat, vert.position));
                    let _ = writeln!(self.out, "v {} {} {}", p.x, p.y, p.z);
                }

                // Prefer explicit mesh.tverts (ASCII MDL) when present; otherwise
                // fall back to per-vertex UV coordinates (binary MDX).
                let use_tverts = !mesh.tverts.is_empty();
                let use_vert_uv = !use_tverts && mesh.verts.iter().any(|v| v.uv.is_some());
                let uv_count = if use_tverts {
                    for tv in &mesh.tverts {
                        let _ = writeln!(self.out, "vt {} {}", tv.x, tv.y);
                    }
                    mesh.tverts.len()
                } else if use_vert_uv {
                    for vert in &mesh.verts {
                        let uv = vert.uv.unwrap_or_default();
                        let _ = writeln!(self.out, "vt {} {}", uv.x, uv.y);
                    }
                    mesh.verts.len()
                } else {
                    0
                };

                let has_normals = mesh.verts.iter().any(|v| v.normal.is_some());
                if has_normals {
                    for vert in &mesh.verts {
                        let n = vert.normal.unwrap_or(Vec3 {
                            x: 0.0,
                            y: 0.0,
                            z: 1.0,
                        });
                        let rn = rotate_vec3(world_quat, n);
                        let _ = writeln!(self.out, "vn {} {} {}", rn.x, rn.y, rn.z);
                    }
                }

                let v_len = mesh.verts.len();
                for face in &mesh.faces {
                    let vis = [face.v1, face.v2, face.v3];
                    let tis = [face.t1, face.t2, face.t3];
                    for &vi in &vis {
                        if vi < 0 || (vi as usize) >= v_len {
                            return Err(FormatError::Malformed {
                                path: PathBuf::from(&node.name),
                                message: format!(
                                    "mesh face vertex index {vi} out of range (0..{v_len})"
                                ),
                            });
                        }
                    }

                    let use_face_uv = if use_tverts {
                        tis.iter().all(|&ti| ti >= 0 && (ti as usize) < uv_count)
                    } else {
                        use_vert_uv
                    };

                    let _ = write!(self.out, "f");
                    for corner in 0..3 {
                        let vi = vis[corner] as usize + self.v_offset;
                        let ti = if use_tverts {
                            tis[corner] as usize + self.vt_offset
                        } else {
                            vis[corner] as usize + self.vt_offset
                        };
                        let ni = vis[corner] as usize + self.vn_offset;
                        match (use_face_uv, has_normals) {
                            (true, true) => {
                                let _ = write!(self.out, " {vi}/{ti}/{ni}");
                            }
                            (true, false) => {
                                let _ = write!(self.out, " {vi}/{ti}");
                            }
                            (false, true) => {
                                let _ = write!(self.out, " {vi}//{ni}");
                            }
                            (false, false) => {
                                let _ = write!(self.out, " {vi}");
                            }
                        }
                    }
                    let _ = writeln!(self.out);
                    self.face_count += 1;
                }

                self.v_offset += v_len;
                self.vt_offset += uv_count;
                if has_normals {
                    self.vn_offset += v_len;
                }
            }
        }

        if let Some(saber) = &node.saber {
            if !saber.vertices.is_empty() && !saber.triangles.is_empty() {
                let obj_name = format!("{}_saber", sanitize_name(&node.name, "mesh"));
                let _ = writeln!(self.out, "o {obj_name}");
                for vert in &saber.vertices {
                    let p = add_vec3(world_pos, rotate_vec3(world_quat, vert.position));
                    let _ = writeln!(self.out, "v {} {} {}", p.x, p.y, p.z);
                }
                let has_uv = saber.vertices.iter().any(|v| v.uv.is_some());
                if has_uv {
                    for vert in &saber.vertices {
                        let uv = vert.uv.unwrap_or_default();
                        let _ = writeln!(self.out, "vt {} {}", uv.x, uv.y);
                    }
                }
                let has_normals = saber.vertices.iter().any(|v| v.normal.is_some());
                if has_normals {
                    for vert in &saber.vertices {
                        let n = vert.normal.unwrap_or(Vec3 {
                            x: 0.0,
                            y: 0.0,
                            z: 1.0,
                        });
                        let rn = rotate_vec3(world_quat, n);
                        let _ = writeln!(self.out, "vn {} {} {}", rn.x, rn.y, rn.z);
                    }
                }
                let v_len = saber.vertices.len();
                for tri in &saber.triangles {
                    for &idx in tri {
                        if (idx as usize) >= v_len {
                            return Err(FormatError::Malformed {
                                path: PathBuf::from(&node.name),
                                message: format!(
                                    "saber triangle index {idx} out of range (0..{v_len})"
                                ),
                            });
                        }
                    }
                    let _ = write!(self.out, "f");
                    for &idx in tri {
                        let vi = idx as usize + self.v_offset;
                        let ti = idx as usize + self.vt_offset;
                        let ni = idx as usize + self.vn_offset;
                        match (has_uv, has_normals) {
                            (true, true) => {
                                let _ = write!(self.out, " {vi}/{ti}/{ni}");
                            }
                            (true, false) => {
                                let _ = write!(self.out, " {vi}/{ti}");
                            }
                            (false, true) => {
                                let _ = write!(self.out, " {vi}//{ni}");
                            }
                            (false, false) => {
                                let _ = write!(self.out, " {vi}");
                            }
                        }
                    }
                    let _ = writeln!(self.out);
                    self.face_count += 1;
                }
                self.v_offset += v_len;
                if has_uv {
                    self.vt_offset += v_len;
                }
                if has_normals {
                    self.vn_offset += v_len;
                }
            }
        }

        for child in &node.children {
            self.write_node(child, world_pos, world_quat)?;
        }
        Ok(())
    }
}

/// Export a decoded Odyssey [`Model`] (world-space node hierarchy) as Wavefront OBJ.
pub fn from_model(model: &Model) -> Result<String> {
    let mut writer = ObjWriter::new(&format!(
        "# Exported by kq from Odyssey MDL: {}",
        model.name.trim()
    ));
    if let Some(root) = &model.root {
        writer.write_node(root, Vec3::default(), Quat::default())?;
    }
    if writer.face_count == 0 {
        return Err(FormatError::Malformed {
            path: PathBuf::from(&model.name),
            message: "model contains no exportable mesh triangles".into(),
        });
    }
    Ok(writer.out)
}

/// Export an Odyssey [`Bwm`] walkmesh (`WOK`/`DWK`/`PWK`) as Wavefront OBJ grouped by material.
pub fn from_bwm(bwm: &Bwm, name: &str) -> Result<String> {
    if bwm.vertices.is_empty() || bwm.faces.is_empty() {
        return Err(FormatError::Malformed {
            path: PathBuf::from(name),
            message: "walkmesh contains no exportable triangles".into(),
        });
    }
    let obj_name = sanitize_name(name, "walkmesh");
    let mut out = String::new();
    let _ = writeln!(out, "# Exported by kq from Odyssey BWM: {name}");
    let _ = writeln!(out, "o {obj_name}");
    for v in &bwm.vertices {
        let _ = writeln!(out, "v {} {} {}", v.x, v.y, v.z);
    }

    let mut by_material: BTreeMap<u32, Vec<[u32; 3]>> = BTreeMap::new();
    let v_len = bwm.vertices.len() as u32;
    for face in &bwm.faces {
        for &idx in &face.vertices {
            if idx >= v_len {
                return Err(FormatError::Malformed {
                    path: PathBuf::from(name),
                    message: format!("walkmesh face index {idx} out of range (0..{v_len})"),
                });
            }
        }
        by_material
            .entry(face.material)
            .or_default()
            .push(face.vertices);
    }

    for (mat, tris) in by_material {
        let _ = writeln!(out, "g surface_{mat}");
        let _ = writeln!(out, "usemtl surface_{mat}");
        for [a, b, c] in tris {
            let _ = writeln!(out, "f {} {} {}", a + 1, b + 1, c + 1);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bwm::{Face as BwmFace, Vec3 as BwmVec3};
    use crate::mdl::{Face, Mesh, NodeKind, Vec2, Vertex};

    #[test]
    fn exports_hierarchy_transforms_tverts_and_offsets() {
        let parent = Node {
            kind: NodeKind::Trimesh,
            name: "parent mesh".into(),
            position: Vec3 {
                x: 10.0,
                y: 0.0,
                z: 0.0,
            },
            orientation: Quat::from_axis_angle([0.0, 0.0, 1.0], std::f32::consts::FRAC_PI_2),
            mesh: Some(Mesh {
                bitmap: "tex_a".into(),
                verts: vec![
                    Vertex {
                        position: Vec3 {
                            x: 0.0,
                            y: 0.0,
                            z: 0.0,
                        },
                        normal: Some(Vec3 {
                            x: 1.0,
                            y: 0.0,
                            z: 0.0,
                        }),
                        ..Default::default()
                    },
                    Vertex {
                        position: Vec3 {
                            x: 1.0,
                            y: 0.0,
                            z: 0.0,
                        },
                        normal: Some(Vec3 {
                            x: 1.0,
                            y: 0.0,
                            z: 0.0,
                        }),
                        ..Default::default()
                    },
                    Vertex {
                        position: Vec3 {
                            x: 0.0,
                            y: 1.0,
                            z: 0.0,
                        },
                        normal: Some(Vec3 {
                            x: 1.0,
                            y: 0.0,
                            z: 0.0,
                        }),
                        ..Default::default()
                    },
                ],
                tverts: vec![
                    Vec2 { x: 0.0, y: 0.0 },
                    Vec2 { x: 1.0, y: 0.0 },
                    Vec2 { x: 0.0, y: 1.0 },
                ],
                faces: vec![Face {
                    v1: 0,
                    v2: 1,
                    v3: 2,
                    t1: 0,
                    t2: 1,
                    t3: 2,
                    ..Default::default()
                }],
                ..Default::default()
            }),
            children: vec![Node {
                kind: NodeKind::Trimesh,
                name: "child".into(),
                position: Vec3 {
                    x: 2.0,
                    y: 0.0,
                    z: 0.0,
                },
                orientation: Quat::default(),
                mesh: Some(Mesh {
                    verts: vec![
                        Vertex {
                            position: Vec3 {
                                x: 0.0,
                                y: 0.0,
                                z: 0.0,
                            },
                            uv: Some(Vec2 { x: 0.5, y: 0.5 }),
                            ..Default::default()
                        },
                        Vertex {
                            position: Vec3 {
                                x: 1.0,
                                y: 0.0,
                                z: 0.0,
                            },
                            uv: Some(Vec2 { x: 1.0, y: 0.5 }),
                            ..Default::default()
                        },
                        Vertex {
                            position: Vec3 {
                                x: 0.0,
                                y: 0.0,
                                z: 1.0,
                            },
                            uv: Some(Vec2 { x: 0.5, y: 1.0 }),
                            ..Default::default()
                        },
                    ],
                    faces: vec![Face {
                        v1: 0,
                        v2: 1,
                        v3: 2,
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
                ..Default::default()
            }],
            ..Default::default()
        };

        let model = Model {
            name: "test_hier".into(),
            root: Some(Box::new(parent)),
            ..Default::default()
        };
        let obj = from_model(&model).unwrap();
        assert!(obj.starts_with("# Exported by kq from Odyssey MDL: test_hier\n"));
        assert!(obj.contains("o parent_mesh\n"));
        assert!(obj.contains("usemtl tex_a\n"));
        assert!(obj.contains("f 1/1/1 2/2/2 3/3/3\n"));
        // Child inherits 90-degree Z rotation -> local (2,0,0) becomes ~(10, 2, 0).
        assert!(obj.contains("o child\n"));
        let child_section = obj.split("o child\n").nth(1).unwrap();
        let first_v: Vec<f32> = child_section
            .lines()
            .find(|l| l.starts_with("v "))
            .unwrap()
            .split_whitespace()
            .skip(1)
            .map(|n| n.parse().unwrap())
            .collect();
        assert!((first_v[0] - 10.0).abs() < 1e-5, "{first_v:?}");
        assert!((first_v[1] - 2.0).abs() < 1e-5, "{first_v:?}");
        assert!(first_v[2].abs() < 1e-5, "{first_v:?}");
        assert!(obj.contains("f 4/4 5/5 6/6\n"));
    }

    #[test]
    fn exports_bwm_grouped_by_material() {
        let bwm = Bwm {
            walkmesh_type: 1,
            adjacency_count: 0,
            relative_hook1: BwmVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            relative_hook2: BwmVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            absolute_hook1: BwmVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            absolute_hook2: BwmVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            position: BwmVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            vertices: vec![
                BwmVec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                BwmVec3 {
                    x: 1.0,
                    y: 0.0,
                    z: 0.0,
                },
                BwmVec3 {
                    x: 0.0,
                    y: 1.0,
                    z: 0.0,
                },
                BwmVec3 {
                    x: 1.0,
                    y: 1.0,
                    z: 0.0,
                },
            ],
            faces: vec![
                BwmFace {
                    vertices: [0, 1, 2],
                    material: 7,
                    transitions: [None; 3],
                },
                BwmFace {
                    vertices: [1, 3, 2],
                    material: 3,
                    transitions: [None; 3],
                },
            ],
        };
        let obj = from_bwm(&bwm, "room_01").unwrap();
        assert!(obj.contains("o room_01\n"));
        assert!(obj.contains("g surface_3\nusemtl surface_3\nf 2 4 3\n"));
        assert!(obj.contains("g surface_7\nusemtl surface_7\nf 1 2 3\n"));
    }

    #[test]
    fn rejects_empty_geometry() {
        assert!(from_model(&Model::default()).is_err());
        let empty = Bwm {
            walkmesh_type: 1,
            adjacency_count: 0,
            relative_hook1: BwmVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            relative_hook2: BwmVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            absolute_hook1: BwmVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            absolute_hook2: BwmVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            position: BwmVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            vertices: vec![],
            faces: vec![],
        };
        assert!(from_bwm(&empty, "empty").is_err());
    }
}
