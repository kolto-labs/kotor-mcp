//! Lossless typed JSON (`kq-typed-1`) serialization and deserialization.
//!
//! Unlike `kq_format`'s lossy display projection (which collapses GFF integer
//! widths and `ExoString`/`ResRef`), `kq-typed-1` records exact `kotor-formats`
//! field types, ordering, struct IDs, TLK `language_id`/`size`, 2DA row labels
//! and cell strings, SSF entries, LIP keyframes, and archive member metadata/bytes.

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use odyssey_formats::erf::{
    ArchiveKind, ErfFile, LocString as ErfLocString, Resource as ErfResource,
};
use odyssey_formats::gff::{ExoLocString, FieldValue, GffField, GffFile, GffStruct};
use odyssey_formats::latin1;
use odyssey_formats::lip::{Keyframe, LipFile, Shape};
use odyssey_formats::ssf::{SsfFile, ENTRY_LABELS};
use odyssey_formats::tlk::TlkFile;
use odyssey_formats::twoda;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::doc::{normalize_gff_type_tag, Doc, GffType};
use crate::error::{EditError, Result};

/// Schema identifier emitted and validated on every typed JSON document.
pub const SCHEMA_VERSION: &str = "kq-typed-1";

/// Serialize any editable [`Doc`] into lossless `kq-typed-1` JSON.
pub fn to_typed_json(doc: &Doc) -> Value {
    match doc {
        Doc::Gff(gff) => json!({
            "schema": SCHEMA_VERSION,
            "format": "GFF",
            "file_type": gff.type_name(),
            "struct_id": gff.root.type_id,
            "fields": gff.root.fields().iter().map(field_to_json).collect::<Vec<_>>(),
        }),
        Doc::TwoDa(twoda) => {
            let cols: Vec<&str> = (0..twoda.column_count())
                .filter_map(|c| twoda.column_label(c).ok())
                .collect();
            let rows: Vec<Value> = (0..twoda.row_count())
                .filter_map(|r| {
                    let label = twoda.row_label(r).ok()?;
                    let cells: Vec<&str> = (0..twoda.column_count())
                        .map(|c| twoda.cell(r, c).unwrap_or(twoda::default_cell()))
                        .collect();
                    Some(json!({ "label": label, "cells": cells }))
                })
                .collect();
            json!({
                "schema": SCHEMA_VERSION,
                "format": "2DA",
                "columns": cols,
                "rows": rows,
            })
        }
        Doc::Tlk(tlk) => {
            let entries: Vec<Value> = tlk
                .entries()
                .iter()
                .map(|e| {
                    json!({
                        "flags": e.flags,
                        "sound": e.sound_name(),
                        "volume_variance": e.volume_variance,
                        "pitch_variance": e.pitch_variance,
                        "sound_length": f32_to_json(e.sound_length),
                        "size": e.size,
                        "text": e.text,
                    })
                })
                .collect();
            json!({
                "schema": SCHEMA_VERSION,
                "format": "TLK",
                "language_id": tlk.language_id,
                "entries": entries,
            })
        }
        Doc::Ssf(ssf) => {
            let mut entries = Map::new();
            for (label, &val) in ENTRY_LABELS.iter().zip(ssf.entries().iter()) {
                entries.insert((*label).to_string(), json!(val));
            }
            json!({
                "schema": SCHEMA_VERSION,
                "format": "SSF",
                "entries": entries,
            })
        }
        Doc::Ncs(bytes) | Doc::Ltr(bytes) => {
            json!({
                "schema": SCHEMA_VERSION,
                "format": doc.format_name(),
                "data_base64": BASE64.encode(bytes),
            })
        }
        Doc::Lip(lip) => {
            let mut track = kq_format::text::lip_to_json(lip);
            track["schema"] = json!(SCHEMA_VERSION);
            track["format"] = json!("LIP");
            track
        }
        Doc::Archive(erf) => {
            let kind = archive_kind_str(erf.kind);
            let loc_strings: Vec<Value> = erf
                .loc_strings
                .iter()
                .map(|ls| json!({ "language_id": ls.language_id, "text": ls.text }))
                .collect();
            let resources: Vec<Value> = erf
                .resources()
                .iter()
                .map(|r| {
                    let ext = odyssey_formats::erf::res_type_to_extension(r.res_type);
                    let mut resource = json!({
                        "resref": r.resref,
                        "res_type": r.res_type,
                        "ext": ext,
                        "reserved_erf": r.reserved_erf,
                        "reserved_rim": r.reserved_rim,
                        "data_base64": BASE64.encode(&r.data),
                    });
                    if odyssey_formats::text::string_to_resref(&r.resref) != r.resref {
                        resource["resref_exact"] = Value::Bool(true);
                    }
                    resource
                })
                .collect();
            let mut archive = json!({
                "schema": SCHEMA_VERSION,
                "format": "ARCHIVE",
                "ordered_directory": true,
                "kind": kind,
                "loc_string_strref": erf.loc_string_strref,
                "loc_strings": loc_strings,
                "rim_unknown": erf.rim_unknown,
                "resources": resources,
            });
            if let Some((year, day)) = erf.build_stamp() {
                archive["build_stamp"] = json!({ "year": year, "day": day });
            }
            archive
        }
    }
}

