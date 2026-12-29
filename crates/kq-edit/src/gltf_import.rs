//! Self-contained glTF 2.0 and binary GLB v2 import for static Odyssey models
//! and walkmeshes.
//!
//! Decodes embedded `data:...;base64,` `.gltf` buffers and GLB v2 `BIN\0`
//! chunks with strict bounds, stride, component-type, mode, and finiteness
//! checks. Zero new external crates are required.

use std::borrow::Cow;
use std::collections::HashMap;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use serde_json::Value;

use crate::model_build::{MeshVertex, StaticMesh};
use crate::walkmesh::{
    ObjectWalkmeshSource, ObjectWalkmeshTriangle, WalkmeshSource, WalkmeshTriangle,
};
use crate::{EditError, Result};

const GLB_MAGIC: &[u8; 4] = b"glTF";
const GLB_VERSION: u32 = 2;
const GLB_CHUNK_JSON: u32 = 0x4E4F_534A; // "JSON"
const GLB_CHUNK_BIN: u32 = 0x004E_4942; // "BIN\0"

const MODE_TRIANGLES: u64 = 4;

const COMPONENT_UNSIGNED_BYTE: u64 = 5121;
const COMPONENT_UNSIGNED_SHORT: u64 = 5123;
const COMPONENT_UNSIGNED_INT: u64 = 5125;
const COMPONENT_FLOAT: u64 = 5126;

const MAX_BUFFER_BYTES: usize = 256 * 1024 * 1024;
const MAX_BASE64_LEN: usize = (MAX_BUFFER_BYTES / 3 + 2) * 4;
const MAX_ACCESSOR_COUNT: usize = 16 * 1024 * 1024;
const MAX_STATIC_MESH_VERTICES: usize = u16::MAX as usize;

fn invalid(path: &str, msg: impl Into<String>) -> EditError {
    EditError::InvalidValue {
        path: path.into(),
        expected_type: msg.into(),
    }
}

fn is_valid_resref(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 16
        && raw.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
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

fn parse_u32_le(bytes: &[u8], offset: usize, label: &str) -> Result<u32> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| invalid(label, "offset overflow"))?;
    let slice = bytes
        .get(offset..end)
        .ok_or_else(|| invalid(label, "unexpected end of GLB input"))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn parse_f32_le(bytes: &[u8], offset: usize, label: &str) -> Result<f32> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| invalid(label, "offset overflow"))?;
    let slice = bytes
        .get(offset..end)
        .ok_or_else(|| invalid(label, "unexpected end of buffer"))?;
    let value = f32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]);
    if !value.is_finite() {
        return Err(invalid(label, "finite f32 value"));
    }
    Ok(value)
}

fn parse_u16_le(bytes: &[u8], offset: usize, label: &str) -> Result<u16> {
    let end = offset
        .checked_add(2)
        .ok_or_else(|| invalid(label, "offset overflow"))?;
    let slice = bytes
        .get(offset..end)
        .ok_or_else(|| invalid(label, "unexpected end of buffer"))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

struct GlbContainer<'a> {
    json: &'a [u8],
    bin: Option<&'a [u8]>,
}

fn parse_glb(bytes: &[u8]) -> Result<GlbContainer<'_>> {
    if bytes.len() < 12 {
        return Err(invalid("glb", "GLB header (at least 12 bytes)"));
    }
    if &bytes[0..4] != GLB_MAGIC {
        return Err(invalid("glb", "GLB magic header `glTF`"));
    }
    let version = parse_u32_le(bytes, 4, "glb.version")?;
    if version != GLB_VERSION {
        return Err(invalid(
            "glb.version",
            format!("GLB version 2 (got {version})"),
        ));
    }
    let total_len = usize::try_from(parse_u32_le(bytes, 8, "glb.length")?)
        .map_err(|_| invalid("glb.length", "length fits in usize"))?;
    if total_len != bytes.len() {
        return Err(invalid(
            "glb.length",
            format!(
                "GLB total length {total_len} matching actual input length {}",
                bytes.len()
            ),
        ));
    }

    let mut offset = 12usize;
    let mut json_chunk: Option<&[u8]> = None;
    let mut bin_chunk: Option<&[u8]> = None;

    while offset < total_len {
        let chunk_len = usize::try_from(parse_u32_le(bytes, offset, "glb.chunk.length")?)
            .map_err(|_| invalid("glb.chunk.length", "chunk length fits in usize"))?;
        let chunk_type = parse_u32_le(bytes, offset + 4, "glb.chunk.type")?;
        if chunk_len % 4 != 0 {
            return Err(invalid(
                "glb.chunk.length",
                format!("4-byte aligned chunk length (got {chunk_len})"),
            ));
        }
        let data_start = offset
            .checked_add(8)
            .ok_or_else(|| invalid("glb.chunk", "chunk offset overflow"))?;
        let data_end = data_start
            .checked_add(chunk_len)
            .ok_or_else(|| invalid("glb.chunk", "chunk end overflow"))?;
        if data_end > total_len {
            return Err(invalid(
                "glb.chunk.length",
                format!("chunk ending at {data_end} within GLB length {total_len}"),
            ));
        }
        let payload = &bytes[data_start..data_end];
        if offset == 12 {
            if chunk_type != GLB_CHUNK_JSON {
                return Err(invalid(
                    "glb.chunk.type",
                    "first GLB chunk must be `JSON` (0x4E4F534A)",
                ));
            }
            json_chunk = Some(payload);
        } else {
            match chunk_type {
                GLB_CHUNK_JSON => {
                    return Err(invalid("glb.chunk.type", "single JSON chunk"));
                }
                GLB_CHUNK_BIN => {
                    if bin_chunk.is_some() {
                        return Err(invalid("glb.chunk.type", "single BIN chunk"));
                    }
                    bin_chunk = Some(payload);
                }
                _ => {
                    // Per glTF 2.0 spec, unknown chunk types are ignored safely.
                }
            }
        }
        offset = data_end;
    }

    let json = json_chunk.ok_or_else(|| invalid("glb", "JSON chunk"))?;
    Ok(GlbContainer {
        json,
        bin: bin_chunk,
    })
}

fn decode_data_uri(uri: &str, path: &str) -> Result<Vec<u8>> {
    let Some(rest) = uri.strip_prefix("data:") else {
        return Err(invalid(
            path,
            format!("self-contained `data:...;base64,` URI (external URI not supported: `{uri}`)"),
        ));
    };
    let Some((_, b64)) = rest.split_once(";base64,") else {
        return Err(invalid(
            path,
            "base64-encoded `data:...;base64,` buffer URI",
        ));
    };
    if b64.len() > MAX_BASE64_LEN {
        return Err(invalid(
            path,
            format!("buffer URI length within limit ({MAX_BASE64_LEN} bytes)"),
        ));
    }
    BASE64
        .decode(b64)
        .map_err(|e| invalid(path, format!("valid base64 buffer payload: {e}")))
}

struct ParsedGltf<'a> {
    doc: Value,
    buffers: Vec<Cow<'a, [u8]>>,
}

