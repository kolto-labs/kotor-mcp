//! High-level `get`, `set`, `unset`, and `add` operations over [`Doc`].

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use odyssey_formats::gff::{ExoLocString, FieldValue, GffField, GffFile, GffStruct};
use odyssey_formats::latin1;
use odyssey_formats::tlk::{
    TlkEntry, FLAG_SOUND_LENGTH_PRESENT, FLAG_SOUND_PRESENT, FLAG_TEXT_PRESENT,
};
use odyssey_formats::twoda::TwoDaFile;
use serde_json::{json, Map, Value};

use crate::doc::{Doc, GffType};
use crate::error::{EditError, Result};
use crate::path::{resolve_ssf_label, GffPath, TlkField, TlkPath, TwoDaPath, TwoDaRowRef};
use crate::typed_json::{field_value_to_json, gff_struct_from_json, gff_struct_to_json};

/// Read the JSON value at `path` within `doc`.
pub fn get(doc: &Doc, path: &str) -> Result<Value> {
    match doc {
        Doc::Ncs(_) => Err(EditError::TypeMismatch {
            path: path.to_string(),
            message: "NCS is opaque; use native or typed export and import".into(),
        }),
        Doc::Ltr(_) => Err(EditError::TypeMismatch {
            path: path.to_string(),
            message: "use `ltr-edit` to change LTR probabilities".into(),
        }),
        Doc::Lip(_) => Err(EditError::TypeMismatch {
            path: path.to_string(),
            message: "use typed `export` and `import` to work with LIP tracks".into(),
        }),
        Doc::Gff(gff) => get_gff(gff, path),
        Doc::TwoDa(twoda) => get_twoda(twoda, path),
        Doc::Tlk(tlk) => get_tlk(tlk, path),
        Doc::Ssf(ssf) => {
            let label = resolve_ssf_label(path)?;
            let v = ssf.entry(label)?;
            Ok(json!(v))
        }
        Doc::Archive(erf) => {
            let trimmed = path.trim();
            let member = erf
                .resources()
                .iter()
                .find(|r| r.file_name().eq_ignore_ascii_case(trimmed))
                .ok_or_else(|| EditError::NotFound {
                    path: path.to_string(),
                })?;
            Ok(json!({
                "resref": member.resref,
                "res_type": member.res_type,
                "ext": odyssey_formats::erf::res_type_to_extension(member.res_type),
                "size": member.data.len(),
            }))
        }
    }
}