/// Reconstruct a [`Doc`] from `kq-typed-1` JSON.
pub fn from_typed_json(val: &Value) -> Result<Doc> {
    let obj = val
        .as_object()
        .ok_or_else(|| EditError::Schema("expected JSON object".into()))?;
    let schema = obj
        .get("schema")
        .and_then(Value::as_str)
        .ok_or_else(|| EditError::Schema("missing `schema` field".into()))?;
    if schema != SCHEMA_VERSION {
        return Err(EditError::Schema(format!(
            "unsupported schema `{schema}`; expected `{SCHEMA_VERSION}`"
        )));
    }
    let format = obj
        .get("format")
        .and_then(Value::as_str)
        .ok_or_else(|| EditError::Schema("missing `format` field".into()))?;

    match format.to_ascii_uppercase().as_str() {
        "GFF" => gff_from_json(obj),
        "2DA" => twoda_from_json(obj),
        "TLK" => tlk_from_json(obj),
        "SSF" => ssf_from_json(obj),
        "LIP" => lip_from_json(val),
        format @ ("NCS" | "LTR") => {
            let encoded = obj
                .get("data_base64")
                .and_then(Value::as_str)
                .ok_or_else(|| EditError::Schema(format!("{format} missing data_base64")))?;
            let bytes = BASE64
                .decode(encoded)
                .map_err(|e| EditError::Schema(format!("invalid {format} base64: {e}")))?;
            let extension = format.to_ascii_lowercase();
            Doc::parse(&bytes, &extension, &format!("from-typed.{extension}"))
        }
        "ARCHIVE" | "ERF" | "MOD" | "RIM" | "SAV" => archive_from_json(obj),
        other => Err(EditError::Schema(format!("unsupported format `{other}`"))),
    }
}

/// True when `value` parses cleanly as a `kq-typed-1` document.
pub fn is_typed_json(val: &Value) -> bool {
    val.get("schema").and_then(Value::as_str) == Some(SCHEMA_VERSION)
}

pub(crate) fn gff_struct_to_json(node: &GffStruct) -> Value {
    json!({
        "struct_id": node.type_id,
        "fields": node.fields().iter().map(field_to_json).collect::<Vec<_>>(),
    })
}

pub(crate) fn gff_struct_from_json(val: &Value) -> Result<GffStruct> {
    let obj = val
        .as_object()
        .ok_or_else(|| EditError::Schema("GFF struct must be a JSON object".into()))?;
    let struct_id = obj
        .get("struct_id")
        .and_then(Value::as_u64)
        .ok_or_else(|| EditError::Schema("GFF struct missing u32 `struct_id`".into()))?;
    let struct_id = u32::try_from(struct_id)
        .map_err(|_| EditError::Schema("GFF `struct_id` out of u32 range".into()))?;
    let fields_arr = obj
        .get("fields")
        .and_then(Value::as_array)
        .ok_or_else(|| EditError::Schema("GFF struct missing `fields` array".into()))?;

    let mut st = GffStruct::new();
    st.type_id = struct_id;
    for f in fields_arr {
        st.add_field(field_from_json(f)?);
    }
    Ok(st)
}