fn parse_doc<'a>(
    json_bytes: &[u8],
    glb_bin: Option<&'a [u8]>,
    label: &str,
) -> Result<ParsedGltf<'a>> {
    let doc: Value = serde_json::from_slice(json_bytes)
        .map_err(|e| invalid(label, format!("valid glTF 2.0 JSON: {e}")))?;
    let root = doc
        .as_object()
        .ok_or_else(|| invalid(label, "JSON object root"))?;
    let version = root
        .get("asset")
        .and_then(Value::as_object)
        .and_then(|a| a.get("version"))
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("asset.version", "string `\"2.0\"`"))?;
    if version != "2.0" {
        return Err(invalid(
            "asset.version",
            format!("glTF version `\"2.0\"` (got `{version}`)"),
        ));
    }

    let raw_buffers = root
        .get("buffers")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("buffers", "non-empty array"))?;
    if raw_buffers.is_empty() {
        return Err(invalid("buffers", "at least one buffer"));
    }

    let mut buffers = Vec::with_capacity(raw_buffers.len());
    for (idx, buf_val) in raw_buffers.iter().enumerate() {
        let path = format!("buffers[{idx}]");
        let buf_obj = buf_val
            .as_object()
            .ok_or_else(|| invalid(&path, "buffer object"))?;
        let declared_u64 = buf_obj
            .get("byteLength")
            .and_then(Value::as_u64)
            .ok_or_else(|| invalid(&format!("{path}.byteLength"), "non-negative integer"))?;
        let declared_len = usize::try_from(declared_u64)
            .map_err(|_| invalid(&format!("{path}.byteLength"), "length fits in usize"))?;
        if declared_len > MAX_BUFFER_BYTES {
            return Err(invalid(
                &format!("{path}.byteLength"),
                format!("buffer length at most {MAX_BUFFER_BYTES} bytes (got {declared_len})"),
            ));
        }

        let data = match buf_obj.get("uri") {
            Some(uri_val) => {
                let uri = uri_val
                    .as_str()
                    .ok_or_else(|| invalid(&format!("{path}.uri"), "string data URI"))?;
                let mut decoded = decode_data_uri(uri, &format!("{path}.uri"))?;
                if decoded.len() < declared_len {
                    return Err(invalid(
                        &format!("{path}.byteLength"),
                        format!(
                            "decoded buffer of at least {declared_len} bytes (got {})",
                            decoded.len()
                        ),
                    ));
                }
                decoded.truncate(declared_len);
                Cow::Owned(decoded)
            }
            None => {
                if idx == 0 {
                    if let Some(bin) = glb_bin {
                        if bin.len() < declared_len {
                            return Err(invalid(
                                &format!("{path}.byteLength"),
                                format!(
                                    "GLB BIN chunk of at least {declared_len} bytes (got {})",
                                    bin.len()
                                ),
                            ));
                        }
                        Cow::Borrowed(&bin[..declared_len])
                    } else {
                        return Err(invalid(
                            &format!("{path}.uri"),
                            "embedded `data:...;base64,` URI (no BIN chunk present)",
                        ));
                    }
                } else {
                    return Err(invalid(
                        &format!("{path}.uri"),
                        "embedded `data:...;base64,` URI for secondary buffer",
                    ));
                }
            }
        };
        buffers.push(data);
    }

    Ok(ParsedGltf { doc, buffers })
}

fn require_array<'a>(doc: &'a Value, field: &str) -> Result<&'a [Value]> {
    doc.get(field)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| invalid(field, "JSON array"))
}

fn require_index(
    obj: &serde_json::Map<String, Value>,
    field: &str,
    len: usize,
    path: &str,
) -> Result<usize> {
    let raw = obj
        .get(field)
        .and_then(Value::as_u64)
        .ok_or_else(|| invalid(&format!("{path}.{field}"), "non-negative integer index"))?;
    let idx = usize::try_from(raw)
        .map_err(|_| invalid(&format!("{path}.{field}"), "index fits in usize"))?;
    if idx >= len {
        return Err(invalid(
            &format!("{path}.{field}"),
            format!("index less than {len} (got {idx})"),
        ));
    }
    Ok(idx)
}

fn optional_usize(obj: &serde_json::Map<String, Value>, field: &str, path: &str) -> Result<usize> {
    match obj.get(field) {
        None => Ok(0),
        Some(v) => {
            let raw = v
                .as_u64()
                .ok_or_else(|| invalid(&format!("{path}.{field}"), "non-negative integer"))?;
            usize::try_from(raw)
                .map_err(|_| invalid(&format!("{path}.{field}"), "value fits in usize"))
        }
    }
}

struct AccessorView<'a> {
    data: &'a [u8],
    count: usize,
    stride: usize,
    component_type: u64,
    path: String,
}

impl<'a> ParsedGltf<'a> {
    fn open_accessor(
        &self,
        accessor_idx: usize,
        expected_type: &str,
        allowed_components: &[u64],
        elem_size_for: impl Fn(u64) -> Option<usize>,
    ) -> Result<AccessorView<'_>> {
        let accessors = require_array(&self.doc, "accessors")?;
        let buffer_views = require_array(&self.doc, "bufferViews")?;
        if accessor_idx >= accessors.len() {
            return Err(invalid(
                "accessors",
                format!("accessor index < {} (got {accessor_idx})", accessors.len()),
            ));
        }
        let acc_path = format!("accessors[{accessor_idx}]");
        let acc = accessors[accessor_idx]
            .as_object()
            .ok_or_else(|| invalid(&acc_path, "accessor object"))?;

        if acc.contains_key("sparse") {
            return Err(invalid(
                &format!("{acc_path}.sparse"),
                "non-sparse accessor (sparse accessors are not supported)",
            ));
        }
        if acc.get("normalized").and_then(Value::as_bool) == Some(true) {
            return Err(invalid(
                &format!("{acc_path}.normalized"),
                "non-normalized accessor",
            ));
        }

