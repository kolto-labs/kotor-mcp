//! Wavefront OBJ import for static Odyssey models and walkmeshes.
//!
//! Converts plain OBJ geometry (triangles or N-gons, positive or negative
//! indices, optional UVs/normals, `surface_<N>` material groups) into typed
//! authoring inputs for `model-build` and `walkmesh-build`.

use std::collections::HashMap;

use crate::model_build::{MeshVertex, StaticMesh};
use crate::walkmesh::{
    ObjectWalkmeshSource, ObjectWalkmeshTriangle, WalkmeshSource, WalkmeshTriangle,
};
use crate::{EditError, Result};

fn invalid(path: &str, msg: impl Into<String>) -> EditError {
    EditError::InvalidValue {
        path: path.into(),
        expected_type: msg.into(),
    }
}

fn sanitize_resref(raw: &str, fallback: &str) -> String {
    let clean = |s: &str| -> String {
        s.trim()
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' {
                    c.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .take(16)
            .collect()
    };
    let candidate = clean(raw);
    if !candidate.is_empty() && candidate.bytes().any(|b| b.is_ascii_alphanumeric()) {
        candidate
    } else {
        let fb = clean(fallback);
        if fb.is_empty() {
            "mesh".to_string()
        } else {
            fb
        }
    }
}

fn parse_f32_triplet(tokens: &[&str], kind: &str, line_no: usize) -> Result<[f32; 3]> {
    if tokens.len() < 3 {
        return Err(invalid(
            "obj",
            format!("line {line_no}: `{kind}` requires 3 coordinates"),
        ));
    }
    let mut out = [0.0f32; 3];
    for (i, tok) in tokens.iter().take(3).enumerate() {
        let v = tok
            .parse::<f32>()
            .map_err(|_| invalid("obj", format!("line {line_no}: invalid float `{tok}`")))?;
        if !v.is_finite() {
            return Err(invalid("obj", format!("line {line_no}: non-finite float")));
        }
        out[i] = v;
    }
    Ok(out)
}

fn parse_f32_pair(tokens: &[&str], line_no: usize) -> Result<[f32; 2]> {
    if tokens.len() < 2 {
        return Err(invalid(
            "obj",
            format!("line {line_no}: `vt` requires 2 coordinates"),
        ));
    }
    let mut out = [0.0f32; 2];
    for (i, tok) in tokens.iter().take(2).enumerate() {
        let v = tok
            .parse::<f32>()
            .map_err(|_| invalid("obj", format!("line {line_no}: invalid float `{tok}`")))?;
        if !v.is_finite() {
            return Err(invalid("obj", format!("line {line_no}: non-finite float")));
        }
        out[i] = v;
    }
    Ok(out)
}

fn resolve_index(raw: &str, len: usize, kind: &str, line_no: usize) -> Result<usize> {
    let idx: isize = raw.parse().map_err(|_| {
        invalid(
            "obj",
            format!("line {line_no}: invalid {kind} index `{raw}`"),
        )
    })?;
    let resolved = if idx > 0 {
        idx - 1
    } else if idx < 0 {
        len as isize + idx
    } else {
        return Err(invalid(
            "obj",
            format!("line {line_no}: OBJ {kind} index 0 is invalid"),
        ));
    };
    if resolved < 0 || (resolved as usize) >= len {
        return Err(invalid(
            "obj",
            format!("line {line_no}: {kind} index {idx} out of range for {len} entries"),
        ));
    }
    Ok(resolved as usize)
}

type FaceCorner = (usize, Option<usize>, Option<usize>);

fn parse_face_corner(
    token: &str,
    v_len: usize,
    vt_len: usize,
    vn_len: usize,
    line_no: usize,
) -> Result<FaceCorner> {
    let parts: Vec<&str> = token.split('/').collect();
    if parts.is_empty() || parts.len() > 3 || parts[0].is_empty() {
        return Err(invalid(
            "obj",
            format!("line {line_no}: invalid face vertex `{token}`"),
        ));
    }
    let vi = resolve_index(parts[0], v_len, "vertex", line_no)?;
    let ti = match parts.get(1).copied() {
        Some(s) if !s.is_empty() => Some(resolve_index(s, vt_len, "texcoord", line_no)?),
        _ => None,
    };
    let ni = match parts.get(2).copied() {
        Some(s) if !s.is_empty() => Some(resolve_index(s, vn_len, "normal", line_no)?),
        _ => None,
    };
    Ok((vi, ti, ni))
}

