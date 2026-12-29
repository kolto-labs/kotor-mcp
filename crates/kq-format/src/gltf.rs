//! Dependency-free glTF 2.0 and GLB v2 export for Odyssey models and walkmeshes.
//!
//! Exports right-handed geometry matching Blender, Godot, Unity, and Unreal
//! glTF 2.0 loaders without introducing any new external crates.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use serde_json::{json, Value};

use crate::bwm::Bwm;
use crate::error::{FormatError, Result};
use crate::mdl::{Model, Node, Quat, Vec3};

const ARRAY_BUFFER: u32 = 34962;
const ELEMENT_ARRAY_BUFFER: u32 = 34963;
const COMPONENT_FLOAT: u32 = 5126;
const COMPONENT_UINT: u32 = 5125;

fn normalize_quat(q: Quat) -> [f32; 4] {
    let len = (q.x * q.x + q.y * q.y + q.z * q.z + q.w * q.w).sqrt();
    if len == 0.0 || !len.is_finite() {
        [0.0, 0.0, 0.0, 1.0]
    } else {
        [q.x / len, q.y / len, q.z / len, q.w / len]
    }
}

fn sanitize_label(raw: &str, fallback: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

struct BinBuilder {
    bytes: Vec<u8>,
    buffer_views: Vec<Value>,
    accessors: Vec<Value>,
}

impl BinBuilder {
    fn new() -> Self {
        Self {
            bytes: Vec::new(),
            buffer_views: Vec::new(),
            accessors: Vec::new(),
        }
    }

    fn align4(&mut self) {
        while self.bytes.len() % 4 != 0 {
            self.bytes.push(0);
        }
    }

    fn push_vec3(&mut self, values: &[[f32; 3]], with_bounds: bool) -> usize {
        self.align4();
        let offset = self.bytes.len();
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for v in values {
            for i in 0..3 {
                min[i] = min[i].min(v[i]);
                max[i] = max[i].max(v[i]);
                self.bytes.extend_from_slice(&v[i].to_le_bytes());
            }
        }
        let byte_len = self.bytes.len() - offset;
        let bv = self.buffer_views.len();
        self.buffer_views.push(json!({
            "buffer": 0,
            "byteOffset": offset,
            "byteLength": byte_len,
            "target": ARRAY_BUFFER,
        }));
        let acc = self.accessors.len();
        let mut obj = json!({
            "bufferView": bv,
            "componentType": COMPONENT_FLOAT,
            "count": values.len(),
            "type": "VEC3",
        });
        if with_bounds && !values.is_empty() {
            obj["min"] = json!(min);
            obj["max"] = json!(max);
        }
        self.accessors.push(obj);
        acc
    }

    fn push_vec2(&mut self, values: &[[f32; 2]]) -> usize {
        self.align4();
        let offset = self.bytes.len();
        for v in values {
            for &coord in v {
                self.bytes.extend_from_slice(&coord.to_le_bytes());
            }
        }
        let byte_len = self.bytes.len() - offset;
        let bv = self.buffer_views.len();
        self.buffer_views.push(json!({
            "buffer": 0,
            "byteOffset": offset,
            "byteLength": byte_len,
            "target": ARRAY_BUFFER,
        }));
        let acc = self.accessors.len();
        self.accessors.push(json!({
            "bufferView": bv,
            "componentType": COMPONENT_FLOAT,
            "count": values.len(),
            "type": "VEC2",
        }));
        acc
    }

    fn push_u32_indices(&mut self, values: &[u32]) -> usize {
        self.align4();
        let offset = self.bytes.len();
        for &idx in values {
            self.bytes.extend_from_slice(&idx.to_le_bytes());
        }
        let byte_len = self.bytes.len() - offset;
        let bv = self.buffer_views.len();
        self.buffer_views.push(json!({
            "buffer": 0,
            "byteOffset": offset,
            "byteLength": byte_len,
            "target": ELEMENT_ARRAY_BUFFER,
        }));
        let acc = self.accessors.len();
        self.accessors.push(json!({
            "bufferView": bv,
            "componentType": COMPONENT_UINT,
            "count": values.len(),
            "type": "SCALAR",
        }));
        acc
    }
}

struct GltfBuilder {
    bin: BinBuilder,
    nodes: Vec<Value>,
    meshes: Vec<Value>,
    materials: Vec<Value>,
    material_index: HashMap<String, usize>,
}

impl GltfBuilder {
    fn new() -> Self {
        Self {
            bin: BinBuilder::new(),
            nodes: Vec::new(),
            meshes: Vec::new(),
            materials: Vec::new(),
            material_index: HashMap::new(),
        }
    }

    fn intern_material(&mut self, name: &str) -> usize {
        let key = name.trim().to_string();
        if let Some(&idx) = self.material_index.get(&key) {
            return idx;
        }
        let idx = self.materials.len();
        self.materials.push(json!({ "name": key }));
        self.material_index.insert(key, idx);
        idx
    }

    fn push_model_node(&mut self, node: &Node) -> Result<usize> {
        let node_idx = self.nodes.len();
        self.nodes.push(Value::Null);

        let mut mesh_primitives = Vec::new();
        if let Some(mesh) = &node.mesh {
            if !mesh.verts.is_empty() && !mesh.faces.is_empty() {
                let use_tverts = !mesh.tverts.is_empty();
                let use_vert_uv = !use_tverts && mesh.verts.iter().any(|v| v.uv.is_some());
                let has_normals = mesh.verts.iter().any(|v| v.normal.is_some());
                let v_len = mesh.verts.len();

                let mut positions: Vec<[f32; 3]> = Vec::new();
                let mut normals: Vec<[f32; 3]> = Vec::new();
                let mut uvs: Vec<[f32; 2]> = Vec::new();
                let mut indices: Vec<u32> = Vec::new();
                let mut remap: HashMap<(usize, Option<usize>), u32> = HashMap::new();

                for face in &mesh.faces {
                    let vis = [face.v1, face.v2, face.v3];
                    let tis = [face.t1, face.t2, face.t3];
                    for corner in 0..3 {
                        let vi = vis[corner];
                        if vi < 0 || (vi as usize) >= v_len {
                            return Err(FormatError::Malformed {
                                path: PathBuf::from(&node.name),
                                message: format!(
                                    "mesh face vertex index {vi} out of range (0..{v_len})"
                                ),
                            });
                        }
                        let vi = vi as usize;
                        let ti_opt = if use_tverts {
                            let ti = tis[corner];
                            if ti >= 0 && (ti as usize) < mesh.tverts.len() {
                                Some(ti as usize)
                            } else {
                                None
                            }
                        } else if use_vert_uv {
                            Some(vi)
                        } else {
                            None
                        };

                        let key = (vi, ti_opt);
                        let out_idx = if let Some(&existing) = remap.get(&key) {
                            existing
                        } else {
                            let next = positions.len() as u32;
                            let v = &mesh.verts[vi];
                            positions.push([v.position.x, v.position.y, v.position.z]);
                            if has_normals {
                                let n = v.normal.unwrap_or(Vec3 {
                                    x: 0.0,
                                    y: 0.0,
                                    z: 1.0,
                                });
                                normals.push([n.x, n.y, n.z]);
                            }
                            if use_tverts || use_vert_uv {
                                let uv = if use_tverts {
                                    ti_opt.map(|i| mesh.tverts[i]).unwrap_or_default()
                                } else {
                                    v.uv.unwrap_or_default()
                                };
                                uvs.push([uv.x, uv.y]);
                            }
                            remap.insert(key, next);
                            next
                        };
                        indices.push(out_idx);
                    }
                }

                let pos_acc = self.bin.push_vec3(&positions, true);
                let idx_acc = self.bin.push_u32_indices(&indices);
                let mut attrs = json!({ "POSITION": pos_acc });
                if has_normals {
                    attrs["NORMAL"] = json!(self.bin.push_vec3(&normals, false));
                }
                if use_tverts || use_vert_uv {
                    attrs["TEXCOORD_0"] = json!(self.bin.push_vec2(&uvs));
                }
                let mut prim = json!({
                    "attributes": attrs,
                    "indices": idx_acc,
                });
                let bitmap = mesh.bitmap.trim();
                if !bitmap.is_empty() && !bitmap.eq_ignore_ascii_case("null") {
                    prim["material"] = json!(self.intern_material(bitmap));
                }
                mesh_primitives.push(prim);
            }
        }

        if let Some(saber) = &node.saber {
            if !saber.vertices.is_empty() && !saber.triangles.is_empty() {
                let v_len = saber.vertices.len();
                let positions: Vec<[f32; 3]> = saber
                    .vertices
                    .iter()
                    .map(|v| [v.position.x, v.position.y, v.position.z])
                    .collect();
                let has_normals = saber.vertices.iter().any(|v| v.normal.is_some());
                let has_uv = saber.vertices.iter().any(|v| v.uv.is_some());
                let mut indices = Vec::with_capacity(saber.triangles.len() * 3);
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
                        indices.push(u32::from(idx));
                    }
                }
                let pos_acc = self.bin.push_vec3(&positions, true);
                let idx_acc = self.bin.push_u32_indices(&indices);
                let mut attrs = json!({ "POSITION": pos_acc });
                if has_normals {
                    let norms: Vec<[f32; 3]> = saber
                        .vertices
                        .iter()
                        .map(|v| {
                            let n = v.normal.unwrap_or(Vec3 {
                                x: 0.0,
                                y: 0.0,
                                z: 1.0,
                            });
                            [n.x, n.y, n.z]
                        })
                        .collect();
                    attrs["NORMAL"] = json!(self.bin.push_vec3(&norms, false));
                }
                if has_uv {
                    let uvs: Vec<[f32; 2]> = saber
                        .vertices
                        .iter()
                        .map(|v| {
                            let uv = v.uv.unwrap_or_default();
                            [uv.x, uv.y]
                        })
                        .collect();
                    attrs["TEXCOORD_0"] = json!(self.bin.push_vec2(&uvs));
                }
                mesh_primitives.push(json!({
                    "attributes": attrs,
                    "indices": idx_acc,
                }));
            }
        }

        let mut child_indices = Vec::with_capacity(node.children.len());
        for child in &node.children {
            child_indices.push(self.push_model_node(child)?);
        }

        let mut gltf_node = json!({
            "name": sanitize_label(&node.name, "node"),
        });
        if node.position.x != 0.0 || node.position.y != 0.0 || node.position.z != 0.0 {
            gltf_node["translation"] = json!([node.position.x, node.position.y, node.position.z]);
        }
        let rot = normalize_quat(node.orientation);
        if rot != [0.0, 0.0, 0.0, 1.0] {
            gltf_node["rotation"] = json!(rot);
        }
        if !mesh_primitives.is_empty() {
            let mesh_idx = self.meshes.len();
            self.meshes.push(json!({
                "name": sanitize_label(&node.name, "mesh"),
                "primitives": mesh_primitives,
            }));
            gltf_node["mesh"] = json!(mesh_idx);
        }
        if !child_indices.is_empty() {
            gltf_node["children"] = json!(child_indices);
        }
        self.nodes[node_idx] = gltf_node;
        Ok(node_idx)
    }

    fn finish(self, root_idx: usize, embed_uri: bool) -> (Value, Vec<u8>) {
        let byte_len = self.bin.bytes.len();
        let buffer = if embed_uri {
            json!({
                "byteLength": byte_len,
                "uri": format!("data:application/octet-stream;base64,{}", BASE64.encode(&self.bin.bytes)),
            })
        } else {
            json!({ "byteLength": byte_len })
        };
        let mut doc = json!({
            "asset": {
                "version": "2.0",
                "generator": "kq (kolto-labs/kotor-mcp)",
            },
            "scene": 0,
            "scenes": [{ "nodes": [root_idx] }],
            "nodes": self.nodes,
            "meshes": self.meshes,
            "bufferViews": self.bin.buffer_views,
            "accessors": self.bin.accessors,
            "buffers": [buffer],
        });
        if !self.materials.is_empty() {
            doc["materials"] = json!(self.materials);
        }
        (doc, self.bin.bytes)
    }
}

