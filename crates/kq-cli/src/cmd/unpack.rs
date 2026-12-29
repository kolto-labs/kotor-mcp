//! `kq unpack` — extract resources from a KEY/BIF index or archive to a directory.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use kq_format::{bif, key, ContainerKind, Entry, ResType};

use crate::{exit, glob, read, Ctx};

#[derive(clap::Args)]
pub struct Args {
    /// KEY or archive path, or a container filename in the install.
    #[arg(value_name = "ARCHIVE")]
    archive: String,

    /// Output directory to extract resources into.
    #[arg(short = 'o', long, value_name = "DIR")]
    output: PathBuf,

    /// Match member ResRefs or filenames (case-insensitive; * and ? are wildcards).
    #[arg(long, value_name = "PATTERN")]
    filter: Option<String>,

    /// Name entries in the selected BIF using this KEY.
    #[arg(long, value_name = "KEY")]
    key_file: Option<PathBuf>,

    /// Keep the exact ResRef spelling when extracting an ERF-family or RIM archive.
    #[arg(long)]
    preserve_names: bool,

    /// List entries that would be extracted without writing files.
    #[arg(long)]
    dry_run: bool,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let archive_path = resolve_archive_path(ctx, &args.archive)?;
    let input = args.key_file.as_deref().unwrap_or(&archive_path);
    let bytes = fs::read(input).with_context(|| format!("cannot read {}", input.display()))?;
    let kind = kq_format::sniff(&bytes);
    let is_key = kind == Some(ContainerKind::Key);
    ensure!(
        args.key_file.is_none() || is_key,
        "--key-file must point to a KEY archive"
    );
    ensure!(
        !args.preserve_names || matches!(kind, Some(ContainerKind::Erf | ContainerKind::Rim)),
        "--preserve-names requires an ERF-family or RIM archive"
    );
    let filter = args.filter.as_deref();
    let entries = if is_key {
        key_entries(
            &bytes,
            input,
            filter,
            args.key_file.as_ref().map(|_| archive_path.as_path()),
        )?
    } else {
        let members = if args.preserve_names {
            kq_format::erf::native_directory_entries(&bytes, &archive_path)?
        } else {
            kq_format::read_container_entries(&bytes, &archive_path)?
        };
        members
            .into_iter()
            .filter(|entry| matches(filter, &entry.resref, entry.restype))
            .collect()
    };

    let mut names = HashSet::new();
    let mut extracted = Vec::with_capacity(entries.len());
    for entry in &entries {
        let name = entry.filename();
        ensure!(
            !name.contains(['/', '\\', ':', '\0']),
            "invalid archive member filename: {name}"
        );
        ensure!(
            !cfg!(windows) || valid_windows_filename(&name),
            "invalid Windows archive member filename: {name:?}"
        );
        if is_key {
            ensure!(
                names.insert(name.clone()),
                "multiple KEY entries would extract to {name}"
            );
        } else {
            ensure!(
                !args.preserve_names || names.insert(name.to_ascii_lowercase()),
                "multiple archive members would extract to {name}"
            );
            archive_member(&bytes, entry)?;
        }
        extracted.push(name);
    }

    if !args.dry_run && (filter.is_none() || !entries.is_empty()) {
        fs::create_dir_all(&args.output)
            .with_context(|| format!("cannot create {}", args.output.display()))?;
        let mut bif = None;
        for (entry, name) in entries.iter().zip(&extracted) {
            let dest = args.output.join(name);
            if is_key {
                if bif.as_ref().is_none_or(|(path, _)| *path != &entry.file) {
                    bif = Some((
                        &entry.file,
                        fs::File::open(&entry.file)
                            .with_context(|| format!("cannot open {}", entry.file.display()))?,
                    ));
                }
                let (path, file) = bif.as_mut().expect("selected BIF is open");
                file.seek(SeekFrom::Start(entry.offset))?;
                let mut data = vec![0; usize::try_from(entry.size)?];
                file.read_exact(&mut data)
                    .with_context(|| format!("reading {name} from {}", path.display()))?;
                fs::write(&dest, data)
            } else {
                fs::write(&dest, archive_member(&bytes, entry)?)
            }
            .with_context(|| format!("writing {}", dest.display()))?;
        }
    }

    let report = serde_json::json!({
        "dry_run": args.dry_run,
        "archive": archive_path,
        "output_dir": args.output,
        "count": extracted.len(),
        "files": extracted,
    });
    if ctx.out.text {
        println!(
            "{} {} resource(s) from {} to {}",
            if args.dry_run {
                "would unpack"
            } else {
                "unpacked"
            },
            extracted.len(),
            archive_path.display(),
            args.output.display()
        );
    } else {
        ctx.out.json_value(&report)?;
    }
    Ok(if args.filter.is_some() && extracted.is_empty() {
        exit::NO_MATCH
    } else {
        exit::OK
    })
}