pub(crate) fn field_value_to_json(val: &FieldValue) -> Value {
    match val {
        FieldValue::Byte(v) => json!(v),
        FieldValue::Char(v) => json!(v),
        FieldValue::Word(v) => json!(v),
        FieldValue::Short(v) => json!(v),
        FieldValue::Dword(v) => json!(v),
        FieldValue::Int(v) => json!(v),
        FieldValue::Dword64(bytes) => json!(u64::from_le_bytes(*bytes).to_string()),
        FieldValue::Int64(v) => json!(v),
        FieldValue::Float(v) => f32_to_json(*v),
        FieldValue::Double(v) if v.is_finite() => json!(v),
        FieldValue::Double(v) => json!({ "bits": format!("0x{:016x}", v.to_bits()) }),
        FieldValue::ExoString(s) => json!(s),
        FieldValue::ResRef(s) => json!(s),
        FieldValue::ExoLocString(loc) => {
            let mut strings = Map::new();
            for sub in &loc.substrings {
                strings.insert(sub.string_id.to_string(), json!(sub.text));
            }
            let strref: i64 = if loc.strref == u32::MAX {
                -1
            } else {
                i64::from(loc.strref)
            };
            json!({ "strref": strref, "strings": strings })
        }
        FieldValue::Void(bytes) => json!(BASE64.encode(bytes)),
        FieldValue::Struct(st) => gff_struct_to_json(st),
        FieldValue::List(items) => json!(items.iter().map(gff_struct_to_json).collect::<Vec<_>>()),
        FieldValue::Orientation(q) => json!(q.map(f32_to_json)),
        FieldValue::Position(p) => json!(p.map(f32_to_json)),
        FieldValue::StrRef { byte_size, value } => {
            json!({ "byte_size": byte_size, "value": value })
        }
    }
}

fn field_to_json(field: &GffField) -> Value {
    let ty = GffType::from_field(&field.value).as_str();
    json!({
        "label": field.label(),
        "type": ty,
        "value": field_value_to_json(&field.value),
    })
}

fn field_from_json(val: &Value) -> Result<GffField> {
    let obj = val
        .as_object()
        .ok_or_else(|| EditError::Schema("GFF field must be a JSON object".into()))?;
    let label = obj
        .get("label")
        .and_then(Value::as_str)
        .ok_or_else(|| EditError::Schema("GFF field missing `label`".into()))?;
    let ty_str = obj
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| EditError::Schema(format!("GFF field `{label}` missing `type`")))?;
    let ty: GffType = ty_str.parse()?;
    let raw = obj
        .get("value")
        .ok_or_else(|| EditError::Schema(format!("GFF field `{label}` missing `value`")))?;
    let value = field_value_from_json(ty, raw, label)?;
    Ok(GffField::new(label, value))
}

