//! Build a fresh chitin.key and data/*.bif from one directory per archive.
use std::{
    fs,
    path::{Path, PathBuf},
};

use kq_format::restype::ResType;
use odyssey_formats::keybif::{encode, BifArchive, BifResource};
use serde::Serialize;

use crate::{fresh_root, EditError, Result};

#[derive(Serialize)]
pub struct ArchiveReport {
    pub path: String,
    pub resources: usize,
    pub bytes: usize,
}

#[derive(Serialize)]
pub struct Report {
    pub output: PathBuf,
    pub key_bytes: usize,
    pub archives: Vec<ArchiveReport>,
    pub dry_run: bool,
}

fn invalid(path: &Path, message: &str) -> EditError {
    EditError::InvalidPath {
        path: path.display().to_string(),
        message: message.into(),
    }
}

fn reject_symlink_components(path: &Path) -> Result<()> {
    let mut prefix = PathBuf::new();
    for component in path.components() {
        prefix.push(component.as_os_str());
        // A Windows volume prefix is not itself a filesystem path.
        if matches!(component, std::path::Component::Prefix(_)) {
            continue;
        }
        if fs::symlink_metadata(&prefix)?.file_type().is_symlink() {
            return Err(invalid(&prefix, "symlink components are unsupported"));
        }
    }
    Ok(())
}

fn entries(path: &Path) -> Result<Vec<fs::DirEntry>> {
    let mut entries = fs::read_dir(path)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    Ok(entries)
}

struct Member {
    name: String,
    kind: ResType,
    data: Vec<u8>,
}

fn read_members(dir: &Path) -> Result<Vec<Member>> {
    let mut members = Vec::new();
    for entry in entries(dir)? {
        let path = entry.path();
        if !entry.file_type()?.is_file() {
            return Err(invalid(&path, "expected a regular resource file"));
        }
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or_else(|| invalid(&path, "invalid resource name"))?;
        let kind = path
            .extension()
            .and_then(|s| s.to_str())
            .and_then(ResType::from_extension)
            .ok_or_else(|| invalid(&path, "unrecognized resource extension"))?;
        members.push(Member {
            name: name.to_owned(),
            kind,
            data: fs::read(path)?,
        });
    }
    Ok(members)
}

pub fn key_pack(input: &Path, output: &Path, dry_run: bool) -> Result<Report> {
    reject_symlink_components(input)?;
    if let Some(parent) = output.parent() {
        reject_symlink_components(parent)?;
    }
    let destination = fresh_root::destination(output)?;
    if !fs::symlink_metadata(input)?.is_dir() {
        return Err(invalid(input, "expected an input directory"));
    }
    if destination.starts_with(input.canonicalize()?) {
        return Err(invalid(
            output,
            "output must be outside the input directory",
        ));
    }
    let mut sources = Vec::new();
    for entry in entries(input)? {
        let dir = entry.path();
        if !entry.file_type()?.is_dir() {
            return Err(invalid(&dir, "expected one directory per BIF"));
        }
        let stem = entry
            .file_name()
            .into_string()
            .map_err(|_| invalid(&dir, "invalid BIF stem"))?;
        if stem.contains('\\') {
            return Err(invalid(&dir, "BIF stem contains a path separator"));
        }
        sources.push((format!("data/{stem}.bif"), read_members(&dir)?));
    }
    let members: Vec<Vec<_>> = sources
        .iter()
        .map(|(_, members)| {
            members
                .iter()
                .map(|m| BifResource {
                    resref: &m.name,
                    resource_type: m.kind.0,
                    data: &m.data,
                })
                .collect()
        })
        .collect();
    let archives: Vec<_> = sources
        .iter()
        .zip(&members)
        .map(|((path, _), resources)| BifArchive { path, resources })
        .collect();
    let encoded = encode(&archives)?;
    let report = Report {
        output: destination,
        key_bytes: encoded.key.len(),
        dry_run,
        archives: archives
            .iter()
            .zip(&encoded.bifs)
            .map(|(archive, bytes)| ArchiveReport {
                path: archive.path.into(),
                resources: archive.resources.len(),
                bytes: bytes.len(),
            })
            .collect(),
    };
    if !dry_run {
        let staging = tempfile::Builder::new()
            .prefix(".kq-key-pack-")
            .tempdir_in(report.output.parent().unwrap())?;
        let root = staging.path().join("root");
        fs::create_dir_all(root.join("data"))?;
        fs::write(root.join("chitin.key"), encoded.key)?;
        for (archive, bytes) in archives.iter().zip(encoded.bifs) {
            fs::write(root.join(archive.path), bytes)?;
        }
        crate::install::publish_new_directory(&root, &report.output)?;
    }
    Ok(report)
}