fn valid_windows_filename(name: &str) -> bool {
    if name.is_empty()
        || name.ends_with(['.', ' '])
        || name.bytes().any(|byte| byte < b' ')
        || name.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])
    {
        return false;
    }

    // Device names remain reserved when followed by an extension.
    let stem = name
        .split_once('.')
        .map_or(name, |(stem, _)| stem)
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return false;
    }
    !stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|suffix| {
            matches!(suffix.as_bytes(), [b'1'..=b'9']) || matches!(suffix, "¹" | "²" | "³")
        })
}

fn matches(filter: Option<&str>, resref: &str, restype: ResType) -> bool {
    filter.is_none_or(|pattern| {
        glob::matches(pattern, resref) || glob::matches(pattern, &format!("{resref}.{restype}"))
    })
}

fn archive_member<'a>(bytes: &'a [u8], entry: &Entry) -> Result<&'a [u8]> {
    let start = usize::try_from(entry.offset)?;
    let end = start.checked_add(usize::try_from(entry.size)?);
    end.and_then(|end| bytes.get(start..end)).with_context(|| {
        format!(
            "corrupt entry `{}` in {}: byte range exceeds archive length",
            entry.filename(),
            entry.file.display()
        )
    })
}

fn key_entries(
    data: &[u8],
    path: &Path,
    filter: Option<&str>,
    only_bif: Option<&Path>,
) -> Result<Vec<Entry>> {
    let root = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut key = key::Key::parse(data, path, root)?;
    if let Some(only_bif) = only_bif {
        let requested = only_bif
            .canonicalize()
            .with_context(|| format!("cannot resolve {}", only_bif.display()))?;
        let index = key
            .bifs
            .iter()
            .position(|bif| bif.path.canonicalize().is_ok_and(|path| path == requested))
            .with_context(|| {
                format!(
                    "{} does not reference the selected BIF {}",
                    path.display(),
                    only_bif.display()
                )
            })?;
        key.keys.retain(|entry| entry.bif_index == index);
    }
    key.keys
        .retain(|entry| matches(filter, &entry.resref, entry.restype));

    let selected: BTreeSet<_> = key.keys.iter().map(|entry| entry.bif_index).collect();
    let mut tables = vec![Vec::new(); key.bifs.len()];
    let mut lengths = HashMap::with_capacity(selected.len());
    for index in selected {
        let source = key.bifs.get(index).context("invalid BIF index in KEY")?;
        let data = read::map_file(&source.path)?;
        tables[index] = bif::read_table(&data, &source.path)?;
        lengths.insert(source.path.clone(), data.len() as u64);
    }
    let entries = key::resolve_entries(&key, &tables);
    ensure!(
        entries.len() == key.keys.len(),
        "some selected KEY entries have no matching BIF row"
    );
    for entry in &entries {
        ensure!(
            entry.offset + entry.size <= lengths[&entry.file],
            "{} exceeds the length of {}",
            entry.filename(),
            entry.file.display()
        );
    }
    Ok(entries)
}

fn resolve_archive_path(ctx: &Ctx, spec: &str) -> Result<PathBuf> {
    let p = Path::new(spec);
    if p.is_file() {
        return Ok(p.to_path_buf());
    }
    let index = ctx.index()?;
    let norm = spec.replace('\\', "/");
    let found = index.sources.iter().find(|s| {
        s.label.eq_ignore_ascii_case(&norm)
            || Path::new(&s.label)
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(&norm))
    });
    if let Some(source) = found {
        for r in &index.resources {
            if index.source(r).label == source.label {
                return Ok(index.file(r).to_path_buf());
            }
        }
    }
    bail!("archive `{spec}` not found on disk or in install");
}

#[cfg(test)]
mod tests {
    use super::valid_windows_filename;

    #[test]
    fn windows_filenames_reject_reserved_device_names() {
        for stem in ["cOn", "PrN", "aUx", "NuL"] {
            assert!(!valid_windows_filename(stem), "{stem}");
            assert!(!valid_windows_filename(&format!("{stem}.tar.gz")), "{stem}");
        }
        for prefix in ["cOm", "LpT"] {
            for digit in ['1', '2', '3', '4', '5', '6', '7', '8', '9', '¹', '²', '³'] {
                let name = format!("{prefix}{digit}");
                assert!(!valid_windows_filename(&name), "{name}");
                assert!(!valid_windows_filename(&format!("{name}.utc")), "{name}");
            }
        }
        assert!(!valid_windows_filename("COM1 .utc"));
    }

    #[test]
    fn windows_filenames_reject_invalid_characters_and_endings() {
        for character in ('\0'..='\u{1f}').chain(['<', '>', ':', '"', '/', '\\', '|', '?', '*']) {
            let name = format!("a{character}b.utc");
            assert!(!valid_windows_filename(&name), "{name:?}");
        }
        for name in ["", ".", "..", "resource.", "resource.utc "] {
            assert!(!valid_windows_filename(name), "{name:?}");
        }
    }

    #[test]
    fn windows_filenames_accept_unicode_and_non_device_names() {
        for name in [
            "señor.utc",
            "測試.utc",
            "café ¹.uti",
            ".resource",
            "NULled.ifo",
            "COM0.utc",
            "LPT10.utc",
            "COM⁴.utc",
        ] {
            assert!(valid_windows_filename(name), "{name}");
        }
    }
}