fn field_value_from_json(ty: GffType, raw: &Value, label: &str) -> Result<FieldValue> {
    match ty {
        GffType::Byte => {
            let n = as_u64(raw, label)?;
            let v = u8::try_from(n).map_err(|_| range_err(label, "Byte"))?;
            Ok(FieldValue::Byte(v))
        }
        GffType::Char => {
            if let Some(s) = raw.as_str() {
                let first = latin1::encode(s)
                    .into_iter()
                    .next()
                    .ok_or_else(|| EditError::Schema(format!("`{label}` Char string is empty")))?;
                return Ok(FieldValue::Char(first));
            }
            if let Some(i) = raw.as_i64() {
                if (0..=255).contains(&i) {
                    return Ok(FieldValue::Char(i as u8));
                }
                if (-128..=127).contains(&i) {
                    return Ok(FieldValue::Char((i as i8) as u8));
                }
            }
            Err(range_err(label, "Char"))
        }
        GffType::Word => {
            let n = as_u64(raw, label)?;
            let v = u16::try_from(n).map_err(|_| range_err(label, "Word"))?;
            Ok(FieldValue::Word(v))
        }
        GffType::Short => {
            let n = as_i64(raw, label)?;
            let v = i16::try_from(n).map_err(|_| range_err(label, "Short"))?;
            Ok(FieldValue::Short(v))
        }
        GffType::Dword => {
            let n = as_i64_or_u64_u32(raw, label)?;
            Ok(FieldValue::Dword(n))
        }
        GffType::Int => {
            let n = as_i64(raw, label)?;
            let v = i32::try_from(n).map_err(|_| range_err(label, "Int"))?;
            Ok(FieldValue::Int(v))
        }
        GffType::Dword64 => {
            let v = if let Some(s) = raw.as_str() {
                s.trim()
                    .parse::<u64>()
                    .map_err(|_| range_err(label, "Dword64"))?
            } else {
                as_u64(raw, label)?
            };
            Ok(FieldValue::Dword64(v.to_le_bytes()))
        }
        GffType::Int64 => {
            let v = if let Some(s) = raw.as_str() {
                s.trim()
                    .parse::<i64>()
                    .map_err(|_| range_err(label, "Int64"))?
            } else {
                as_i64(raw, label)?
            };
            Ok(FieldValue::Int64(v))
        }
        GffType::Float => Ok(FieldValue::Float(parse_f32(raw, label)?)),
        GffType::Double => {
            if let Some(value) = raw.as_f64() {
                return Ok(FieldValue::Double(value));
            }
            let value = f64::from_bits(nonfinite_bits(raw, 16, label, "Double")?);
            if value.is_finite() {
                return Err(float_schema_error(label, "Double"));
            }
            Ok(FieldValue::Double(value))
        }
        GffType::ExoString => {
            let s = raw
                .as_str()
                .ok_or_else(|| EditError::Schema(format!("`{label}` must be a string")))?;
            Ok(FieldValue::ExoString(s.to_string()))
        }
        GffType::ResRef => {
            let s = raw
                .as_str()
                .ok_or_else(|| EditError::Schema(format!("`{label}` must be a string")))?;
            Ok(FieldValue::ResRef(odyssey_formats::gff::normalize_resref(
                s,
            )))
        }
        GffType::ExoLocString => {
            let obj = raw.as_object().ok_or_else(|| {
                EditError::Schema(format!("`{label}` ExoLocString must be a JSON object"))
            })?;
            let strref_raw = obj
                .get("strref")
                .and_then(Value::as_i64)
                .ok_or_else(|| EditError::Schema(format!("`{label}` missing `strref`")))?;
            let strref = if strref_raw < 0 {
                u32::MAX
            } else {
                u32::try_from(strref_raw).map_err(|_| range_err(label, "strref"))?
            };
            let mut loc = ExoLocString::new(strref);
            if let Some(strings) = obj.get("strings").and_then(Value::as_object) {
                for (lang_k, text_v) in strings {
                    let lang_id: i32 = lang_k.parse().map_err(|_| {
                        EditError::Schema(format!(
                            "`{label}` invalid language id `{lang_k}` in strings"
                        ))
                    })?;
                    let text = text_v.as_str().ok_or_else(|| {
                        EditError::Schema(format!("`{label}` substring text must be a string"))
                    })?;
                    loc.add_string(lang_id, text)?;
                }
            }
            Ok(FieldValue::ExoLocString(loc))
        }
        GffType::Void => {
            let s = raw.as_str().ok_or_else(|| {
                EditError::Schema(format!("`{label}` Void value must be base64 string"))
            })?;
            let bytes = BASE64
                .decode(s)
                .map_err(|e| EditError::Schema(format!("`{label}` invalid base64: {e}")))?;
            Ok(FieldValue::Void(bytes))
        }
        GffType::Struct => Ok(FieldValue::Struct(gff_struct_from_json(raw)?)),
        GffType::List => {
            let arr = raw
                .as_array()
                .ok_or_else(|| EditError::Schema(format!("`{label}` List must be an array")))?;
            let items = arr
                .iter()
                .map(gff_struct_from_json)
                .collect::<Result<Vec<_>>>()?;
            Ok(FieldValue::List(items))
        }
        GffType::Orientation => {
            let floats = parse_float_array::<4>(raw, label, "Orientation")?;
            Ok(FieldValue::Orientation(floats))
        }
        GffType::Position => {
            let floats = parse_float_array::<3>(raw, label, "Position")?;
            Ok(FieldValue::Position(floats))
        }
        GffType::StrRef => {
            let obj = raw
                .as_object()
                .ok_or_else(|| EditError::Schema(format!("`{label}` StrRef must be an object")))?;
            let byte_size = obj
                .get("byte_size")
                .and_then(Value::as_u64)
                .map(|n| u32::try_from(n).map_err(|_| range_err(label, "byte_size")))
                .transpose()?
                .unwrap_or(4);
            let value = obj
                .get("value")
                .and_then(Value::as_i64)
                .ok_or_else(|| EditError::Schema(format!("`{label}` StrRef missing `value`")))?;
            let value = i32::try_from(value).map_err(|_| range_err(label, "StrRef"))?;
            Ok(FieldValue::StrRef { byte_size, value })
        }
    }
}

fn gff_from_json(obj: &Map<String, Value>) -> Result<Doc> {
    let file_type = obj
        .get("file_type")
        .and_then(Value::as_str)
        .ok_or_else(|| EditError::Schema("GFF JSON missing `file_type`".into()))?;
    let tag = normalize_gff_type_tag(file_type);
    let mut gff = GffFile::new_file(&tag, "from-typed.gff");
    let root_val = Value::Object(obj.clone());
    gff.root = gff_struct_from_json(&root_val)?;
    Ok(Doc::Gff(gff))
}

