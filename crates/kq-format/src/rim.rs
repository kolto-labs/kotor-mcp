//! RIM module directories.
//!
//! Layout: `"RIM V1.0"`, u32 reserved, u32 entry_count,
//! u32 offset_to_resource_list, 100 reserved bytes. Resource entries are
//! 32 bytes: char[16] resref, u32 restype, u32 res_id, u32 offset, u32 size.

use std::path::Path;

use crate::container::Entry;
use crate::error::Result;
use crate::reader::Reader;

pub fn sniff(data: &[u8]) -> bool {
    data.starts_with(b"RIM ")
}

pub fn read_entries(data: &[u8], path: &Path) -> Result<Vec<Entry>> {
    let mut r = Reader::new(data, path);
    r.expect_signature("RIM V1.0")?;
    crate::erf::directory_entries(data, path)
}