/// Set `path` in `doc` to `value`. Creating missing GFF fields requires `new_type`.
pub fn set(doc: &mut Doc, path: &str, value: &str, new_type: Option<GffType>) -> Result<()> {
    match doc {
        Doc::Ncs(_) => Err(EditError::TypeMismatch {
            path: path.to_string(),
            message: "NCS is opaque; use native or typed export and import".into(),
        }),
        Doc::Ltr(_) => Err(EditError::TypeMismatch {
            path: path.to_string(),
            message: "use `ltr-edit` to change LTR probabilities".into(),
        }),
        Doc::Lip(_) => Err(EditError::TypeMismatch {
            path: path.to_string(),
            message: "use typed `export` and `import` to work with LIP tracks".into(),
        }),
        Doc::Gff(gff) => set_gff(gff, path, value, new_type),
        Doc::TwoDa(twoda) => {
            if new_type.is_some() {
                return Err(EditError::TypeMismatch {
                    path: path.to_string(),
                    message: "--type only applies to GFF fields".into(),
                });
            }
            let parsed = TwoDaPath::parse(path)?;
            let (row_ref, col_name) = parsed.require_cell(path)?;
            let row = resolve_twoda_row(twoda, row_ref, path)?;
            let col = twoda.column_by_label(col_name)?;
            twoda.set_cell(row, col, value)?;
            Ok(())
        }
        Doc::Tlk(tlk) => {
            if new_type.is_some() {
                return Err(EditError::TypeMismatch {
                    path: path.to_string(),
                    message: "--type only applies to GFF fields".into(),
                });
            }
            let parsed = TlkPath::parse(path)?;
            let (strref, field) = parsed.require_field(path)?;
            let mut entry = tlk
                .entry(strref)
                .cloned()
                .ok_or_else(|| EditError::NotFound {
                    path: path.to_string(),
                })?;
            match field {
                TlkField::Text => {
                    entry.text = value.to_string();
                    if value.is_empty() {
                        entry.flags &= !FLAG_TEXT_PRESENT;
                    } else {
                        entry.flags |= FLAG_TEXT_PRESENT;
                    }
                }
                TlkField::Sound => {
                    entry.sound_resref = latin1::encode_fixed::<16>(value);
                    if value.is_empty() {
                        entry.flags &= !FLAG_SOUND_PRESENT;
                    } else {
                        entry.flags |= FLAG_SOUND_PRESENT;
                    }
                }
                TlkField::SoundLength => {
                    let len: f32 = value.trim().parse().map_err(|_| EditError::InvalidValue {
                        path: path.to_string(),
                        expected_type: "f32".into(),
                    })?;
                    entry.sound_length = len;
                    if len == 0.0 {
                        entry.flags &= !FLAG_SOUND_LENGTH_PRESENT;
                    } else {
                        entry.flags |= FLAG_SOUND_LENGTH_PRESENT;
                    }
                }
                TlkField::VolumeVariance => {
                    entry.volume_variance =
                        value.trim().parse().map_err(|_| EditError::InvalidValue {
                            path: path.to_string(),
                            expected_type: "u32".into(),
                        })?;
                }
                TlkField::PitchVariance => {
                    entry.pitch_variance =
                        value.trim().parse().map_err(|_| EditError::InvalidValue {
                            path: path.to_string(),
                            expected_type: "u32".into(),
                        })?;
                }
                TlkField::Flags => {
                    entry.flags = value.trim().parse().map_err(|_| EditError::InvalidValue {
                        path: path.to_string(),
                        expected_type: "u32".into(),
                    })?;
                }
            }
            tlk.replace_entry(strref, entry)?;
            Ok(())
        }
        Doc::Ssf(ssf) => {
            if new_type.is_some() {
                return Err(EditError::TypeMismatch {
                    path: path.to_string(),
                    message: "--type only applies to GFF fields".into(),
                });
            }
            let label = resolve_ssf_label(path)?;
            let parsed_val: u32 = if value.trim() == "-1" {
                u32::MAX
            } else {
                value.trim().parse().map_err(|_| EditError::InvalidValue {
                    path: path.to_string(),
                    expected_type: "u32 or -1".into(),
                })?
            };
            ssf.set_entry(label, parsed_val)?;
            Ok(())
        }
        Doc::Archive(_) => Err(EditError::TypeMismatch {
            path: path.to_string(),
            message: "use `add` to insert or replace archive members, or `rm` to delete them"
                .into(),
        }),
    }
}

/// Delete a GFF field or list item, or clear a 2DA cell to `"****"`, or remove an archive member.
pub fn unset(doc: &mut Doc, path: &str) -> Result<()> {
    match doc {
        Doc::Ncs(_) => Err(EditError::TypeMismatch {
            path: path.to_string(),
            message: "NCS is opaque; use native or typed export and import".into(),
        }),
        Doc::Ltr(_) => Err(EditError::TypeMismatch {
            path: path.to_string(),
            message: "use `ltr-edit` to change LTR probabilities".into(),
        }),
        Doc::Lip(_) => Err(EditError::TypeMismatch {
            path: path.to_string(),
            message: "use typed `export` and `import` to work with LIP tracks".into(),
        }),
        Doc::Gff(gff) => unset_gff(gff, path),
        Doc::TwoDa(twoda) => {
            let parsed = TwoDaPath::parse(path)?;
            let (row_ref, col_name) = parsed.require_cell(path)?;
            let row = resolve_twoda_row(twoda, row_ref, path)?;
            let col = twoda.column_by_label(col_name)?;
            twoda.set_cell(row, col, odyssey_formats::twoda::default_cell())?;
            Ok(())
        }
        Doc::Ssf(ssf) => {
            let label = resolve_ssf_label(path)?;
            ssf.set_entry(label, u32::MAX)?;
            Ok(())
        }
        Doc::Tlk(_) => Err(EditError::TypeMismatch {
            path: path.to_string(),
            message: "TLK entries cannot be deleted without renumbering; overwrite with `set`"
                .into(),
        }),
        Doc::Archive(_) => doc.remove_archive_member(path),
    }
}