fn twoda_from_json(obj: &Map<String, Value>) -> Result<Doc> {
    let cols_val = obj
        .get("columns")
        .and_then(Value::as_array)
        .ok_or_else(|| EditError::Schema("2DA JSON missing `columns`".into()))?;
    let cols: Vec<&str> = cols_val
        .iter()
        .map(|v| {
            v.as_str()
                .ok_or_else(|| EditError::Schema("2DA column name must be a string".into()))
        })
        .collect::<Result<Vec<_>>>()?;

    let rows_val = obj
        .get("rows")
        .and_then(Value::as_array)
        .ok_or_else(|| EditError::Schema("2DA JSON missing `rows`".into()))?;

    let mut owned_rows: Vec<(String, Vec<String>)> = Vec::with_capacity(rows_val.len());
    for (idx, row) in rows_val.iter().enumerate() {
        let r_obj = row
            .as_object()
            .ok_or_else(|| EditError::Schema(format!("2DA row {idx} must be an object")))?;
        let label = r_obj
            .get("label")
            .and_then(Value::as_str)
            .ok_or_else(|| EditError::Schema(format!("2DA row {idx} missing `label`")))?
            .to_string();
        let cells_val = r_obj
            .get("cells")
            .and_then(Value::as_array)
            .ok_or_else(|| EditError::Schema(format!("2DA row {idx} missing `cells`")))?;
        if cells_val.len() != cols.len() {
            return Err(EditError::Schema(format!(
                "2DA row {idx} has {} cells, expected {}",
                cells_val.len(),
                cols.len()
            )));
        }
        let cells = cells_val
            .iter()
            .map(|c| {
                c.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| EditError::Schema(format!("2DA row {idx} cell must be string")))
            })
            .collect::<Result<Vec<_>>>()?;
        owned_rows.push((label, cells));
    }

    let row_refs: Vec<(&str, Vec<&str>)> = owned_rows
        .iter()
        .map(|(l, cs)| (l.as_str(), cs.iter().map(String::as_str).collect()))
        .collect();
    Ok(Doc::TwoDa(twoda::build(&cols, &row_refs)))
}

fn tlk_from_json(obj: &Map<String, Value>) -> Result<Doc> {
    let language_id = obj
        .get("language_id")
        .and_then(Value::as_u64)
        .map(|n| u32::try_from(n).map_err(|_| range_err("language_id", "u32")))
        .transpose()?
        .unwrap_or(0);
    let entries_val = obj
        .get("entries")
        .and_then(Value::as_array)
        .ok_or_else(|| EditError::Schema("TLK JSON missing `entries`".into()))?;

    if entries_val.is_empty() {
        let mut tlk = TlkFile::new_file();
        tlk.language_id = language_id;
        return Ok(Doc::Tlk(tlk));
    }

    // Build TLK V3.0 bytes directly and parse via `TlkFile::parse` so that
    // both `language_id` and explicit `size` (including padded/NUL cases)
    // round-trip faithfully.
    let count = entries_val.len();
    let header_size = 20usize;
    let record_size = 40usize;
    let text_base = header_size + count * record_size;

    let mut out = Vec::with_capacity(text_base + count * 32);
    out.extend_from_slice(b"TLK V3.0");
    out.extend_from_slice(&language_id.to_le_bytes());
    out.extend_from_slice(&(count as u32).to_le_bytes());
    out.extend_from_slice(&(text_base as u32).to_le_bytes());

    let mut texts: Vec<(Vec<u8>, u32)> = Vec::with_capacity(count);
    for (idx, item) in entries_val.iter().enumerate() {
        let e = item
            .as_object()
            .ok_or_else(|| EditError::Schema(format!("TLK entry {idx} must be an object")))?;
        let flags = e
            .get("flags")
            .and_then(Value::as_u64)
            .map(|n| u32::try_from(n).map_err(|_| range_err("flags", "u32")))
            .transpose()?
            .unwrap_or(0);
        let sound = e.get("sound").and_then(Value::as_str).unwrap_or("");
        let volume_variance = e
            .get("volume_variance")
            .and_then(Value::as_u64)
            .map(|n| u32::try_from(n).map_err(|_| range_err("volume_variance", "u32")))
            .transpose()?
            .unwrap_or(0);
        let pitch_variance = e
            .get("pitch_variance")
            .and_then(Value::as_u64)
            .map(|n| u32::try_from(n).map_err(|_| range_err("pitch_variance", "u32")))
            .transpose()?
            .unwrap_or(0);
        let sound_length = match e.get("sound_length") {
            Some(value @ (Value::Number(_) | Value::Object(_))) => {
                parse_f32(value, "sound_length")?
            }
            _ => 0.0,
        };
        let text = e.get("text").and_then(Value::as_str).unwrap_or("");
        let encoded = latin1::encode(text);
        let size = e
            .get("size")
            .and_then(Value::as_u64)
            .map(|n| u32::try_from(n).map_err(|_| range_err("size", "u32")))
            .transpose()?
            .unwrap_or(encoded.len() as u32);

        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&latin1::encode_fixed::<16>(sound));
        out.extend_from_slice(&volume_variance.to_le_bytes());
        out.extend_from_slice(&pitch_variance.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // offset placeholder
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&sound_length.to_bits().to_le_bytes());

        texts.push((encoded, size));
    }

    for (idx, (encoded, size)) in texts.into_iter().enumerate() {
        let offset = if encoded.is_empty() && size == 0 {
            0
        } else {
            (out.len() - text_base) as u32
        };
        let at = header_size + idx * record_size + 28;
        out[at..at + 4].copy_from_slice(&offset.to_le_bytes());
        out.extend_from_slice(&encoded);
        if (size as usize) > encoded.len() {
            out.resize(out.len() + (size as usize - encoded.len()), 0);
        }
    }

    Ok(Doc::Tlk(TlkFile::parse(&out, "from-typed.tlk")?))
}

