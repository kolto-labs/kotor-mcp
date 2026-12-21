//! Compare resource payloads inside two explicitly named module archives.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{ensure, Context, Result};
use kq_format::ResType;
use kq_index::{discover, Install};
use odyssey_formats::erf::ArchiveDirectory;
use serde::Serialize;

use crate::{exit, read, Ctx};

#[derive(clap::Args)]
pub struct Args {
    #[command(flatten)]
    view: super::delta::inventory::Inventory,
    /// Left archive filename, including the extension.
    left: String,
    /// Right archive filename. Defaults to the left name when --other is used.
    #[arg(required_unless_present = "other")]
    right: Option<String>,
    /// Look up the right archive in a second installation.
    #[arg(long)]
    other: Option<PathBuf>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Change {
    Added,
    Removed,
    Modified,
}

#[derive(Serialize)]
struct Entry<'a> {
    resref: &'a str,
    type_id: u16,
    filename: String,
    change: Change,
    before_size: Option<u64>,
    after_size: Option<u64>,
}

type Resources<'a> = BTreeMap<(String, u16), &'a [u8]>;

fn archive_path(install: &Install, name: &str) -> Result<PathBuf> {
    let folder = install
        .modules
        .as_ref()
        .context("installation has no modules folder")?;
    let mut matching = None;
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_name().eq_ignore_ascii_case(name) {
            ensure!(
                matching.is_none(),
                "multiple module archives named {name} in {}",
                folder.display()
            );
            matching = Some(entry.path());
        }
    }
    matching.with_context(|| format!("no module archive named {name} in {}", folder.display()))
}

fn archive_resources<'a>(bytes: &'a [u8], path: &Path) -> Result<Resources<'a>> {
    let archive = ArchiveDirectory::parse(bytes, &path.to_string_lossy())?;
    let mut files = BTreeMap::new();
    for entry in archive.entries() {
        let len = entry
            .resref
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(entry.resref.len());
        let resref = std::str::from_utf8(&entry.resref[..len]).context("invalid archive ResRef")?;
        let key = (resref.to_ascii_lowercase(), entry.res_type);
        ensure!(
            files.insert(key, archive.payload(entry)?).is_none(),
            "duplicate resource {resref} (type {}) in {}",
            entry.res_type,
            path.display(),
        );
    }
    Ok(files)
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    let crate::resolve::Target::Install(root) =
        crate::resolve::resolve_target(ctx.install.as_ref())?
    else {
        anyhow::bail!("select a KotOR installation with --install");
    };
    let left_install = discover::open(&root)?;
    let right_install = args.other.as_deref().map(discover::open).transpose()?;
    let left_path = archive_path(&left_install, &args.left)?;
    let right_path = archive_path(
        right_install.as_ref().unwrap_or(&left_install),
        args.right.as_deref().unwrap_or(&args.left),
    )?;
    let (left_path, right_path) = if args.view.reverse {
        (right_path, left_path)
    } else {
        (left_path, right_path)
    };
    let left_bytes = read::map_file(&left_path)?;
    let right_bytes = read::map_file(&right_path)?;
    let before = archive_resources(&left_bytes, &left_path)?;
    let after = archive_resources(&right_bytes, &right_path)?;

    let keys: BTreeSet<_> = before.keys().chain(after.keys()).collect();
    let mut entries = Vec::new();
    for key in keys {
        let left = before.get(key).copied();
        let right = after.get(key).copied();
        let change = match (left, right) {
            (Some(left), Some(right)) if left == right => continue,
            (Some(_), Some(_)) => Change::Modified,
            (Some(_), None) => Change::Removed,
            (None, Some(_)) => Change::Added,
            (None, None) => unreachable!("resource key was selected from an archive"),
        };
        let extension = ResType(key.1)
            .extension()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("type{}", key.1));
        entries.push(Entry {
            resref: &key.0,
            type_id: key.1,
            filename: format!("{}.{extension}", key.0),
            change,
            before_size: left.map(|bytes| bytes.len() as u64),
            after_size: right.map(|bytes| bytes.len() as u64),
        });
    }
    entries.retain(|row| args.view.accepts(row.before_size, row.after_size));
    let code = if entries.is_empty() {
        exit::OK
    } else {
        exit::DIFFER
    };
    if args.view.render(
        entries
            .iter()
            .map(|row| (row.filename.as_ref(), row.before_size, row.after_size)),
    )? {
        return Ok(code);
    }
    if ctx.out.text {
        println!("--- {}", left_path.display());
        println!("+++ {}", right_path.display());
        for entry in &entries {
            let marker = match entry.change {
                Change::Added => "+",
                Change::Removed => "-",
                Change::Modified => "~",
            };
            println!("{marker} {}", entry.filename);
        }
        println!("{} changed resources", entries.len());
    } else {
        ctx.out.json_value(&serde_json::json!({
            "left": left_path,
            "right": right_path,
            "equal": entries.is_empty(),
            "changes": entries,
        }))?;
    }
    Ok(code)
}