fn build_model(model: &Model, embed_uri: bool) -> Result<(Value, Vec<u8>)> {
    let Some(root) = &model.root else {
        return Err(FormatError::Malformed {
            path: PathBuf::from(&model.name),
            message: "model contains no exportable mesh triangles".into(),
        });
    };
    let mut builder = GltfBuilder::new();
    let root_idx = builder.push_model_node(root)?;
    if builder.meshes.is_empty() {
        return Err(FormatError::Malformed {
            path: PathBuf::from(&model.name),
            message: "model contains no exportable mesh triangles".into(),
        });
    }
    Ok(builder.finish(root_idx, embed_uri))
}

fn build_bwm(bwm: &Bwm, name: &str, embed_uri: bool) -> Result<(Value, Vec<u8>)> {
    if bwm.vertices.is_empty() || bwm.faces.is_empty() {
        return Err(FormatError::Malformed {
            path: PathBuf::from(name),
            message: "walkmesh contains no exportable triangles".into(),
        });
    }
    let mut builder = GltfBuilder::new();
    let positions: Vec<[f32; 3]> = bwm.vertices.iter().map(|v| [v.x, v.y, v.z]).collect();
    let pos_acc = builder.bin.push_vec3(&positions, true);

    let v_len = bwm.vertices.len() as u32;
    let mut by_material: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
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
            .extend(face.vertices);
    }

    let mut primitives = Vec::with_capacity(by_material.len());
    for (mat, indices) in by_material {
        let idx_acc = builder.bin.push_u32_indices(&indices);
        let mat_idx = builder.intern_material(&format!("surface_{mat}"));
        primitives.push(json!({
            "attributes": { "POSITION": pos_acc },
            "indices": idx_acc,
            "material": mat_idx,
        }));
    }

    let label = sanitize_label(name, "walkmesh");
    builder.meshes.push(json!({
        "name": label,
        "primitives": primitives,
    }));
    builder.nodes.push(json!({
        "name": label,
        "mesh": 0,
    }));
    Ok(builder.finish(0, embed_uri))
}