fn lip_from_json(value: &Value) -> Result<Doc> {
    #[derive(Deserialize)]
    struct Track {
        length: f32,
        keyframes: Vec<Frame>,
    }

    #[derive(Deserialize)]
    struct Frame {
        time: f32,
        shape: u8,
    }

    let track =
        Track::deserialize(value).map_err(|err| EditError::Schema(format!("LIP: {err}")))?;
    let lip = LipFile {
        length: track.length,
        keyframes: track
            .keyframes
            .into_iter()
            .map(|frame| Keyframe {
                time: frame.time,
                shape: Shape(frame.shape),
            })
            .collect(),
    };
    Ok(Doc::Lip(lip))
}

fn ssf_from_json(obj: &Map<String, Value>) -> Result<Doc> {
    let entries_obj = obj
        .get("entries")
        .and_then(Value::as_object)
        .ok_or_else(|| EditError::Schema("SSF JSON missing `entries` object".into()))?;

    let mut bytes = Vec::with_capacity(12 + 40 * 4);
    bytes.extend_from_slice(b"SSF V1.1");
    bytes.extend_from_slice(&12u32.to_le_bytes());
    for _ in 0..40 {
        bytes.extend_from_slice(&u32::MAX.to_le_bytes());
    }
    let mut ssf = SsfFile::parse(&bytes, "from-typed.ssf")?;
    for (label, v) in entries_obj {
        let val = if let Some(n) = v.as_u64() {
            u32::try_from(n).map_err(|_| range_err(label, "u32"))?
        } else if let Some(i) = v.as_i64() {
            if i == -1 {
                u32::MAX
            } else {
                u32::try_from(i).map_err(|_| range_err(label, "u32"))?
            }
        } else {
            return Err(EditError::Schema(format!(
                "SSF entry `{label}` must be an integer StrRef"
            )));
        };
        ssf.set_entry(label, val)?;
    }
    Ok(Doc::Ssf(ssf))
}

fn archive_metadata_integer(
    value: Option<&Value>,
    field: &str,
    maximum: u64,
    ordered: bool,
) -> Result<u64> {
    let Some(value) = value else {
        return Ok(0);
    };
    let number = value.as_u64();
    if ordered {
        return number.filter(|&number| number <= maximum).ok_or_else(|| {
            EditError::Schema(format!(
                "ordered archive {field} must be an integer in 0..={maximum}"
            ))
        });
    }
    Ok(number.unwrap_or(0))
}

