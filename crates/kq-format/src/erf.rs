//! ERF-family archives: `.erf`, `.mod`, `.sav`, `.hak`.
//!
//! Layout (V1.0): 8-byte signature, u32 language_count,
//! u32 localized_string_size, u32 entry_count, u32 offset_to_localized_string,
//! u32 offset_to_key_list, u32 offset_to_resource_list, u32 build_year,
//! u32 build_day, u32 description_strref, 116 reserved bytes.
//! Key entries are 24 bytes; resource entries are 8.

use odyssey_formats::erf::ArchiveDirectory;
use std::path::Path;

use crate::container::Entry;
use crate::error::{FormatError, Result};
use crate::reader::{decode_cstr, decode_fixed, Reader};
use crate::restype::ResType;
use crate::shared::format_error;

pub const SIGNATURES: [&str; 4] = ["ERF ", "MOD ", "SAV ", "HAK "];

/// True when the first bytes look like any ERF-family archive.
pub fn sniff(data: &[u8]) -> bool {
    data.len() >= 8 && SIGNATURES.iter().any(|s| data.starts_with(s.as_bytes()))
}

pub fn read_entries(data: &[u8], path: &Path) -> Result<Vec<Entry>> {
    let r = Reader::new(data, path);
    let sig = r.slice_at(0, 4)?;
    if !SIGNATURES.iter().any(|s| sig == s.as_bytes()) {
        return Err(FormatError::BadSignature {
            path: path.to_path_buf(),
            expected: "ERF/MOD/SAV/HAK",
            found: String::from_utf8_lossy(sig).into_owned(),
        });
    }
    let version = r.slice_at(4, 4)?;
    if version != b"V1.0" {
        return Err(FormatError::BadVersion {
            path: path.to_path_buf(),
            format: "ERF",
            version: String::from_utf8_lossy(version).into_owned(),
        });
    }

    directory_entries(data, path)
}

pub(crate) fn directory_entries(data: &[u8], path: &Path) -> Result<Vec<Entry>> {
    read_directory(data, path, decode_fixed)
}

/// Read physical capsule members for a layout export, preserving their case.
pub fn native_directory_entries(data: &[u8], path: &Path) -> Result<Vec<Entry>> {
    read_directory(data, path, |raw| decode_cstr(raw, 0))
}

fn read_directory(
    data: &[u8],
    path: &Path,
    decode_resref: impl Fn(&[u8]) -> String,
) -> Result<Vec<Entry>> {
    let directory = ArchiveDirectory::parse(data, &path.to_string_lossy())
        .map_err(|error| format_error(error, path))?;
    Ok(directory
        .entries()
        .map(|entry| Entry {
            resref: decode_resref(entry.resref),
            restype: ResType(entry.res_type),
            file: path.to_path_buf(),
            offset: u64::from(entry.offset),
            size: u64::from(entry.size),
        })
        .collect())
}