/// Append a GFF list item (from typed JSON), add a 2DA row, add a TLK entry, or add an archive member.
pub fn add(doc: &mut Doc, path: &str, payload: Value) -> Result<Value> {
    match doc {
        Doc::Ncs(_) => Err(EditError::TypeMismatch {
            path: path.to_string(),
            message: "NCS is opaque; use native or typed export and import".into(),
        }),
        Doc::Ltr(_) => Err(EditError::TypeMismatch {
            path: path.to_string(),
            message: "use `ltr-edit` to change LTR probabilities".into(),
        }),
        Doc::Lip(_) => Err(EditError::TypeMismatch {
            path: path.to_string(),
            message: "use typed `export` and `import` to work with LIP tracks".into(),
        }),
        Doc::Gff(gff) => {
            let parsed = GffPath::parse(path)?;
            if parsed.selector.is_some() {
                return Err(EditError::InvalidPath {
                    path: path.to_string(),
                    message: "cannot append with a localized selector".into(),
                });
            }
            let st = gff_struct_from_json(&payload)?;
            let Some(list) = gff.list_at_mut(&parsed.kotor_path)? else {
                return Err(EditError::NotFound {
                    path: path.to_string(),
                });
            };
            let idx = list.len();
            list.push(st);
            Ok(json!({ "added_index": idx }))
        }
        Doc::TwoDa(twoda) => {
            let obj = payload.as_object().ok_or_else(|| {
                EditError::Schema("2DA `add` payload must be a JSON object of `{col: val}`".into())
            })?;
            let row = twoda.add_row()?;
            if let Some(label) = obj.get("@label").and_then(Value::as_str) {
                twoda.set_row_label(row, label)?;
            } else if !path.trim().is_empty() && path.trim() != "." && path.trim() != "-" {
                let label = path.trim().strip_prefix('@').unwrap_or(path.trim());
                if !label.is_empty() {
                    twoda.set_row_label(row, label)?;
                }
            }
            for (k, v) in obj {
                if k == "@label" {
                    continue;
                }
                let col = twoda.column_by_label(k)?;
                let cell_str = match v {
                    Value::String(s) => s.clone(),
                    Value::Number(n) => n.to_string(),
                    Value::Bool(b) => if *b { "1" } else { "0" }.to_string(),
                    Value::Null => odyssey_formats::twoda::default_cell().to_string(),
                    _ => {
                        return Err(EditError::Schema(format!(
                            "2DA cell value for column `{k}` must be scalar"
                        )));
                    }
                };
                twoda.set_cell(row, col, &cell_str)?;
            }
            Ok(json!({ "added_row": row }))
        }
        Doc::Tlk(tlk) => {
            let obj = payload.as_object().ok_or_else(|| {
                EditError::Schema("TLK `add` payload must be a JSON object".into())
            })?;
            let text = obj
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let sound = obj.get("sound").and_then(Value::as_str).unwrap_or("");
            let sound_length = obj
                .get("sound_length")
                .and_then(Value::as_f64)
                .unwrap_or(0.0) as f32;
            let volume_variance = obj
                .get("volume_variance")
                .and_then(Value::as_u64)
                .unwrap_or(0) as u32;
            let pitch_variance = obj
                .get("pitch_variance")
                .and_then(Value::as_u64)
                .unwrap_or(0) as u32;
            let mut flags = obj
                .get("flags")
                .and_then(Value::as_u64)
                .map(|n| n as u32)
                .unwrap_or_else(|| {
                    let mut f = 0;
                    if !text.is_empty() {
                        f |= FLAG_TEXT_PRESENT;
                    }
                    if !sound.is_empty() {
                        f |= FLAG_SOUND_PRESENT;
                    }
                    if sound_length != 0.0 {
                        f |= FLAG_SOUND_LENGTH_PRESENT;
                    }
                    f
                });
            if !text.is_empty() && flags == 0 {
                flags |= FLAG_TEXT_PRESENT;
            }
            let entry = TlkEntry {
                flags,
                sound_resref: latin1::encode_fixed::<16>(sound),
                volume_variance,
                pitch_variance,
                sound_length,
                size: 0,
                text,
                strref: 0,
            };
            let strref = tlk.add_entry(entry)?;
            Ok(json!({ "added_strref": strref }))
        }
        Doc::Archive(_) => {
            let resref_ext = if let Some(name) = payload.get("name").and_then(Value::as_str) {
                name.to_string()
            } else {
                path.trim().to_string()
            };
            let bytes = if let Some(b64) = payload.get("data_base64").and_then(Value::as_str) {
                BASE64
                    .decode(b64)
                    .map_err(|e| EditError::Schema(format!("invalid data_base64: {e}")))?
            } else if let Some(src_path) = payload.get("source").and_then(Value::as_str) {
                std::fs::read(src_path)?
            } else {
                return Err(EditError::Schema(
                    "archive `add` requires `{\"source\": path}` or `{\"data_base64\": ...}`"
                        .into(),
                ));
            };
            let replace = payload
                .get("replace")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            doc.add_archive_member(&resref_ext, &bytes, replace)?;
            Ok(json!({ "added_member": resref_ext }))
        }
        Doc::Ssf(_) => Err(EditError::TypeMismatch {
            path: path.to_string(),
            message: "SSF tables have 40 fixed slots; use `set` instead of `add`".into(),
        }),
    }
}