fn archive_from_json(obj: &Map<String, Value>) -> Result<Doc> {
    let kind_str = obj.get("kind").and_then(Value::as_str).unwrap_or("erf");
    let kind = match kind_str.to_ascii_lowercase().as_str() {
        "erf" => ArchiveKind::Erf,
        "mod" => ArchiveKind::Mod,
        "sav" => ArchiveKind::Sav,
        "hak" => ArchiveKind::Hak,
        "rim" => ArchiveKind::Rim,
        other => return Err(EditError::Schema(format!("unknown archive kind `{other}`"))),
    };

    let ordered = match obj.get("ordered_directory") {
        Some(Value::Bool(value)) => *value,
        None => false,
        Some(_) => {
            return Err(EditError::Schema(
                "ordered_directory must be a boolean".into(),
            ))
        }
    };
    let path = format!("from-typed.{kind_str}");
    let mut doc = Doc::Archive(ErfFile::create(&path, kind));
    let mut directory = Vec::new();
    let resources = obj.get("resources").and_then(Value::as_array);
    if ordered && resources.is_none() {
        return Err(EditError::Schema(
            "ordered archive resources must be an array".into(),
        ));
    }
    if let Some(resources) = resources {
        for (idx, item) in resources.iter().enumerate() {
            let r_obj = item
                .as_object()
                .ok_or_else(|| EditError::Schema(format!("archive resource {idx} not object")))?;
            let resref = r_obj.get("resref").and_then(Value::as_str).ok_or_else(|| {
                EditError::Schema(format!("archive resource {idx} missing resref"))
            })?;
            let b64 = r_obj
                .get("data_base64")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    EditError::Schema(format!("archive resource {idx} missing data_base64"))
                })?;
            let bytes = BASE64.decode(b64).map_err(|e| {
                EditError::Schema(format!("archive resource {idx} invalid base64: {e}"))
            })?;
            if let Some(id) = r_obj.get("res_type") {
                let res_type = id
                    .as_u64()
                    .and_then(|id| u16::try_from(id).ok())
                    .ok_or_else(|| {
                        EditError::Schema(format!("archive resource {idx} invalid res_type"))
                    })?;
                if resref.is_empty() || resref.contains(['/', '\\']) {
                    return Err(EditError::Schema(format!(
                        "archive resource {idx} invalid resref"
                    )));
                }
                let resource = ErfResource {
                    resref: resref.to_string(),
                    res_type,
                    reserved_erf: archive_metadata_integer(
                        r_obj.get("reserved_erf"),
                        "reserved_erf",
                        u16::MAX.into(),
                        ordered,
                    )? as u16,
                    reserved_rim: archive_metadata_integer(
                        r_obj.get("reserved_rim"),
                        "reserved_rim",
                        u16::MAX.into(),
                        ordered,
                    )? as u16,
                    data: bytes,
                };
                let exact = match r_obj.get("resref_exact") {
                    Some(Value::Bool(value)) => *value,
                    None => false,
                    Some(_) => {
                        return Err(EditError::Schema(format!(
                            "archive resource {idx} resref_exact must be a boolean"
                        )));
                    }
                };
                if ordered {
                    directory.push(resource);
                } else {
                    let Doc::Archive(erf) = &mut doc else {
                        unreachable!()
                    };
                    if exact {
                        erf.upsert_exact_resource(resource)?;
                    } else {
                        erf.upsert_resource(resource)?;
                    }
                }
            } else {
                if ordered {
                    return Err(EditError::Schema(format!(
                        "ordered archive resource {idx} missing res_type"
                    )));
                }
                let ext = r_obj
                    .get("ext")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        EditError::Schema(format!("archive resource {idx} missing ext"))
                    })?;
                doc.add_archive_member(&format!("{resref}.{ext}"), &bytes, true)?;
            }
        }
    }
    let Doc::Archive(mut erf) = doc else {
        unreachable!()
    };
    if ordered {
        erf = match obj.get("build_stamp") {
            None => ErfFile::from_ordered_resources(&path, kind, directory)?,
            Some(_) if matches!(kind, ArchiveKind::Rim) => {
                return Err(EditError::Schema(
                    "build_stamp is not supported for RIM archives".into(),
                ));
            }
            Some(stamp) => {
                let stamp = stamp
                    .as_object()
                    .ok_or_else(|| EditError::Schema("build_stamp must be an object".into()))?;
                let word = |field: &str| -> Result<u32> {
                    stamp
                        .get(field)
                        .ok_or_else(|| {
                            EditError::Schema(format!("build_stamp.{field} is required"))
                        })?
                        .as_u64()
                        .and_then(|value| u32::try_from(value).ok())
                        .ok_or_else(|| {
                            EditError::Schema(format!("build_stamp.{field} must be a u32"))
                        })
                };
                let build_stamp = (word("year")?, word("day")?);
                ErfFile::from_ordered_resources_with_build_stamp(
                    &path,
                    kind,
                    directory,
                    build_stamp,
                )?
            }
        };
    }
    erf.loc_string_strref = archive_metadata_integer(
        obj.get("loc_string_strref"),
        "loc_string_strref",
        u32::MAX.into(),
        ordered,
    )? as u32;
    erf.rim_unknown = archive_metadata_integer(
        obj.get("rim_unknown"),
        "rim_unknown",
        u32::MAX.into(),
        ordered,
    )? as u32;
    if let Some(arr) = obj.get("loc_strings").and_then(Value::as_array) {
        for item in arr {
            let language_id = archive_metadata_integer(
                item.get("language_id"),
                "language_id",
                u32::MAX.into(),
                ordered,
            )? as u32;
            let text = item
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            erf.loc_strings.push(ErfLocString { language_id, text });
        }
    }

    Ok(Doc::Archive(erf))
}