fn face_normal(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f32; 3] {
    let ux = b[0] - a[0];
    let uy = b[1] - a[1];
    let uz = b[2] - a[2];
    let vx = c[0] - a[0];
    let vy = c[1] - a[1];
    let vz = c[2] - a[2];
    let nx = uy * vz - uz * vy;
    let ny = uz * vx - ux * vz;
    let nz = ux * vy - uy * vx;
    let len = (nx * nx + ny * ny + nz * nz).sqrt();
    if len > 0.0 && len.is_finite() {
        [nx / len, ny / len, nz / len]
    } else {
        [0.0, 0.0, 1.0]
    }
}

fn parse_surface_material(label: &str) -> Option<u32> {
    let trimmed = label.trim();
    if let Some(rest) = trimmed.strip_prefix("surface_") {
        return rest.parse::<u32>().ok();
    }
    trimmed.parse::<u32>().ok()
}

struct ParsedObj {
    name: Option<String>,
    texture: Option<String>,
    positions: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    normals: Vec<[f32; 3]>,
    faces: Vec<(u32, [FaceCorner; 3])>,
}

fn parse_obj(text: &str) -> Result<ParsedObj> {
    let mut name = None;
    let mut texture = None;
    let mut current_material: u32 = 1;
    let mut positions = Vec::new();
    let mut uvs = Vec::new();
    let mut normals = Vec::new();
    let mut faces = Vec::new();

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_ascii_whitespace();
        let Some(cmd) = parts.next() else {
            continue;
        };
        let rest: Vec<&str> = parts.collect();
        match cmd {
            "v" => positions.push(parse_f32_triplet(&rest, "v", line_no)?),
            "vt" => uvs.push(parse_f32_pair(&rest, line_no)?),
            "vn" => normals.push(parse_f32_triplet(&rest, "vn", line_no)?),
            "o" if name.is_none() && !rest.is_empty() => {
                name = Some(rest.join("_"));
            }
            "usemtl" if !rest.is_empty() => {
                let mat_label = rest.join("_");
                if texture.is_none() {
                    texture = Some(mat_label.clone());
                }
                if let Some(m) = parse_surface_material(&mat_label) {
                    current_material = m;
                }
            }
            "g" if !rest.is_empty() => {
                if let Some(m) = parse_surface_material(&rest.join("_")) {
                    current_material = m;
                }
            }
            "f" => {
                if rest.len() < 3 {
                    return Err(invalid(
                        "obj",
                        format!("line {line_no}: face requires at least 3 vertices"),
                    ));
                }
                let mut corners = Vec::with_capacity(rest.len());
                for tok in &rest {
                    corners.push(parse_face_corner(
                        tok,
                        positions.len(),
                        uvs.len(),
                        normals.len(),
                        line_no,
                    )?);
                }
                for i in 1..corners.len() - 1 {
                    faces.push((current_material, [corners[0], corners[i], corners[i + 1]]));
                }
            }
            _ => {}
        }
    }

    if faces.is_empty() {
        return Err(invalid("obj", "at least one face triangle"));
    }
    Ok(ParsedObj {
        name,
        texture,
        positions,
        uvs,
        normals,
        faces,
    })
}

/// Convert Wavefront OBJ text into a single static Odyssey mesh input.
pub fn static_mesh_from_obj(text: &str, fallback_name: &str) -> Result<StaticMesh> {
    let parsed = parse_obj(text)?;
    let name = sanitize_resref(
        parsed.name.as_deref().unwrap_or(fallback_name),
        fallback_name,
    );
    let texture = sanitize_resref(
        parsed.texture.as_deref().unwrap_or("placeholder"),
        "placeholder",
    );

    type VertexKey = (usize, Option<usize>, Option<usize>, Option<[u32; 3]>);
    let mut vertices: Vec<MeshVertex> = Vec::new();
    let mut triangles: Vec<[u16; 3]> = Vec::with_capacity(parsed.faces.len());
    let mut remap: HashMap<VertexKey, u16> = HashMap::new();

    for (_, corners) in parsed.faces {
        let computed = face_normal(
            parsed.positions[corners[0].0],
            parsed.positions[corners[1].0],
            parsed.positions[corners[2].0],
        );
        let mut tri = [0u16; 3];
        for (slot, (vi, ti, ni)) in corners.into_iter().enumerate() {
            let norm_key = if ni.is_none() {
                Some([
                    computed[0].to_bits(),
                    computed[1].to_bits(),
                    computed[2].to_bits(),
                ])
            } else {
                None
            };
            let key = (vi, ti, ni, norm_key);
            let out_idx = if let Some(&existing) = remap.get(&key) {
                existing
            } else {
                let next = u16::try_from(vertices.len()).map_err(|_| {
                    invalid("obj", "at most 65535 unique vertices for static MDL mesh")
                })?;
                vertices.push(MeshVertex {
                    position: parsed.positions[vi],
                    normal: ni.map(|i| parsed.normals[i]).unwrap_or(computed),
                    uv: ti.map(|i| parsed.uvs[i]).unwrap_or([0.0, 0.0]),
                });
                remap.insert(key, next);
                next
            };
            tri[slot] = out_idx;
        }
        triangles.push(tri);
    }

    Ok(StaticMesh {
        name,
        texture,
        vertices,
        triangles,
        lightmap: None,
    })
}