fn get_gff(gff: &GffFile, raw_path: &str) -> Result<Value> {
    let parsed = GffPath::parse(raw_path)?;
    if let Some(field) = gff.field_at(&parsed.kotor_path)? {
        if let Some(sel) = &parsed.selector {
            let FieldValue::ExoLocString(loc) = &field.value else {
                return Err(EditError::InvalidPath {
                    path: raw_path.to_string(),
                    message: "selector `(strref)` / `(langN)` only applies to ExoLocString".into(),
                });
            };
            if sel == "(strref)" {
                let s: i64 = if loc.strref == u32::MAX {
                    -1
                } else {
                    i64::from(loc.strref)
                };
                return Ok(json!(s));
            }
            if let Some(id_str) = sel.strip_prefix("(lang").and_then(|r| r.strip_suffix(')')) {
                let lang_id: i32 = id_str.parse().map_err(|_| EditError::InvalidPath {
                    path: raw_path.to_string(),
                    message: "invalid language id".into(),
                })?;
                return Ok(json!(loc.string_by_id(lang_id)));
            }
        }
        return Ok(field_value_to_json(&field.value));
    }

    if let Some(st) = gff.struct_at(&parsed.kotor_path)? {
        if parsed.selector.is_some() {
            return Err(EditError::InvalidPath {
                path: raw_path.to_string(),
                message: "selector only applies to ExoLocString fields".into(),
            });
        }
        return Ok(gff_struct_to_json(st));
    }

    Err(EditError::NotFound {
        path: raw_path.to_string(),
    })
}

fn set_gff(
    gff: &mut GffFile,
    raw_path: &str,
    value: &str,
    new_type: Option<GffType>,
) -> Result<()> {
    let parsed = GffPath::parse(raw_path)?;

    if let Some(existing) = gff.field_at(&parsed.kotor_path)? {
        let field_ty = GffType::from_field(&existing.value);
        if let Some(want) = new_type {
            if want != field_ty {
                return Err(EditError::TypeMismatch {
                    path: raw_path.to_string(),
                    message: format!(
                        "existing field is {}, cannot pass --type {}",
                        field_ty.as_str(),
                        want.as_str()
                    ),
                });
            }
        }

        // Validate input against the exact expected type up-front to catch
        // overflow/wraparound and missing ExoLocString selectors cleanly.
        let normalized_input =
            validate_gff_text_input(field_ty, value, parsed.selector.as_deref(), raw_path)?;

        let old_val = existing.value.clone();
        match field_ty {
            GffType::Dword64 => {
                let parsed_u64: u64 =
                    normalized_input
                        .trim()
                        .parse()
                        .map_err(|_| EditError::InvalidValue {
                            path: raw_path.to_string(),
                            expected_type: "Dword64".into(),
                        })?;
                if let Some(f) = gff.field_at_mut(&parsed.kotor_path)? {
                    f.value = FieldValue::Dword64(parsed_u64.to_le_bytes());
                }
            }
            GffType::StrRef => {
                let parsed_i32: i32 =
                    normalized_input
                        .trim()
                        .parse()
                        .map_err(|_| EditError::InvalidValue {
                            path: raw_path.to_string(),
                            expected_type: "StrRef (i32)".into(),
                        })?;
                if let Some(f) = gff.field_at_mut(&parsed.kotor_path)? {
                    if let FieldValue::StrRef { value: slot, .. } = &mut f.value {
                        *slot = parsed_i32;
                    }
                }
            }
            GffType::Struct | GffType::List => {
                return Err(EditError::TypeMismatch {
                    path: raw_path.to_string(),
                    message: "cannot set Struct or List from scalar string; use `add` or `import`"
                        .into(),
                });
            }
            _ => {
                let target_with_sel = match &parsed.selector {
                    Some(sel) => format!("{}{sel}", parsed.kotor_path),
                    None => parsed.kotor_path.clone(),
                };
                gff.change_field_value(&target_with_sel, &normalized_input)?;
            }
        }

        // Pitfall guard: `odyssey_formats::GffFile::change_field_value` silently
        // ignores unparseable values and still returns `Ok(true)`. Re-read and
        // confirm the field either changed or already matched the normalized target.
        let after = gff
            .field_at(&parsed.kotor_path)?
            .ok_or_else(|| EditError::NotFound {
                path: raw_path.to_string(),
            })?;
        if after.value == old_val
            && !field_matches_text(&old_val, &normalized_input, parsed.selector.as_deref())
        {
            return Err(EditError::InvalidValue {
                path: raw_path.to_string(),
                expected_type: field_ty.as_str().to_string(),
            });
        }
        return Ok(());
    }

    if gff.struct_at(&parsed.kotor_path)?.is_some() {
        return Err(EditError::TypeMismatch {
            path: raw_path.to_string(),
            message: "target path names a Struct, not a field".into(),
        });
    }

    let Some(ty) = new_type else {
        return Err(EditError::MissingFieldNeedsType {
            path: raw_path.to_string(),
        });
    };

    let (parent_path, label) = parsed.split_parent();
    if label.chars().all(|c| c.is_ascii_digit()) {
        return Err(EditError::InvalidPath {
            path: raw_path.to_string(),
            message: "missing list element cannot be created with `set`; use `add` on the list"
                .into(),
        });
    }

    let val = build_new_field_value(ty, value, parsed.selector.as_deref(), raw_path)?;
    gff.add_field(GffField::new(label, val), &parent_path)?;
    Ok(())
}