        let acc_type = acc
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid(&format!("{acc_path}.type"), expected_type))?;
        if acc_type != expected_type {
            return Err(invalid(
                &format!("{acc_path}.type"),
                format!("`{expected_type}` (got `{acc_type}`)"),
            ));
        }

        let component_type = acc
            .get("componentType")
            .and_then(Value::as_u64)
            .ok_or_else(|| {
                invalid(
                    &format!("{acc_path}.componentType"),
                    "integer componentType",
                )
            })?;
        if !allowed_components.contains(&component_type) {
            return Err(invalid(
                &format!("{acc_path}.componentType"),
                format!("supported componentType (got {component_type})"),
            ));
        }
        let elem_size = elem_size_for(component_type).ok_or_else(|| {
            invalid(
                &format!("{acc_path}.componentType"),
                "supported element size",
            )
        })?;

        let count_u64 = acc
            .get("count")
            .and_then(Value::as_u64)
            .ok_or_else(|| invalid(&format!("{acc_path}.count"), "non-negative integer"))?;
        let count = usize::try_from(count_u64)
            .map_err(|_| invalid(&format!("{acc_path}.count"), "count fits in usize"))?;
        if count == 0 {
            return Err(invalid(&format!("{acc_path}.count"), "count > 0"));
        }
        if count > MAX_ACCESSOR_COUNT {
            return Err(invalid(
                &format!("{acc_path}.count"),
                format!("count at most {MAX_ACCESSOR_COUNT} (got {count})"),
            ));
        }

        let bv_idx = require_index(acc, "bufferView", buffer_views.len(), &acc_path)?;
        let bv_path = format!("bufferViews[{bv_idx}]");
        let bv = buffer_views[bv_idx]
            .as_object()
            .ok_or_else(|| invalid(&bv_path, "bufferView object"))?;

        let buf_idx = require_index(bv, "buffer", self.buffers.len(), &bv_path)?;
        let buf = self.buffers[buf_idx].as_ref();

        let bv_offset = optional_usize(bv, "byteOffset", &bv_path)?;
        let bv_len_u64 = bv
            .get("byteLength")
            .and_then(Value::as_u64)
            .ok_or_else(|| invalid(&format!("{bv_path}.byteLength"), "non-negative integer"))?;
        let bv_len = usize::try_from(bv_len_u64)
            .map_err(|_| invalid(&format!("{bv_path}.byteLength"), "byteLength fits in usize"))?;
        let bv_end = bv_offset
            .checked_add(bv_len)
            .ok_or_else(|| invalid(&bv_path, "bufferView range overflow"))?;
        if bv_end > buf.len() {
            return Err(invalid(
                &bv_path,
                format!(
                    "bufferView range {bv_offset}..{bv_end} within buffer length {}",
                    buf.len()
                ),
            ));
        }

        let acc_offset = optional_usize(acc, "byteOffset", &acc_path)?;
        let stride = match bv.get("byteStride") {
            None => elem_size,
            Some(v) => {
                let s_u64 = v.as_u64().ok_or_else(|| {
                    invalid(&format!("{bv_path}.byteStride"), "non-negative integer")
                })?;
                let s = usize::try_from(s_u64).map_err(|_| {
                    invalid(&format!("{bv_path}.byteStride"), "byteStride fits in usize")
                })?;
                if s < elem_size {
                    return Err(invalid(
                        &format!("{bv_path}.byteStride"),
                        format!("byteStride >= {elem_size} (got {s})"),
                    ));
                }
                s
            }
        };

        let required_span = (count - 1)
            .checked_mul(stride)
            .and_then(|s| s.checked_add(elem_size))
            .ok_or_else(|| invalid(&acc_path, "accessor span overflow"))?;
        let acc_end = acc_offset
            .checked_add(required_span)
            .ok_or_else(|| invalid(&acc_path, "accessor end overflow"))?;
        if acc_end > bv_len {
            return Err(invalid(
                &acc_path,
                format!(
                    "accessor span {acc_offset}..{acc_end} within bufferView byteLength {bv_len}"
                ),
            ));
        }

        let data = &buf[bv_offset + acc_offset..bv_offset + acc_end];
        Ok(AccessorView {
            data,
            count,
            stride,
            component_type,
            path: acc_path,
        })
    }

    fn read_vec3(&self, accessor_idx: usize) -> Result<Vec<[f32; 3]>> {
        let view = self.open_accessor(accessor_idx, "VEC3", &[COMPONENT_FLOAT], |_| Some(12))?;
        let mut out = Vec::with_capacity(view.count);
        for i in 0..view.count {
            let off = i * view.stride;
            out.push([
                parse_f32_le(view.data, off, &view.path)?,
                parse_f32_le(view.data, off + 4, &view.path)?,
                parse_f32_le(view.data, off + 8, &view.path)?,
            ]);
        }
        Ok(out)
    }

    fn read_vec2(&self, accessor_idx: usize) -> Result<Vec<[f32; 2]>> {
        let view = self.open_accessor(accessor_idx, "VEC2", &[COMPONENT_FLOAT], |_| Some(8))?;
        let mut out = Vec::with_capacity(view.count);
        for i in 0..view.count {
            let off = i * view.stride;
            out.push([
                parse_f32_le(view.data, off, &view.path)?,
                parse_f32_le(view.data, off + 4, &view.path)?,
            ]);
        }
        Ok(out)
    }

    fn read_indices(&self, accessor_idx: usize, vertex_count: usize) -> Result<Vec<u32>> {
        let view = self.open_accessor(
            accessor_idx,
            "SCALAR",
            &[
                COMPONENT_UNSIGNED_BYTE,
                COMPONENT_UNSIGNED_SHORT,
                COMPONENT_UNSIGNED_INT,
            ],
            |ct| match ct {
                COMPONENT_UNSIGNED_BYTE => Some(1),
                COMPONENT_UNSIGNED_SHORT => Some(2),
                COMPONENT_UNSIGNED_INT => Some(4),
                _ => None,
            },
        )?;
        if view.count % 3 != 0 {
            return Err(invalid(
                &view.path,
                format!("triangle index count divisible by 3 (got {})", view.count),
            ));
        }
        let mut out = Vec::with_capacity(view.count);
        for i in 0..view.count {
            let off = i * view.stride;
            let idx = match view.component_type {
                COMPONENT_UNSIGNED_BYTE => {
                    let b = *view
                        .data
                        .get(off)
                        .ok_or_else(|| invalid(&view.path, "unexpected end of index buffer"))?;
                    u32::from(b)
                }
                COMPONENT_UNSIGNED_SHORT => u32::from(parse_u16_le(view.data, off, &view.path)?),
                COMPONENT_UNSIGNED_INT => parse_u32_le(view.data, off, &view.path)?,
                _ => unreachable!("componentType already validated"),
            };
            if (idx as usize) >= vertex_count {
                return Err(invalid(
                    &view.path,
                    format!("vertex index {idx} < vertex count {vertex_count}"),
                ));
            }
            out.push(idx);
        }
        Ok(out)
    }

    fn material_name(
        &self,
        prim: &serde_json::Map<String, Value>,
        prim_path: &str,
    ) -> Result<Option<&str>> {
        let Some(mat_val) = prim.get("material") else {
            return Ok(None);
        };
        let materials = self
            .doc
            .get("materials")
            .and_then(Value::as_array)
            .ok_or_else(|| invalid("materials", "JSON array (referenced by primitive)"))?;
        let mat_raw = mat_val.as_u64().ok_or_else(|| {
            invalid(
                &format!("{prim_path}.material"),
                "non-negative integer index",
            )
        })?;
        let mat_idx = usize::try_from(mat_raw)
            .map_err(|_| invalid(&format!("{prim_path}.material"), "index fits in usize"))?;
        if mat_idx >= materials.len() {
            return Err(invalid(
                &format!("{prim_path}.material"),
                format!("material index < {} (got {mat_idx})", materials.len()),
            ));
        }
        let mat = materials[mat_idx]
            .as_object()
            .ok_or_else(|| invalid(&format!("materials[{mat_idx}]"), "material object"))?;
        Ok(mat.get("name").and_then(Value::as_str))
    }
}

fn check_triangle_mode(prim: &serde_json::Map<String, Value>, prim_path: &str) -> Result<()> {
    let Some(mode_val) = prim.get("mode") else {
        return Ok(());
    };
    let mode = mode_val
        .as_u64()
        .ok_or_else(|| invalid(&format!("{prim_path}.mode"), "integer mode `4` (TRIANGLES)"))?;
    if mode != MODE_TRIANGLES {
        return Err(invalid(
            &format!("{prim_path}.mode"),
            format!("TRIANGLES mode 4 (got {mode})"),
        ));
    }
    Ok(())
}

fn read_extra_odyssey_material(
    obj: &serde_json::Map<String, Value>,
    path: &str,
) -> Result<Option<u32>> {
    let Some(extras) = obj.get("extras").and_then(Value::as_object) else {
        return Ok(None);
    };
    let Some(val) = extras.get("odyssey_material") else {
        return Ok(None);
    };
    let raw = val.as_u64().ok_or_else(|| {
        invalid(
            &format!("{path}.extras.odyssey_material"),
            "non-negative u32 integer",
        )
    })?;
    let id = u32::try_from(raw)
        .map_err(|_| invalid(&format!("{path}.extras.odyssey_material"), "u32 value"))?;
    Ok(Some(id))
}

fn parse_material_id_from_name(name: &str) -> Option<u32> {
    let trimmed = name.trim();
    let rest = trimmed
        .strip_prefix("mat_")
        .or_else(|| trimmed.strip_prefix("surface_"))?;
    if !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()) {
        rest.parse::<u32>().ok()
    } else {
        None
    }
}