fn encode_json(doc: &Value) -> Result<String> {
    let mut text = serde_json::to_string_pretty(doc).map_err(|e| FormatError::Malformed {
        path: PathBuf::from("<gltf>"),
        message: format!("serializing glTF JSON: {e}"),
    })?;
    text.push('\n');
    Ok(text)
}

fn encode_glb(doc: &Value, mut bin: Vec<u8>) -> Result<Vec<u8>> {
    let mut json_bytes = serde_json::to_vec(doc).map_err(|e| FormatError::Malformed {
        path: PathBuf::from("<glb>"),
        message: format!("serializing GLB JSON chunk: {e}"),
    })?;
    while json_bytes.len() % 4 != 0 {
        json_bytes.push(b' ');
    }
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let total_len = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let total_u32 = u32::try_from(total_len).map_err(|_| FormatError::Malformed {
        path: PathBuf::from("<glb>"),
        message: "GLB container exceeds 4 GiB limit".into(),
    })?;
    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&total_u32.to_le_bytes());
    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&json_bytes);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    Ok(out)
}

/// Export an Odyssey [`Model`] as self-contained glTF 2.0 JSON (embedded data URI buffer).
pub fn from_model_gltf(model: &Model) -> Result<String> {
    let (doc, _) = build_model(model, true)?;
    encode_json(&doc)
}