fn unset_gff(gff: &mut GffFile, raw_path: &str) -> Result<()> {
    let parsed = GffPath::parse(raw_path)?;
    if parsed.selector.is_some() {
        return Err(EditError::InvalidPath {
            path: raw_path.to_string(),
            message: "cannot unset a localized selector; unset the field itself or overwrite it"
                .into(),
        });
    }

    // `GffFile::delete_field` only resolves one level up (`parts[n-2]`), so use
    // full parent-path traversal here for arbitrary nesting.
    let (parent_path, name) = parsed.split_parent();
    if let Some(parent) = gff.struct_at_mut(&parent_path)? {
        parent.delete_field(name)?;
        return Ok(());
    }
    if let Ok(index) = name.parse::<usize>() {
        if let Some(list) = gff.list_at_mut(&parent_path)? {
            if index < list.len() {
                list.remove(index);
                return Ok(());
            }
        }
    }
    Err(EditError::NotFound {
        path: raw_path.to_string(),
    })
}

fn validate_gff_text_input(
    ty: GffType,
    raw: &str,
    selector: Option<&str>,
    path: &str,
) -> Result<String> {
    let t = raw.trim();
    let err = |expected: &str| EditError::InvalidValue {
        path: path.to_string(),
        expected_type: expected.to_string(),
    };
    match ty {
        GffType::Byte => {
            t.parse::<u8>().map_err(|_| err("Byte (0..=255)"))?;
            Ok(t.to_string())
        }
        GffType::Char => {
            if let Ok(v) = t.parse::<u8>() {
                return Ok(String::from(v as char));
            }
            if let Ok(v) = t.parse::<i8>() {
                return Ok(String::from((v as u8) as char));
            }
            if raw.chars().count() == 1 && !raw.is_empty() {
                return Ok(raw.to_string());
            }
            Err(err("Char (u8, i8, or 1 character)"))
        }
        GffType::Word => {
            t.parse::<u16>().map_err(|_| err("Word (0..=65535)"))?;
            Ok(t.to_string())
        }
        GffType::Short => {
            t.parse::<i16>()
                .map_err(|_| err("Short (-32768..=32767)"))?;
            Ok(t.to_string())
        }
        GffType::Dword => {
            if t != "-1" {
                t.parse::<u32>()
                    .map_err(|_| err("Dword (0..=4294967295 or -1)"))?;
            }
            Ok(t.to_string())
        }
        GffType::Int => {
            t.parse::<i32>().map_err(|_| err("Int (i32)"))?;
            Ok(t.to_string())
        }
        GffType::Dword64 => {
            t.parse::<u64>().map_err(|_| err("Dword64 (u64)"))?;
            Ok(t.to_string())
        }
        GffType::Int64 => {
            t.parse::<i64>().map_err(|_| err("Int64 (i64)"))?;
            Ok(t.to_string())
        }
        GffType::Float => {
            t.parse::<f32>().map_err(|_| err("Float (f32)"))?;
            Ok(t.to_string())
        }
        GffType::Double => {
            t.parse::<f64>().map_err(|_| err("Double (f64)"))?;
            Ok(t.to_string())
        }
        GffType::ExoString | GffType::ResRef => Ok(raw.to_string()),
        GffType::ExoLocString => {
            let Some(sel) = selector else {
                return Err(EditError::InvalidPath {
                    path: path.to_string(),
                    message: "ExoLocString requires `(strref)` or `(lang0)` selector".into(),
                });
            };
            if sel == "(strref)" {
                if t != "-1" {
                    t.parse::<u32>()
                        .map_err(|_| err("ExoLocString strref (u32 or -1)"))?;
                }
                Ok(t.to_string())
            } else {
                Ok(raw.to_string())
            }
        }
        GffType::Orientation => {
            normalize_tuple_floats(t, 4, path, "Orientation (4 floats: a|b|c|d or a,b,c,d)")
        }
        GffType::Position => {
            normalize_tuple_floats(t, 3, path, "Position (3 floats: x|y|z or x,y,z)")
        }
        GffType::Void => {
            if odyssey_formats::gff::parse_void_bytes(t).is_none() {
                return Err(err("Void (base64, 0xHEX, or bitstring)"));
            }
            Ok(t.to_string())
        }
        GffType::StrRef => {
            t.parse::<i32>().map_err(|_| err("StrRef (i32)"))?;
            Ok(t.to_string())
        }
        GffType::Struct | GffType::List => Err(EditError::TypeMismatch {
            path: path.to_string(),
            message: "cannot parse scalar string for Struct or List".into(),
        }),
    }
}