fn extract_static_mesh(gltf: &ParsedGltf<'_>, default_name: &str) -> Result<StaticMesh> {
    let meshes = require_array(&gltf.doc, "meshes")?;
    if meshes.is_empty() {
        return Err(invalid("meshes", "at least one mesh"));
    }
    let accessors = require_array(&gltf.doc, "accessors")?;

    let mut mesh_name: Option<String> = None;
    let mut texture_name: Option<String> = None;
    let mut vertices: Vec<MeshVertex> = Vec::new();
    let mut triangles: Vec<[u16; 3]> = Vec::new();

    for (mi, mesh_val) in meshes.iter().enumerate() {
        let mesh_path = format!("meshes[{mi}]");
        let mesh_obj = mesh_val
            .as_object()
            .ok_or_else(|| invalid(&mesh_path, "mesh object"))?;
        if mesh_name.is_none() {
            if let Some(n) = mesh_obj.get("name").and_then(Value::as_str) {
                if is_valid_resref(n) {
                    mesh_name = Some(n.to_ascii_lowercase());
                }
            }
        }
        let primitives = mesh_obj
            .get("primitives")
            .and_then(Value::as_array)
            .ok_or_else(|| invalid(&format!("{mesh_path}.primitives"), "non-empty array"))?;

        for (pi, prim_val) in primitives.iter().enumerate() {
            let prim_path = format!("{mesh_path}.primitives[{pi}]");
            let prim = prim_val
                .as_object()
                .ok_or_else(|| invalid(&prim_path, "primitive object"))?;
            check_triangle_mode(prim, &prim_path)?;

            let mat_name = gltf.material_name(prim, &prim_path)?;
            if texture_name.is_none() {
                if let Some(mn) = mat_name {
                    if is_valid_resref(mn) && !mn.eq_ignore_ascii_case("null") {
                        texture_name = Some(mn.to_ascii_lowercase());
                    }
                }
            }

            let attrs = prim
                .get("attributes")
                .and_then(Value::as_object)
                .ok_or_else(|| invalid(&format!("{prim_path}.attributes"), "object"))?;
            let pos_idx = require_index(
                attrs,
                "POSITION",
                accessors.len(),
                &format!("{prim_path}.attributes"),
            )?;
            let positions = gltf.read_vec3(pos_idx)?;
            let v_count = positions.len();
            if v_count > MAX_STATIC_MESH_VERTICES {
                return Err(invalid(
                    &format!("{prim_path}.attributes.POSITION"),
                    format!(
                        "at most {MAX_STATIC_MESH_VERTICES} vertices for static MDL mesh (got {v_count})"
                    ),
                ));
            }

            let normals = match attrs.get("NORMAL") {
                None => None,
                Some(_) => {
                    let norm_idx = require_index(
                        attrs,
                        "NORMAL",
                        accessors.len(),
                        &format!("{prim_path}.attributes"),
                    )?;
                    let ns = gltf.read_vec3(norm_idx)?;
                    if ns.len() != v_count {
                        return Err(invalid(
                            &format!("{prim_path}.attributes.NORMAL"),
                            format!("count matching POSITION ({v_count}, got {})", ns.len()),
                        ));
                    }
                    Some(ns)
                }
            };

            let uvs = match attrs.get("TEXCOORD_0") {
                None => None,
                Some(_) => {
                    let uv_idx = require_index(
                        attrs,
                        "TEXCOORD_0",
                        accessors.len(),
                        &format!("{prim_path}.attributes"),
                    )?;
                    let ts = gltf.read_vec2(uv_idx)?;
                    if ts.len() != v_count {
                        return Err(invalid(
                            &format!("{prim_path}.attributes.TEXCOORD_0"),
                            format!("count matching POSITION ({v_count}, got {})", ts.len()),
                        ));
                    }
                    Some(ts)
                }
            };

            let indices = match prim.get("indices") {
                Some(_) => {
                    let idx_acc = require_index(prim, "indices", accessors.len(), &prim_path)?;
                    gltf.read_indices(idx_acc, v_count)?
                }
                None => {
                    if v_count % 3 != 0 {
                        return Err(invalid(
                            &format!("{prim_path}.attributes.POSITION"),
                            format!("unindexed vertex count divisible by 3 (got {v_count})"),
                        ));
                    }
                    (0..v_count as u32).collect()
                }
            };

            if let Some(ns) = normals {
                let base = vertices.len();
                let new_total = base
                    .checked_add(v_count)
                    .ok_or_else(|| invalid(&prim_path, "vertex count overflow"))?;
                if new_total > MAX_STATIC_MESH_VERTICES {
                    return Err(invalid(
                        &prim_path,
                        format!(
                            "at most {MAX_STATIC_MESH_VERTICES} vertices for static MDL mesh (got {new_total})"
                        ),
                    ));
                }
                for i in 0..v_count {
                    vertices.push(MeshVertex {
                        position: positions[i],
                        normal: ns[i],
                        uv: uvs.as_ref().map_or([0.0, 0.0], |t| t[i]),
                    });
                }
                for tri in indices.chunks_exact(3) {
                    let a = u16::try_from(base + tri[0] as usize)
                        .map_err(|_| invalid(&prim_path, "vertex index fits in u16"))?;
                    let b = u16::try_from(base + tri[1] as usize)
                        .map_err(|_| invalid(&prim_path, "vertex index fits in u16"))?;
                    let c = u16::try_from(base + tri[2] as usize)
                        .map_err(|_| invalid(&prim_path, "vertex index fits in u16"))?;
                    triangles.push([a, b, c]);
                }
            } else {
                // Auto-compute flat face normals; deduplicate corners sharing
                // the same source vertex and quantized face normal.
                let mut remap: HashMap<(u32, [u32; 3]), u16> = HashMap::new();
                for tri in indices.chunks_exact(3) {
                    let p0 = positions[tri[0] as usize];
                    let p1 = positions[tri[1] as usize];
                    let p2 = positions[tri[2] as usize];
                    let n = face_normal(p0, p1, p2);
                    let n_key = [n[0].to_bits(), n[1].to_bits(), n[2].to_bits()];
                    let mut out_tri = [0u16; 3];
                    for (slot, &vi) in tri.iter().enumerate() {
                        let key = (vi, n_key);
                        let out_idx = if let Some(&existing) = remap.get(&key) {
                            existing
                        } else {
                            if vertices.len() >= MAX_STATIC_MESH_VERTICES {
                                return Err(invalid(
                                    &prim_path,
                                    format!(
                                        "at most {MAX_STATIC_MESH_VERTICES} vertices for static MDL mesh"
                                    ),
                                ));
                            }
                            let next = u16::try_from(vertices.len())
                                .map_err(|_| invalid(&prim_path, "vertex index fits in u16"))?;
                            vertices.push(MeshVertex {
                                position: positions[vi as usize],
                                normal: n,
                                uv: uvs.as_ref().map_or([0.0, 0.0], |t| t[vi as usize]),
                            });
                            remap.insert(key, next);
                            next
                        };
                        out_tri[slot] = out_idx;
                    }
                    triangles.push(out_tri);
                }
            }
        }
    }

    if triangles.is_empty() {
        return Err(invalid("meshes", "at least one triangle primitive"));
    }

    Ok(StaticMesh {
        name: mesh_name.unwrap_or_else(|| sanitize_resref(default_name, "mesh")),
        texture: texture_name.unwrap_or_else(|| "default".to_string()),
        vertices,
        triangles,
        lightmap: None,
    })
}

struct ExtractedWalkmesh {
    vertices: Vec<[f32; 3]>,
    faces: Vec<([u32; 3], u32)>,
}

