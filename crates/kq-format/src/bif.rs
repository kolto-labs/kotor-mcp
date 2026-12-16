//! BIF archives — the bulk data files a KEY indexes.
//!
//! Layout (BIFF V1): `"BIFFV1  "`, u32 variable_count, u32 fixed_count,
//! u32 variable_table_offset. Variable entries are 16 bytes:
//! u32 id, u32 offset, u32 size, u32 restype.

use std::path::Path;

use crate::error::{FormatError, Result};
use crate::restype::ResType;

/// One row of a BIF's variable resource table.
///
/// The BIF's own restype is advisory — the KEY is authoritative for naming,
/// and the two disagree on a handful of retail entries.
#[derive(Clone, Copy, Debug)]
pub struct BifResource {
    pub id: u32,
    pub offset: u32,
    pub size: u32,
    pub restype: ResType,
}

/// Read only the header and resource table. The payload is left on disk so
/// indexing a 400 MB BIF costs a few kilobytes of reads.
pub fn read_table(data: &[u8], path: &Path) -> Result<Vec<BifResource>> {
    let directory = odyssey_formats::keybif::read_bif_directory(data).map_err(|err| {
        FormatError::Malformed {
            path: path.to_path_buf(),
            message: err.to_string(),
        }
    })?;
    Ok(directory
        .variable
        .into_iter()
        .map(|resource| BifResource {
            id: resource.id,
            offset: resource.offset,
            size: resource.size,
            restype: ResType(resource.resource_type as u16),
        })
        .collect())
}