fn normalize_tuple_floats(raw: &str, count: usize, path: &str, expected: &str) -> Result<String> {
    let cleaned = raw
        .trim()
        .trim_start_matches(['[', '('])
        .trim_end_matches([']', ')']);
    let parts: Vec<&str> = if cleaned.contains('|') {
        cleaned.split('|').map(str::trim).collect()
    } else if cleaned.contains(',') {
        cleaned.split(',').map(str::trim).collect()
    } else {
        cleaned.split_whitespace().collect()
    };
    if parts.len() != count || parts.iter().any(|p| p.parse::<f32>().is_err()) {
        return Err(EditError::InvalidValue {
            path: path.to_string(),
            expected_type: expected.to_string(),
        });
    }
    Ok(parts.join("|"))
}

fn build_new_field_value(
    ty: GffType,
    raw: &str,
    selector: Option<&str>,
    path: &str,
) -> Result<FieldValue> {
    match ty {
        GffType::Struct => {
            if raw.trim().is_empty() || raw.trim() == "{}" {
                Ok(FieldValue::Struct(GffStruct::new()))
            } else {
                let parsed: Value =
                    serde_json::from_str(raw).map_err(|e| EditError::InvalidValue {
                        path: path.to_string(),
                        expected_type: format!("Struct JSON ({e})"),
                    })?;
                Ok(FieldValue::Struct(gff_struct_from_json(&parsed)?))
            }
        }
        GffType::List => {
            if raw.trim().is_empty() || raw.trim() == "[]" {
                Ok(FieldValue::List(Vec::new()))
            } else {
                let parsed: Value =
                    serde_json::from_str(raw).map_err(|e| EditError::InvalidValue {
                        path: path.to_string(),
                        expected_type: format!("List JSON array ({e})"),
                    })?;
                let arr = parsed.as_array().ok_or_else(|| EditError::InvalidValue {
                    path: path.to_string(),
                    expected_type: "List JSON array".into(),
                })?;
                let items = arr
                    .iter()
                    .map(gff_struct_from_json)
                    .collect::<Result<Vec<_>>>()?;
                Ok(FieldValue::List(items))
            }
        }
        GffType::ExoLocString => {
            let mut loc = ExoLocString::default();
            match selector {
                Some("(strref)") => {
                    let s = raw.trim();
                    loc.strref = if s == "-1" {
                        u32::MAX
                    } else {
                        s.parse::<u32>().map_err(|_| EditError::InvalidValue {
                            path: path.to_string(),
                            expected_type: "u32 or -1".into(),
                        })?
                    };
                }
                Some(sel) => {
                    let id_str = sel
                        .strip_prefix("(lang")
                        .and_then(|r| r.strip_suffix(')'))
                        .unwrap_or("0");
                    let lang_id: i32 = id_str.parse().unwrap_or(0);
                    loc.add_string(lang_id, raw)?;
                }
                None => {
                    if let Ok(strref) = raw.trim().parse::<i64>() {
                        loc.strref = if strref < 0 { u32::MAX } else { strref as u32 };
                    } else {
                        loc.add_string(0, raw)?;
                    }
                }
            }
            Ok(FieldValue::ExoLocString(loc))
        }
        _ => {
            let norm = validate_gff_text_input(ty, raw, selector, path)?;
            Ok(match ty {
                GffType::Byte => FieldValue::Byte(norm.parse().unwrap_or(0)),
                GffType::Char => {
                    let b = latin1::encode(&norm).into_iter().next().unwrap_or(0);
                    FieldValue::Char(b)
                }
                GffType::Word => FieldValue::Word(norm.parse().unwrap_or(0)),
                GffType::Short => FieldValue::Short(norm.parse().unwrap_or(0)),
                GffType::Dword => FieldValue::Dword(if norm == "-1" {
                    u32::MAX
                } else {
                    norm.parse().unwrap_or(0)
                }),
                GffType::Int => FieldValue::Int(norm.parse().unwrap_or(0)),
                GffType::Dword64 => {
                    let v: u64 = norm.parse().unwrap_or(0);
                    FieldValue::Dword64(v.to_le_bytes())
                }
                GffType::Int64 => FieldValue::Int64(norm.parse().unwrap_or(0)),
                GffType::Float => FieldValue::Float(norm.parse().unwrap_or(0.0)),
                GffType::Double => FieldValue::Double(norm.parse().unwrap_or(0.0)),
                GffType::ExoString => FieldValue::ExoString(norm),
                GffType::ResRef => {
                    FieldValue::ResRef(odyssey_formats::gff::normalize_resref(&norm))
                }
                GffType::Void => FieldValue::Void(
                    odyssey_formats::gff::parse_void_bytes(&norm).unwrap_or_default(),
                ),
                GffType::Orientation => {
                    let vals = parse_norm_floats::<4>(&norm);
                    FieldValue::Orientation(vals)
                }
                GffType::Position => {
                    let vals = parse_norm_floats::<3>(&norm);
                    FieldValue::Position(vals)
                }
                GffType::StrRef => FieldValue::StrRef {
                    byte_size: 4,
                    value: norm.parse().unwrap_or(-1),
                },
                GffType::ExoLocString | GffType::Struct | GffType::List => unreachable!(),
            })
        }
    }
}

