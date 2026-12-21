//! Pulling a resource's bytes off disk.
//!
//! Every indexed resource is a (file, offset, size) triple, whether it came
//! from a BIF, a capsule, or a loose file, so one reader covers all of them.

use std::path::Path;

use anyhow::{ensure, Context, Result};

pub use kq_index::read_resource as read;

/// Memory-map an archive (or loose file) for sequential resource reads.
pub fn map_file(path: &Path) -> Result<memmap2::Mmap> {
    let file =
        std::fs::File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    // SAFETY: read-only scan; concurrent truncate may error mid-slice.
    unsafe { memmap2::Mmap::map(&file) }.with_context(|| format!("cannot map {}", path.display()))
}

/// Read the sidecar of a loose binary MDL. Prefer the exact filename and
/// allow case-insensitive KotOR resource names on case-sensitive filesystems.
pub fn loose_mdx(mdl: &Path) -> Result<Option<Vec<u8>>> {
    let expected = mdl.with_extension("mdx");
    match std::fs::read(&expected) {
        Ok(bytes) => return Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).with_context(|| format!("reading {}", expected.display())),
    }
    let Some(filename) = expected.file_name().and_then(|name| name.to_str()) else {
        return Ok(None);
    };
    let parent = expected
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let entries =
        std::fs::read_dir(parent).with_context(|| format!("reading {}", parent.display()))?;
    let mut matching = None;
    for entry in entries {
        let entry = entry?;
        if entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.eq_ignore_ascii_case(filename))
        {
            ensure!(
                matching.is_none(),
                "multiple MDX companions for {}",
                mdl.display()
            );
            matching = Some(entry.path());
        }
    }
    matching
        .map(|path| std::fs::read(&path).with_context(|| format!("reading {}", path.display())))
        .transpose()
}