fn archive_kind_str(kind: ArchiveKind) -> &'static str {
    match kind {
        ArchiveKind::Erf => "erf",
        ArchiveKind::Mod => "mod",
        ArchiveKind::Sav => "sav",
        ArchiveKind::Hak => "hak",
        ArchiveKind::Rim => "rim",
    }
}

fn as_u64(raw: &Value, label: &str) -> Result<u64> {
    raw.as_u64()
        .ok_or_else(|| EditError::Schema(format!("`{label}` must be an unsigned integer")))
}

fn as_i64(raw: &Value, label: &str) -> Result<i64> {
    raw.as_i64()
        .ok_or_else(|| EditError::Schema(format!("`{label}` must be a signed integer")))
}

fn as_i64_or_u64_u32(raw: &Value, label: &str) -> Result<u32> {
    if let Some(n) = raw.as_u64() {
        u32::try_from(n).map_err(|_| range_err(label, "Dword"))
    } else if let Some(i) = raw.as_i64() {
        if i == -1 {
            Ok(u32::MAX)
        } else {
            u32::try_from(i).map_err(|_| range_err(label, "Dword"))
        }
    } else {
        Err(EditError::Schema(format!(
            "`{label}` must be an unsigned integer"
        )))
    }
}

fn f32_to_json(value: f32) -> Value {
    if value.is_finite() {
        json!(value)
    } else {
        json!({ "bits": format!("0x{:08x}", value.to_bits()) })
    }
}

fn float_schema_error(label: &str, ty: &str) -> EditError {
    EditError::Schema(format!(
        "`{label}` must be a {ty} number or a nonfinite {ty} bits object"
    ))
}

fn nonfinite_bits(raw: &Value, width: usize, label: &str, ty: &str) -> Result<u64> {
    let hex = raw
        .as_object()
        .filter(|object| object.len() == 1)
        .and_then(|object| object.get("bits"))
        .and_then(Value::as_str)
        .and_then(|bits| bits.strip_prefix("0x"))
        .filter(|hex| hex.len() == width && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .ok_or_else(|| float_schema_error(label, ty))?;
    u64::from_str_radix(hex, 16).map_err(|_| float_schema_error(label, ty))
}

fn parse_f32(raw: &Value, label: &str) -> Result<f32> {
    if let Some(number) = raw.as_f64() {
        let value = number as f32;
        if value.is_finite() {
            return Ok(value);
        }
        return Err(range_err(label, "Float"));
    }
    let value = f32::from_bits(nonfinite_bits(raw, 8, label, "Float")? as u32);
    if value.is_finite() {
        return Err(float_schema_error(label, "Float"));
    }
    Ok(value)
}

fn parse_float_array<const N: usize>(raw: &Value, label: &str, name: &str) -> Result<[f32; N]> {
    let arr = raw.as_array().ok_or_else(|| {
        EditError::Schema(format!("`{label}` {name} must be an array of {N} floats"))
    })?;
    if arr.len() != N {
        return Err(EditError::Schema(format!(
            "`{label}` {name} expected {N} elements, got {}",
            arr.len()
        )));
    }
    let mut out = [0.0f32; N];
    for (slot, item) in out.iter_mut().zip(arr) {
        *slot = parse_f32(item, label)?;
    }
    Ok(out)
}

fn range_err(label: &str, ty: &str) -> EditError {
    EditError::Schema(format!("value out of range for `{label}` ({ty})"))
}