/// Export an Odyssey [`Model`] as binary GLB v2.
pub fn from_model_glb(model: &Model) -> Result<Vec<u8>> {
    let (doc, bin) = build_model(model, false)?;
    encode_glb(&doc, bin)
}

/// Export an Odyssey [`Bwm`] walkmesh as self-contained glTF 2.0 JSON.
pub fn from_bwm_gltf(bwm: &Bwm, name: &str) -> Result<String> {
    let (doc, _) = build_bwm(bwm, name, true)?;
    encode_json(&doc)
}

/// Export an Odyssey [`Bwm`] walkmesh as binary GLB v2.
pub fn from_bwm_glb(bwm: &Bwm, name: &str) -> Result<Vec<u8>> {
    let (doc, bin) = build_bwm(bwm, name, false)?;
    encode_glb(&doc, bin)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bwm::{Face as BwmFace, Vec3 as BwmVec3};
    use crate::mdl::{Face, Mesh, NodeKind, Vec2, Vertex};

    fn sample_model() -> Model {
        Model {
            name: "sample".into(),
            root: Some(Box::new(Node {
                kind: NodeKind::Dummy,
                name: "root".into(),
                children: vec![Node {
                    kind: NodeKind::Trimesh,
                    name: "quad".into(),
                    position: Vec3 {
                        x: 1.0,
                        y: 2.0,
                        z: 3.0,
                    },
                    orientation: Quat::from_axis_angle(
                        [0.0, 0.0, 1.0],
                        std::f32::consts::FRAC_PI_2,
                    ),
                    mesh: Some(Mesh {
                        bitmap: "floor_tex".into(),
                        verts: vec![
                            Vertex {
                                position: Vec3 {
                                    x: 0.0,
                                    y: 0.0,
                                    z: 0.0,
                                },
                                normal: Some(Vec3 {
                                    x: 0.0,
                                    y: 0.0,
                                    z: 1.0,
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
                                    x: 0.0,
                                    y: 0.0,
                                    z: 1.0,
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
                                    x: 0.0,
                                    y: 0.0,
                                    z: 1.0,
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
                    ..Default::default()
                }],
                ..Default::default()
            })),
            ..Default::default()
        }
    }

    #[test]
    fn exports_model_gltf_and_glb_v2() {
        let model = sample_model();
        let gltf_text = from_model_gltf(&model).unwrap();
        let doc: Value = serde_json::from_str(&gltf_text).unwrap();
        assert_eq!(doc["asset"]["version"], "2.0");
        assert_eq!(doc["nodes"].as_array().unwrap().len(), 2);
        assert_eq!(doc["nodes"][0]["children"], json!([1]));
        assert_eq!(doc["nodes"][1]["translation"], json!([1.0, 2.0, 3.0]));
        assert_eq!(doc["materials"][0]["name"], "floor_tex");
        assert_eq!(doc["accessors"][0]["min"], json!([0.0, 0.0, 0.0]));
        assert_eq!(doc["accessors"][0]["max"], json!([1.0, 1.0, 0.0]));

        let uri = doc["buffers"][0]["uri"].as_str().unwrap();
        let b64 = uri
            .strip_prefix("data:application/octet-stream;base64,")
            .unwrap();
        assert_eq!(
            BASE64.decode(b64).unwrap().len() as u64,
            doc["buffers"][0]["byteLength"].as_u64().unwrap()
        );

        let glb = from_model_glb(&model).unwrap();
        assert_eq!(&glb[0..4], b"glTF");
        assert_eq!(u32::from_le_bytes(glb[4..8].try_into().unwrap()), 2);
        assert_eq!(
            u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize,
            glb.len()
        );
        let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        assert_eq!(&glb[16..20], b"JSON");
        let glb_doc: Value = serde_json::from_slice(&glb[20..20 + json_len]).unwrap();
        assert_eq!(glb_doc["asset"]["version"], "2.0");
        assert!(glb_doc["buffers"][0].get("uri").is_none());
        let bin_hdr = 20 + json_len;
        let bin_len = u32::from_le_bytes(glb[bin_hdr..bin_hdr + 4].try_into().unwrap()) as usize;
        assert_eq!(&glb[bin_hdr + 4..bin_hdr + 8], b"BIN\0");
        assert_eq!(bin_hdr + 8 + bin_len, glb.len());
    }

    #[test]
    fn exports_bwm_grouped_primitives() {
        let zero = BwmVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let bwm = Bwm {
            walkmesh_type: 1,
            adjacency_count: 0,
            relative_hook1: zero,
            relative_hook2: zero,
            absolute_hook1: zero,
            absolute_hook2: zero,
            position: zero,
            vertices: vec![
                zero,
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
        let doc: Value = serde_json::from_str(&from_bwm_gltf(&bwm, "room_01").unwrap()).unwrap();
        assert_eq!(doc["materials"][0]["name"], "surface_3");
        assert_eq!(doc["materials"][1]["name"], "surface_7");
        assert_eq!(doc["meshes"][0]["primitives"].as_array().unwrap().len(), 2);

        let glb = from_bwm_glb(&bwm, "room_01").unwrap();
        assert_eq!(&glb[0..4], b"glTF");
    }

    #[test]
    fn rejects_empty_geometry() {
        assert!(from_model_gltf(&Model::default()).is_err());
        assert!(from_model_glb(&Model::default()).is_err());
        let zero = BwmVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let empty = Bwm {
            walkmesh_type: 1,
            adjacency_count: 0,
            relative_hook1: zero,
            relative_hook2: zero,
            absolute_hook1: zero,
            absolute_hook2: zero,
            position: zero,
            vertices: vec![],
            faces: vec![],
        };
        assert!(from_bwm_gltf(&empty, "empty").is_err());
        assert!(from_bwm_glb(&empty, "empty").is_err());
    }
}