fn extract_walkmesh(gltf: &ParsedGltf<'_>) -> Result<ExtractedWalkmesh> {
    let meshes = require_array(&gltf.doc, "meshes")?;
    if meshes.is_empty() {
        return Err(invalid("meshes", "at least one mesh"));
    }
    let accessors = require_array(&gltf.doc, "accessors")?;

    let mut vertices: Vec<[f32; 3]> = Vec::new();
    let mut faces: Vec<([u32; 3], u32)> = Vec::new();
    // Reuse vertex slices when multiple primitives share the same POSITION accessor
    // (as emitted by `kq-format::gltf::from_bwm_*`).
    let mut pos_slices: HashMap<usize, (u32, usize)> = HashMap::new();

    for (mi, mesh_val) in meshes.iter().enumerate() {
        let mesh_path = format!("meshes[{mi}]");
        let mesh_obj = mesh_val
            .as_object()
            .ok_or_else(|| invalid(&mesh_path, "mesh object"))?;
        let mesh_extra_mat = read_extra_odyssey_material(mesh_obj, &mesh_path)?;
        let mesh_name_mat = mesh_obj
            .get("name")
            .and_then(Value::as_str)
            .and_then(parse_material_id_from_name);

        let primitives = mesh_obj
            .get("primitives")
            .and_then(Value::as_array)
            .ok_or_else(|| invalid(&format!("{mesh_path}.primitives"), "non-empty array"))?;

        for (pi, prim_val) in primitives.iter().enumerate() {
            let prim_path = format!("{mesh_path}.primitives[{pi}]");
            let prim = prim_val
                .as_object()
                .ok_or_else(|| invalid(&prim_path, "primitive object"))?;
            check_triangle_mode(prim, &prim_path)?;

            let prim_extra_mat = read_extra_odyssey_material(prim, &prim_path)?;
            let mat_name = gltf.material_name(prim, &prim_path)?;
            let mat_name_id = mat_name.and_then(parse_material_id_from_name);

            let material = prim_extra_mat
                .or(mesh_extra_mat)
                .or(mat_name_id)
                .or(mesh_name_mat)
                .unwrap_or(1);

            let attrs = prim
                .get("attributes")
                .and_then(Value::as_object)
                .ok_or_else(|| invalid(&format!("{prim_path}.attributes"), "object"))?;
            let pos_idx = require_index(
                attrs,
                "POSITION",
                accessors.len(),
                &format!("{prim_path}.attributes"),
            )?;

            let (base, v_count) = if let Some(&cached) = pos_slices.get(&pos_idx) {
                cached
            } else {
                let positions = gltf.read_vec3(pos_idx)?;
                let base_u32 = u32::try_from(vertices.len())
                    .map_err(|_| invalid(&prim_path, "vertex count fits in u32"))?;
                let count = positions.len();
                if vertices
                    .len()
                    .checked_add(count)
                    .and_then(|n| u32::try_from(n).ok())
                    .is_none()
                {
                    return Err(invalid(&prim_path, "total vertex count fits in u32"));
                }
                vertices.extend(positions);
                pos_slices.insert(pos_idx, (base_u32, count));
                (base_u32, count)
            };

            let indices = match prim.get("indices") {
                Some(_) => {
                    let idx_acc = require_index(prim, "indices", accessors.len(), &prim_path)?;
                    gltf.read_indices(idx_acc, v_count)?
                }
                None => {
                    if v_count % 3 != 0 {
                        return Err(invalid(
                            &format!("{prim_path}.attributes.POSITION"),
                            format!("unindexed vertex count divisible by 3 (got {v_count})"),
                        ));
                    }
                    (0..v_count as u32).collect()
                }
            };

            for tri in indices.chunks_exact(3) {
                faces.push(([base + tri[0], base + tri[1], base + tri[2]], material));
            }
        }
    }

    if faces.is_empty() {
        return Err(invalid("meshes", "at least one triangle primitive"));
    }

    Ok(ExtractedWalkmesh { vertices, faces })
}

/// Parse a self-contained glTF 2.0 JSON document into a single [`StaticMesh`].
pub fn parse_gltf_to_static_mesh(bytes: &[u8], default_name: &str) -> Result<StaticMesh> {
    let parsed = parse_doc(bytes, None, "gltf")?;
    extract_static_mesh(&parsed, default_name)
}

/// Parse a binary GLB v2 container into a single [`StaticMesh`].
pub fn parse_glb_to_static_mesh(bytes: &[u8], default_name: &str) -> Result<StaticMesh> {
    let glb = parse_glb(bytes)?;
    let parsed = parse_doc(glb.json, glb.bin, "glb")?;
    extract_static_mesh(&parsed, default_name)
}

/// Parse a self-contained glTF 2.0 JSON document into an area [`WalkmeshSource`].
pub fn parse_gltf_to_walkmesh(bytes: &[u8]) -> Result<WalkmeshSource> {
    let parsed = parse_doc(bytes, None, "gltf")?;
    let mesh = extract_walkmesh(&parsed)?;
    let triangles = mesh
        .faces
        .into_iter()
        .map(|(vertices, material)| WalkmeshTriangle {
            vertices,
            material,
            walkable: None,
            transitions: [None; 3],
        })
        .collect();
    Ok(WalkmeshSource {
        vertices: mesh.vertices,
        triangles,
        position: [0.0; 3],
    })
}

/// Parse a binary GLB v2 container into an area [`WalkmeshSource`].
pub fn parse_glb_to_walkmesh(bytes: &[u8]) -> Result<WalkmeshSource> {
    let glb = parse_glb(bytes)?;
    let parsed = parse_doc(glb.json, glb.bin, "glb")?;
    let mesh = extract_walkmesh(&parsed)?;
    let triangles = mesh
        .faces
        .into_iter()
        .map(|(vertices, material)| WalkmeshTriangle {
            vertices,
            material,
            walkable: None,
            transitions: [None; 3],
        })
        .collect();
    Ok(WalkmeshSource {
        vertices: mesh.vertices,
        triangles,
        position: [0.0; 3],
    })
}

/// Parse a self-contained glTF 2.0 JSON document into an [`ObjectWalkmeshSource`].
pub fn parse_gltf_to_object_walkmesh(bytes: &[u8]) -> Result<ObjectWalkmeshSource> {
    let parsed = parse_doc(bytes, None, "gltf")?;
    let mesh = extract_walkmesh(&parsed)?;
    let triangles = mesh
        .faces
        .into_iter()
        .map(|(vertices, material)| ObjectWalkmeshTriangle { vertices, material })
        .collect();
    Ok(ObjectWalkmeshSource {
        vertices: mesh.vertices,
        triangles,
        relative_hooks: [[0.0; 3]; 2],
        absolute_hooks: [[0.0; 3]; 2],
        position: [0.0; 3],
    })
}