fn parse_norm_floats<const N: usize>(norm: &str) -> [f32; N] {
    let mut out = [0.0f32; N];
    for (slot, part) in out.iter_mut().zip(norm.split('|')) {
        *slot = part.parse().unwrap_or(0.0);
    }
    out
}

fn field_matches_text(val: &FieldValue, norm_input: &str, selector: Option<&str>) -> bool {
    match val {
        FieldValue::Byte(v) => norm_input.parse::<u8>().ok() == Some(*v),
        FieldValue::Char(v) => latin1::encode(norm_input).first().copied() == Some(*v),
        FieldValue::Word(v) => norm_input.parse::<u16>().ok() == Some(*v),
        FieldValue::Short(v) => norm_input.parse::<i16>().ok() == Some(*v),
        FieldValue::Dword(v) => {
            if norm_input == "-1" {
                *v == u32::MAX
            } else {
                norm_input.parse::<u32>().ok() == Some(*v)
            }
        }
        FieldValue::Int(v) => norm_input.parse::<i32>().ok() == Some(*v),
        FieldValue::Dword64(b) => norm_input.parse::<u64>().ok() == Some(u64::from_le_bytes(*b)),
        FieldValue::Int64(v) => norm_input.parse::<i64>().ok() == Some(*v),
        FieldValue::Float(v) => norm_input
            .parse::<f32>()
            .ok()
            .is_some_and(|x| x.to_bits() == v.to_bits()),
        FieldValue::Double(v) => norm_input
            .parse::<f64>()
            .ok()
            .is_some_and(|x| x.to_bits() == v.to_bits()),
        FieldValue::ExoString(s) => s == norm_input,
        FieldValue::ResRef(s) => s == &odyssey_formats::gff::normalize_resref(norm_input),
        FieldValue::ExoLocString(loc) => match selector {
            Some("(strref)") => {
                if norm_input == "-1" {
                    loc.strref == u32::MAX
                } else {
                    norm_input.parse::<u32>().ok() == Some(loc.strref)
                }
            }
            Some(sel) => {
                let id_str = sel
                    .strip_prefix("(lang")
                    .and_then(|r| r.strip_suffix(')'))
                    .unwrap_or("0");
                id_str
                    .parse::<i32>()
                    .ok()
                    .is_some_and(|id| loc.string_by_id(id) == norm_input)
            }
            None => false,
        },
        FieldValue::Void(bytes) => {
            odyssey_formats::gff::parse_void_bytes(norm_input).as_deref() == Some(bytes.as_slice())
        }
        FieldValue::Orientation(q) => {
            let parts: Vec<f32> = norm_input
                .split('|')
                .filter_map(|p| p.parse().ok())
                .collect();
            parts.len() == 4
                && parts
                    .iter()
                    .zip(q.iter())
                    .all(|(a, b)| a.to_bits() == b.to_bits())
        }
        FieldValue::Position(p) => {
            let parts: Vec<f32> = norm_input
                .split('|')
                .filter_map(|p| p.parse().ok())
                .collect();
            parts.len() == 3
                && parts
                    .iter()
                    .zip(p.iter())
                    .all(|(a, b)| a.to_bits() == b.to_bits())
        }
        FieldValue::StrRef { value, .. } => norm_input.parse::<i32>().ok() == Some(*value),
        FieldValue::Struct(_) | FieldValue::List(_) => false,
    }
}

