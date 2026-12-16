//! `chitin.key` — the index that maps ResRefs to (BIF, index) pairs.
//!
//! Layout (KEY V1, little-endian):
//! `"KEY V1  "`, u32 bif_count, u32 key_count, u32 file_table_offset,
//! u32 key_table_offset, u32 build_year, u32 build_day, 32 reserved bytes.
//! File table entries are 12 bytes; key table entries are 22.

use std::path::{Path, PathBuf};

use crate::container::Entry;
use crate::error::{FormatError, Result};
use crate::restype::ResType;

/// A BIF referenced by a KEY file.
#[derive(Clone, Debug)]
pub struct BifRef {
    /// Path as recorded in the KEY, with backslashes normalized.
    pub name: String,
    /// Resolved against the install root, case-corrected where needed.
    pub path: PathBuf,
    pub declared_size: u64,
}

#[derive(Clone, Debug)]
pub struct Key {
    pub path: PathBuf,
    pub bifs: Vec<BifRef>,
    /// One per key-table entry, in file order.
    pub keys: Vec<KeyEntry>,
    pub build_year: u32,
    pub build_day: u32,
}

#[derive(Clone, Debug)]
pub struct KeyEntry {
    pub resref: String,
    pub restype: ResType,
    /// Index into [`Key::bifs`].
    pub bif_index: usize,
    /// Index of the resource within that BIF's variable resource table.
    pub resource_index: usize,
}

impl Key {
    /// Parse a KEY file. `root` is the install directory the BIF paths are
    /// relative to.
    pub fn parse(data: &[u8], path: &Path, root: &Path) -> Result<Key> {
        let parsed =
            odyssey_formats::keybif::read_key(data).map_err(|err| FormatError::Malformed {
                path: path.to_path_buf(),
                message: err.to_string(),
            })?;
        let bifs = parsed
            .files
            .into_iter()
            .map(|file| {
                let name = file.name.replace('\\', "/");
                BifRef {
                    path: resolve_relative(root, &name),
                    name,
                    declared_size: u64::from(file.declared_size),
                }
            })
            .collect();
        let keys = parsed
            .resources
            .into_iter()
            .map(|resource| KeyEntry {
                resref: resource.resref.trim().to_ascii_lowercase(),
                restype: ResType(resource.resource_type),
                bif_index: resource.bif_index(),
                resource_index: resource.resource_index(),
            })
            .collect();
        Ok(Key {
            path: path.to_path_buf(),
            bifs,
            keys,
            build_year: parsed.build_year,
            build_day: parsed.build_day,
        })
    }
}

/// Resolve a KEY-relative path such as `data/2da.bif` against the install
/// root, falling back to a case-insensitive component walk.
///
/// KEY files were written on Windows, so their casing rarely matches what is
/// on a case-sensitive filesystem.
fn resolve_relative(root: &Path, rel: &str) -> PathBuf {
    let direct = root.join(rel);
    if direct.exists() {
        return direct;
    }
    let mut current = root.to_path_buf();
    for part in rel.split('/').filter(|p| !p.is_empty() && *p != ".") {
        let next = current.join(part);
        if next.exists() {
            current = next;
            continue;
        }
        let found = std::fs::read_dir(&current).ok().and_then(|entries| {
            entries
                .flatten()
                .find(|e| e.file_name().eq_ignore_ascii_case(part))
                .map(|e| e.path())
        });
        match found {
            Some(p) => current = p,
            None => return direct,
        }
    }
    current
}

/// Turn key-table entries into resolved container entries, given the BIF
/// resource tables that were read separately.
pub fn resolve_entries(key: &Key, bif_tables: &[Vec<crate::bif::BifResource>]) -> Vec<Entry> {
    let mut out = Vec::with_capacity(key.keys.len());
    for k in &key.keys {
        let Some(table) = bif_tables.get(k.bif_index) else {
            continue;
        };
        let Some(res) = table.get(k.resource_index) else {
            continue;
        };
        out.push(Entry {
            resref: k.resref.clone(),
            restype: k.restype,
            file: key.bifs[k.bif_index].path.clone(),
            offset: res.offset as u64,
            size: res.size as u64,
        });
    }
    out
}