/// Convert Wavefront OBJ text into an area walkmesh (`.wok`) authoring source.
pub fn walkmesh_from_obj(text: &str) -> Result<WalkmeshSource> {
    let parsed = parse_obj(text)?;
    let triangles = parsed
        .faces
        .into_iter()
        .map(|(material, [a, b, c])| WalkmeshTriangle {
            vertices: [a.0 as u32, b.0 as u32, c.0 as u32],
            material,
            walkable: None,
            transitions: [None; 3],
        })
        .collect();
    Ok(WalkmeshSource {
        vertices: parsed.positions,
        triangles,
        position: [0.0; 3],
    })
}

/// Convert Wavefront OBJ text into an object walkmesh (`.dwk`/`.pwk`) authoring source.
pub fn object_walkmesh_from_obj(text: &str) -> Result<ObjectWalkmeshSource> {
    let parsed = parse_obj(text)?;
    let triangles = parsed
        .faces
        .into_iter()
        .map(|(material, [a, b, c])| ObjectWalkmeshTriangle {
            vertices: [a.0 as u32, b.0 as u32, c.0 as u32],
            material,
        })
        .collect();
    Ok(ObjectWalkmeshSource {
        vertices: parsed.positions,
        triangles,
        relative_hooks: [[0.0; 3]; 2],
        absolute_hooks: [[0.0; 3]; 2],
        position: [0.0; 3],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_quad_with_negative_indices_and_missing_normals() {
        let obj = "\
o My Cool Room Name Exceeding Sixteen Chars
usemtl Floor_Tex
v 0 0 0
v 2 0 0
v 2 2 0
v 0 2 0
vt 0 0
vt 1 0
vt 1 1
vt 0 1
f -4/-4 -3/-3 -2/-2 -1/-1
";
        let mesh = static_mesh_from_obj(obj, "fallback").unwrap();
        assert_eq!(mesh.name, "my_cool_room_nam");
        assert_eq!(mesh.texture, "floor_tex");
        assert_eq!(mesh.vertices.len(), 4);
        assert_eq!(mesh.triangles.len(), 2);
        assert_eq!(mesh.triangles, vec![[0, 1, 2], [0, 2, 3]]);
        assert!((mesh.vertices[0].normal[2] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn imports_walkmesh_and_object_walkmesh_material_groups() {
        let obj = "\
v 0 0 0
v 1 0 0
v 0 1 0
v 1 1 0
g surface_7
usemtl surface_7
f 1 2 3
g surface_3
usemtl surface_3
f 2 4 3
";
        let wok = walkmesh_from_obj(obj).unwrap();
        assert_eq!(wok.vertices.len(), 4);
        assert_eq!(wok.triangles.len(), 2);
        assert_eq!(wok.triangles[0].material, 7);
        assert_eq!(wok.triangles[1].material, 3);
        assert!(!wok.encode().unwrap().is_empty());

        let pwk = object_walkmesh_from_obj(obj).unwrap();
        assert_eq!(pwk.triangles[0].material, 7);
        assert!(!pwk.encode().unwrap().is_empty());
    }

    #[test]
    fn rejects_empty_or_out_of_bounds_obj() {
        assert!(static_mesh_from_obj("v 0 0 0\n", "bad").is_err());
        assert!(static_mesh_from_obj("v 0 0 0\nf 1 2 3\n", "bad").is_err());
        assert!(walkmesh_from_obj("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 0 1 2\n").is_err());
    }
}