/// Parse a binary GLB v2 container into an [`ObjectWalkmeshSource`].
pub fn parse_glb_to_object_walkmesh(bytes: &[u8]) -> Result<ObjectWalkmeshSource> {
    let glb = parse_glb(bytes)?;
    let parsed = parse_doc(glb.json, glb.bin, "glb")?;
    let mesh = extract_walkmesh(&parsed)?;
    let triangles = mesh
        .faces
        .into_iter()
        .map(|(vertices, material)| ObjectWalkmeshTriangle { vertices, material })
        .collect();
    Ok(ObjectWalkmeshSource {
        vertices: mesh.vertices,
        triangles,
        relative_hooks: [[0.0; 3]; 2],
        absolute_hooks: [[0.0; 3]; 2],
        position: [0.0; 3],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn pack_gltf(doc: &Value, bin: &[u8]) -> Vec<u8> {
        let mut d = doc.clone();
        d["buffers"] = json!([{
            "byteLength": bin.len(),
            "uri": format!("data:application/octet-stream;base64,{}", BASE64.encode(bin)),
        }]);
        serde_json::to_vec(&d).unwrap()
    }

    fn pack_glb(doc: &Value, bin: &[u8]) -> Vec<u8> {
        let mut d = doc.clone();
        d["buffers"] = json!([{
            "byteLength": bin.len(),
        }]);
        let mut json_bytes = serde_json::to_vec(&d).unwrap();
        while json_bytes.len() % 4 != 0 {
            json_bytes.push(b' ');
        }
        let mut bin_bytes = bin.to_vec();
        while bin_bytes.len() % 4 != 0 {
            bin_bytes.push(0);
        }
        let total = 12 + 8 + json_bytes.len() + 8 + bin_bytes.len();
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(b"glTF");
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(b"JSON");
        out.extend_from_slice(&json_bytes);
        out.extend_from_slice(&(bin_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(b"BIN\0");
        out.extend_from_slice(&bin_bytes);
        out
    }

    fn push_f32s(bin: &mut Vec<u8>, vals: &[f32]) -> (usize, usize) {
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let off = bin.len();
        for v in vals {
            bin.extend_from_slice(&v.to_le_bytes());
        }
        (off, bin.len() - off)
    }

    fn sample_quad_doc_and_bin(index_ct: u64) -> (Value, Vec<u8>) {
        let mut bin = Vec::new();
        let (pos_off, pos_len) = push_f32s(
            &mut bin,
            &[
                0.0, 0.0, 0.0, // 0
                2.0, 0.0, 0.0, // 1
                2.0, 2.0, 0.0, // 2
                0.0, 2.0, 0.0, // 3
            ],
        );
        let (uv_off, uv_len) = push_f32s(&mut bin, &[0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0]);
        let (idx_off, idx_len) = match index_ct {
            COMPONENT_UNSIGNED_BYTE => {
                let off = bin.len();
                bin.extend_from_slice(&[0u8, 1, 2, 0, 2, 3]);
                (off, 6)
            }
            COMPONENT_UNSIGNED_SHORT => {
                while bin.len() % 2 != 0 {
                    bin.push(0);
                }
                let off = bin.len();
                for i in [0u16, 1, 2, 0, 2, 3] {
                    bin.extend_from_slice(&i.to_le_bytes());
                }
                (off, 12)
            }
            COMPONENT_UNSIGNED_INT => {
                while bin.len() % 4 != 0 {
                    bin.push(0);
                }
                let off = bin.len();
                for i in [0u32, 1, 2, 0, 2, 3] {
                    bin.extend_from_slice(&i.to_le_bytes());
                }
                (off, 24)
            }
            _ => unreachable!(),
        };
        let doc = json!({
            "asset": { "version": "2.0" },
            "materials": [{ "name": "Floor_Mat" }],
            "meshes": [{
                "name": "QuadMesh",
                "primitives": [{
                    "attributes": { "POSITION": 0, "TEXCOORD_0": 1 },
                    "indices": 2,
                    "material": 0
                }]
            }],
            "bufferViews": [
                { "buffer": 0, "byteOffset": pos_off, "byteLength": pos_len },
                { "buffer": 0, "byteOffset": uv_off, "byteLength": uv_len },
                { "buffer": 0, "byteOffset": idx_off, "byteLength": idx_len }
            ],
            "accessors": [
                { "bufferView": 0, "componentType": COMPONENT_FLOAT, "count": 4, "type": "VEC3" },
                { "bufferView": 1, "componentType": COMPONENT_FLOAT, "count": 4, "type": "VEC2" },
                { "bufferView": 2, "componentType": index_ct, "count": 6, "type": "SCALAR" }
            ]
        });
        (doc, bin)
    }

    #[test]
    fn parses_gltf_and_glb_with_u8_u16_u32_indices_and_auto_normals() {
        for ct in [
            COMPONENT_UNSIGNED_BYTE,
            COMPONENT_UNSIGNED_SHORT,
            COMPONENT_UNSIGNED_INT,
        ] {
            let (doc, bin) = sample_quad_doc_and_bin(ct);
            let gltf = pack_gltf(&doc, &bin);
            let glb = pack_glb(&doc, &bin);
            for mesh in [
                parse_gltf_to_static_mesh(&gltf, "fallback").unwrap(),
                parse_glb_to_static_mesh(&glb, "fallback").unwrap(),
            ] {
                assert_eq!(mesh.name, "quadmesh");
                assert_eq!(mesh.texture, "floor_mat");
                assert_eq!(mesh.vertices.len(), 4);
                assert_eq!(mesh.triangles, vec![[0, 1, 2], [0, 2, 3]]);
                assert!((mesh.vertices[0].normal[2] - 1.0).abs() < 1e-6);
                assert_eq!(mesh.vertices[2].uv, [1.0, 1.0]);
            }
        }
    }

    #[test]
    fn parses_unindexed_triangles_and_interleaved_stride() {
        // Interleave [px, py, pz, pad, nx, ny, nz, pad] => stride 32 bytes.
        let verts = [
            [0.0f32, 0.0, 0.0, 99.0, 0.0, 0.0, 1.0, -99.0],
            [1.0, 0.0, 0.0, 99.0, 0.0, 0.0, 1.0, -99.0],
            [0.0, 1.0, 0.0, 99.0, 0.0, 0.0, 1.0, -99.0],
        ];
        let mut bin = Vec::new();
        for v in verts {
            for f in v {
                bin.extend_from_slice(&f.to_le_bytes());
            }
        }
        let doc = json!({
            "asset": { "version": "2.0" },
            "meshes": [{
                "name": "Invalid Name With Spaces And Way Too Long",
                "primitives": [{
                    "attributes": { "POSITION": 0, "NORMAL": 1 }
                }]
            }],
            "bufferViews": [
                { "buffer": 0, "byteOffset": 0, "byteLength": bin.len(), "byteStride": 32 }
            ],
            "accessors": [
                { "bufferView": 0, "byteOffset": 0, "componentType": COMPONENT_FLOAT, "count": 3, "type": "VEC3" },
                { "bufferView": 0, "byteOffset": 16, "componentType": COMPONENT_FLOAT, "count": 3, "type": "VEC3" }
            ]
        });
        let glb = pack_glb(&doc, &bin);
        let mesh = parse_glb_to_static_mesh(&glb, "My Fallback Name!").unwrap();
        assert_eq!(mesh.name, "my_fallback_name");
        assert_eq!(mesh.texture, "default");
        assert_eq!(mesh.vertices.len(), 3);
        assert_eq!(mesh.triangles, vec![[0, 1, 2]]);
        assert_eq!(mesh.vertices[1].position, [1.0, 0.0, 0.0]);
        assert_eq!(mesh.vertices[1].normal, [0.0, 0.0, 1.0]);
        assert_eq!(mesh.vertices[1].uv, [0.0, 0.0]);
    }

    #[test]
    fn parses_walkmesh_extras_mat_name_surface_name_and_default() {
        let mut bin = Vec::new();
        // 6 distinct triangles sharing 12 vertices so WOK encoding does not reject duplicates.
        let mut verts = Vec::new();
        for i in 0..6 {
            let x = (i as f32) * 2.0;
            verts.extend_from_slice(&[x, 0.0, 0.0, x + 1.0, 0.0, 0.0, x, 1.0, 0.0]);
        }
        let (pos_off, pos_len) = push_f32s(&mut bin, &verts);
        let mut idx_offsets = Vec::new();
        for i in 0..6u8 {
            let base = i * 3;
            let off = bin.len();
            bin.extend_from_slice(&[base, base + 1, base + 2]);
            idx_offsets.push(off);
        }
        let doc = json!({
            "asset": { "version": "2.0" },
            "materials": [
                { "name": "mat_7" },
                { "name": "surface_5" },
                { "name": "unlabeled" }
            ],
            "meshes": [
                {
                    "name": "prim_extra",
                    "extras": { "odyssey_material": 9 },
                    "primitives": [{
                        "attributes": { "POSITION": 0 },
                        "indices": 1,
                        "extras": { "odyssey_material": 12 }
                    }]
                },
                {
                    "name": "mesh_extra",
                    "extras": { "odyssey_material": 9 },
                    "primitives": [{
                        "attributes": { "POSITION": 0 },
                        "indices": 2
                    }]
                },
                {
                    "name": "mat_name",
                    "primitives": [{
                        "attributes": { "POSITION": 0 },
                        "indices": 3,
                        "material": 0
                    }]
                },
                {
                    "name": "surface_name",
                    "primitives": [{
                        "attributes": { "POSITION": 0 },
                        "indices": 4,
                        "material": 1
                    }]
                },
                {
                    "name": "mat_4",
                    "primitives": [{
                        "attributes": { "POSITION": 0 },
                        "indices": 5,
                        "material": 2
                    }]
                },
                {
                    "name": "fallback_default",
                    "primitives": [{
                        "attributes": { "POSITION": 0 },
                        "indices": 6
                    }]
                }
            ],
            "bufferViews": [
                { "buffer": 0, "byteOffset": pos_off, "byteLength": pos_len },
                { "buffer": 0, "byteOffset": idx_offsets[0], "byteLength": 3 },
                { "buffer": 0, "byteOffset": idx_offsets[1], "byteLength": 3 },
                { "buffer": 0, "byteOffset": idx_offsets[2], "byteLength": 3 },
                { "buffer": 0, "byteOffset": idx_offsets[3], "byteLength": 3 },
                { "buffer": 0, "byteOffset": idx_offsets[4], "byteLength": 3 },
                { "buffer": 0, "byteOffset": idx_offsets[5], "byteLength": 3 }
            ],
            "accessors": [
                { "bufferView": 0, "componentType": COMPONENT_FLOAT, "count": 18, "type": "VEC3" },
                { "bufferView": 1, "componentType": COMPONENT_UNSIGNED_BYTE, "count": 3, "type": "SCALAR" },
                { "bufferView": 2, "componentType": COMPONENT_UNSIGNED_BYTE, "count": 3, "type": "SCALAR" },
                { "bufferView": 3, "componentType": COMPONENT_UNSIGNED_BYTE, "count": 3, "type": "SCALAR" },
                { "bufferView": 4, "componentType": COMPONENT_UNSIGNED_BYTE, "count": 3, "type": "SCALAR" },
                { "bufferView": 5, "componentType": COMPONENT_UNSIGNED_BYTE, "count": 3, "type": "SCALAR" },
                { "bufferView": 6, "componentType": COMPONENT_UNSIGNED_BYTE, "count": 3, "type": "SCALAR" }
            ]
        });
        let gltf = pack_gltf(&doc, &bin);
        let wok = parse_gltf_to_walkmesh(&gltf).unwrap();
        assert_eq!(
            wok.vertices.len(),
            18,
            "shared POSITION accessor must not duplicate vertices"
        );
        assert_eq!(
            wok.triangles.iter().map(|t| t.material).collect::<Vec<_>>(),
            vec![12, 9, 7, 5, 4, 1]
        );
        assert!(!wok.encode().unwrap().is_empty());

        let glb = pack_glb(&doc, &bin);
        let pwk = parse_glb_to_object_walkmesh(&glb).unwrap();
        assert_eq!(pwk.vertices.len(), 18);
        assert_eq!(
            pwk.triangles.iter().map(|t| t.material).collect::<Vec<_>>(),
            vec![12, 9, 7, 5, 4, 1]
        );
        assert!(!pwk.encode().unwrap().is_empty());
    }

    #[test]
    fn rejects_malformed_truncated_external_uri_nonfinite_and_out_of_range() {
        // Truncated / bad GLB headers.
        assert!(parse_glb_to_static_mesh(b"glTF", "x").is_err());
        let mut bad_magic = pack_glb(
            &sample_quad_doc_and_bin(COMPONENT_UNSIGNED_SHORT).0,
            &sample_quad_doc_and_bin(COMPONENT_UNSIGNED_SHORT).1,
        );
        bad_magic[0] = b'X';
        assert!(parse_glb_to_static_mesh(&bad_magic, "x").is_err());

        // Truncated GLB payload.
        let (doc, bin) = sample_quad_doc_and_bin(COMPONENT_UNSIGNED_SHORT);
        let valid_glb = pack_glb(&doc, &bin);
        assert!(parse_glb_to_static_mesh(&valid_glb[..valid_glb.len() - 4], "x").is_err());

        // Wrong GLB version.
        let mut bad_ver = valid_glb.clone();
        bad_ver[4..8].copy_from_slice(&1u32.to_le_bytes());
        assert!(parse_glb_to_static_mesh(&bad_ver, "x").is_err());

        // External file / http URIs rejected.
        for bad_uri in [
            "mesh.bin",
            "file:///tmp/mesh.bin",
            "https://example.com/a.bin",
        ] {
            let mut ext = doc.clone();
            ext["buffers"] = json!([{ "byteLength": bin.len(), "uri": bad_uri }]);
            assert!(parse_gltf_to_static_mesh(&serde_json::to_vec(&ext).unwrap(), "x").is_err());
        }

        // Non-finite float rejected.
        let mut nan_bin = bin.clone();
        nan_bin[0..4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(parse_gltf_to_static_mesh(&pack_gltf(&doc, &nan_bin), "x").is_err());
        let mut inf_bin = bin.clone();
        inf_bin[0..4].copy_from_slice(&f32::INFINITY.to_le_bytes());
        assert!(parse_glb_to_walkmesh(&pack_glb(&doc, &inf_bin)).is_err());

        // Out-of-range vertex index rejected.
        let mut oob_doc = doc.clone();
        let mut oob_bin = bin.clone();
        let idx_off = oob_doc["bufferViews"][2]["byteOffset"].as_u64().unwrap() as usize;
        oob_bin[idx_off..idx_off + 2].copy_from_slice(&99u16.to_le_bytes());
        assert!(parse_gltf_to_static_mesh(&pack_gltf(&oob_doc, &oob_bin), "x").is_err());

        // Unsupported mode (LINES = 1, TRIANGLE_STRIP = 5).
        oob_doc["meshes"][0]["primitives"][0]["mode"] = json!(1);
        assert!(parse_gltf_to_static_mesh(&pack_gltf(&oob_doc, &bin), "x").is_err());
        oob_doc["meshes"][0]["primitives"][0]["mode"] = json!(5);
        assert!(parse_glb_to_walkmesh(&pack_glb(&oob_doc, &bin)).is_err());

        // Mismatched accessor count (TEXCOORD_0 count != POSITION count).
        let mut mismatch_doc = doc.clone();
        mismatch_doc["accessors"][1]["count"] = json!(3);
        assert!(parse_gltf_to_static_mesh(&pack_gltf(&mismatch_doc, &bin), "x").is_err());

        // Unsupported componentType (SIGNED_SHORT = 5122 for indices).
        let mut bad_ct = doc.clone();
        bad_ct["accessors"][2]["componentType"] = json!(5122);
        assert!(parse_gltf_to_static_mesh(&pack_gltf(&bad_ct, &bin), "x").is_err());

        // Oversized buffer byteLength.
        let huge = json!({
            "asset": { "version": "2.0" },
            "buffers": [{ "byteLength": 512 * 1024 * 1024, "uri": "data:application/octet-stream;base64," }]
        });
        assert!(parse_gltf_to_static_mesh(&serde_json::to_vec(&huge).unwrap(), "x").is_err());

        // Unindexed vertex count not divisible by 3.
        let mut bad_unindexed = doc.clone();
        bad_unindexed["meshes"][0]["primitives"][0]
            .as_object_mut()
            .unwrap()
            .remove("indices");
        assert!(parse_gltf_to_static_mesh(&pack_gltf(&bad_unindexed, &bin), "x").is_err());
    }

    #[test]
    fn rejects_static_mesh_exceeding_u16_vertex_limit() {
        // 65_536 vertices exceeds u16::MAX (65_535), matching obj_import.
        let count = u16::MAX as usize + 1;
        let mut bin = Vec::with_capacity(count * 12);
        for _ in 0..count {
            bin.extend_from_slice(&0.0f32.to_le_bytes());
            bin.extend_from_slice(&0.0f32.to_le_bytes());
            bin.extend_from_slice(&0.0f32.to_le_bytes());
        }
        let idx_off = bin.len();
        for i in [0u32, 1, 2] {
            bin.extend_from_slice(&i.to_le_bytes());
        }
        let doc = json!({
            "asset": { "version": "2.0" },
            "meshes": [{
                "name": "toobig",
                "primitives": [{
                    "attributes": { "POSITION": 0 },
                    "indices": 1
                }]
            }],
            "bufferViews": [
                { "buffer": 0, "byteOffset": 0, "byteLength": count * 12 },
                { "buffer": 0, "byteOffset": idx_off, "byteLength": 12 }
            ],
            "accessors": [
                { "bufferView": 0, "componentType": COMPONENT_FLOAT, "count": count, "type": "VEC3" },
                { "bufferView": 1, "componentType": COMPONENT_UNSIGNED_INT, "count": 3, "type": "SCALAR" }
            ]
        });
        let glb = pack_glb(&doc, &bin);
        assert!(parse_glb_to_static_mesh(&glb, "toobig").is_err());
        // Walkmesh uses u32 indices, so the same GLB is accepted.
        assert!(parse_glb_to_walkmesh(&glb).is_ok());
    }

    #[test]
    fn falls_back_from_null_material_and_rejects_signed_material_names() {
        let (mut doc, bin) = sample_quad_doc_and_bin(COMPONENT_UNSIGNED_SHORT);
        for null_name in ["null", "NULL"] {
            doc["materials"] = json!([{ "name": null_name }]);
            let mesh = parse_gltf_to_static_mesh(&pack_gltf(&doc, &bin), "fallback").unwrap();
            assert_eq!(
                mesh.texture, "default",
                "`{null_name}` must fall back to `default`"
            );
        }

        for signed_name in ["mat_+7", "surface_+7", "mat_-1", "mat_"] {
            assert_eq!(parse_material_id_from_name(signed_name), None);
        }
        assert_eq!(parse_material_id_from_name("mat_7"), Some(7));
        assert_eq!(parse_material_id_from_name("surface_12"), Some(12));

        let mut wm_doc = doc.clone();
        wm_doc["meshes"][0]["name"] = json!("mat_+7");
        wm_doc["materials"] = json!([{ "name": "surface_+9" }]);
        let wok = parse_gltf_to_walkmesh(&pack_gltf(&wm_doc, &bin)).unwrap();
        assert_eq!(wok.triangles[0].material, 1);

        // Invalid extras.odyssey_material values must error cleanly.
        for bad_extra in [
            json!(-1),
            json!(1.5),
            json!(u64::from(u32::MAX) + 1),
            json!("7"),
            json!(null),
        ] {
            let mut ext_doc = doc.clone();
            ext_doc["meshes"][0]["primitives"][0]["extras"] =
                json!({ "odyssey_material": bad_extra });
            assert!(parse_glb_to_walkmesh(&pack_glb(&ext_doc, &bin)).is_err());
        }
    }

    #[test]
    fn handles_combined_offsets_index_stride_and_glb_chunk_rules() {
        // 4 leading garbage bytes, then bufferView[0] with 4-byte accessor byteOffset and stride 16.
        let mut bin = vec![0xCC; 4];
        let bv0_off = bin.len();
        bin.extend_from_slice(&[0xAA; 4]); // accessor byteOffset = 4
        for (p, pad) in [
            ([0.0f32, 0.0, 0.0], 111u32),
            ([2.0f32, 0.0, 0.0], 222u32),
            ([0.0f32, 2.0, 0.0], 333u32),
        ] {
            for f in p {
                bin.extend_from_slice(&f.to_le_bytes());
            }
            bin.extend_from_slice(&pad.to_le_bytes());
        }
        let bv0_len = bin.len() - bv0_off;

        bin.extend_from_slice(&[0xDD; 4]);
        let bv1_off = bin.len();
        bin.extend_from_slice(&[0xBB; 2]); // accessor byteOffset = 2
        for (idx, pad) in [(0u16, 0xEEu16), (1u16, 0xEEu16), (2u16, 0xEEu16)] {
            bin.extend_from_slice(&idx.to_le_bytes());
            bin.extend_from_slice(&pad.to_le_bytes());
        }
        let bv1_len = bin.len() - bv1_off;

        let doc = json!({
            "asset": { "version": "2.0" },
            "meshes": [{
                "name": "offset_tri",
                "primitives": [{
                    "attributes": { "POSITION": 0 },
                    "indices": 1
                }]
            }],
            "bufferViews": [
                { "buffer": 0, "byteOffset": bv0_off, "byteLength": bv0_len, "byteStride": 16 },
                { "buffer": 0, "byteOffset": bv1_off, "byteLength": bv1_len, "byteStride": 4 }
            ],
            "accessors": [
                { "bufferView": 0, "byteOffset": 4, "componentType": COMPONENT_FLOAT, "count": 3, "type": "VEC3" },
                { "bufferView": 1, "byteOffset": 2, "componentType": COMPONENT_UNSIGNED_SHORT, "count": 3, "type": "SCALAR" }
            ]
        });

        let glb = pack_glb(&doc, &bin);
        let mesh = parse_glb_to_static_mesh(&glb, "fallback").unwrap();
        assert_eq!(mesh.vertices.len(), 3);
        assert_eq!(mesh.vertices[1].position, [2.0, 0.0, 0.0]);
        assert_eq!(mesh.triangles, vec![[0, 1, 2]]);

        // Unknown GLB chunk after BIN must be ignored safely.
        let mut with_custom = glb.clone();
        with_custom.extend_from_slice(&4u32.to_le_bytes());
        with_custom.extend_from_slice(b"CUST");
        with_custom.extend_from_slice(b"data");
        let new_total = with_custom.len() as u32;
        with_custom[8..12].copy_from_slice(&new_total.to_le_bytes());
        assert!(parse_glb_to_static_mesh(&with_custom, "fallback").is_ok());

        // Duplicate BIN chunk must be rejected.
        let mut with_dup_bin = glb.clone();
        with_dup_bin.extend_from_slice(&4u32.to_le_bytes());
        with_dup_bin.extend_from_slice(b"BIN\0");
        with_dup_bin.extend_from_slice(&[0; 4]);
        let dup_total = with_dup_bin.len() as u32;
        with_dup_bin[8..12].copy_from_slice(&dup_total.to_le_bytes());
        assert!(parse_glb_to_static_mesh(&with_dup_bin, "fallback").is_err());

        // Sparse and normalized accessors must be rejected.
        let mut sparse_doc = doc.clone();
        sparse_doc["accessors"][0]["sparse"] = json!({ "count": 1 });
        assert!(parse_glb_to_static_mesh(&pack_glb(&sparse_doc, &bin), "fallback").is_err());
        let mut norm_doc = doc.clone();
        norm_doc["accessors"][0]["normalized"] = json!(true);
        assert!(parse_glb_to_static_mesh(&pack_glb(&norm_doc, &bin), "fallback").is_err());
    }
}