fn get_twoda(twoda: &TwoDaFile, raw_path: &str) -> Result<Value> {
    let parsed = TwoDaPath::parse(raw_path)?;
    let row = resolve_twoda_row(twoda, &parsed.row, raw_path)?;
    match parsed.column {
        Some(col_name) => {
            let col = twoda.column_by_label(&col_name)?;
            Ok(json!(twoda.cell(row, col)?))
        }
        None => {
            let mut row_map = Map::new();
            row_map.insert(
                "@label".into(),
                json!(twoda.row_label(row).unwrap_or_default()),
            );
            for c in 0..twoda.column_count() {
                if let (Ok(col_label), Ok(cell)) = (twoda.column_label(c), twoda.cell(row, c)) {
                    row_map.insert(col_label.to_string(), json!(cell));
                }
            }
            Ok(Value::Object(row_map))
        }
    }
}

fn resolve_twoda_row(twoda: &TwoDaFile, row_ref: &TwoDaRowRef, raw: &str) -> Result<usize> {
    match row_ref {
        TwoDaRowRef::Index(idx) => {
            if *idx >= twoda.row_count() {
                return Err(EditError::NotFound {
                    path: raw.to_string(),
                });
            }
            Ok(*idx)
        }
        TwoDaRowRef::Label(label) => Ok(twoda.row_by_label(label)?),
    }
}

fn get_tlk(tlk: &odyssey_formats::tlk::TlkFile, raw_path: &str) -> Result<Value> {
    let parsed = TlkPath::parse(raw_path)?;
    let entry = tlk
        .entry(parsed.strref)
        .ok_or_else(|| EditError::NotFound {
            path: raw_path.to_string(),
        })?;
    match parsed.field {
        None => Ok(json!({
            "strref": entry.strref,
            "flags": entry.flags,
            "sound": entry.sound_name(),
            "volume_variance": entry.volume_variance,
            "pitch_variance": entry.pitch_variance,
            "sound_length": entry.sound_length,
            "size": entry.size,
            "text": entry.text,
        })),
        Some(TlkField::Text) => Ok(json!(entry.text)),
        Some(TlkField::Sound) => Ok(json!(entry.sound_name())),
        Some(TlkField::SoundLength) => Ok(json!(entry.sound_length)),
        Some(TlkField::VolumeVariance) => Ok(json!(entry.volume_variance)),
        Some(TlkField::PitchVariance) => Ok(json!(entry.pitch_variance)),
        Some(TlkField::Flags) => Ok(json!(entry.flags)),
    }
}
