//! Inspect and edit named globals in a KotOR save.

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{bail, ensure, Context, Result};
use kq_edit::write_to_file;
use kq_format::ResType;
use odyssey_formats::{
    erf::ErfFile,
    gff::GffFile,
    gvt::{read_globals, set_global, GlobalValue},
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    edit_target::{emit_dry_run, print_write_report},
    exit, Ctx,
};

#[derive(clap::Args)]
pub struct Args {
    #[command(subcommand)]
    action: Action,
}

#[derive(clap::Subcommand)]
enum Action {
    /// Show named global variables and their types.
    Globals {
        /// Save folder, loose GLOBALVARS.res, or a SAVEGAME.sav containing that resource.
        target: PathBuf,
    },
    /// Update one existing global variable.
    SetGlobal(SetGlobal),
}

#[derive(clap::Args)]
struct SetGlobal {
    /// Save folder, loose GLOBALVARS.res, or a SAVEGAME.sav containing that resource.
    target: PathBuf,
    /// Name in the save's global variable catalogue.
    name: String,
    /// JSON boolean, byte-sized number, string, or object with position and orientation vectors.
    value: String,
    /// Write the edited resource or capsule to a different file.
    #[arg(short = 'o', long, conflicts_with = "in_place")]
    output: Option<PathBuf>,
    /// Update the input resource or capsule.
    #[arg(long)]
    in_place: bool,
    /// Show the proposed change without writing anything.
    #[arg(long)]
    dry_run: bool,
    /// Overwrite without creating a backup.
    #[arg(long)]
    no_backup: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum InputValue {
    Boolean(bool),
    Number(u8),
    Location(Location),
    String(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Location {
    position: [f32; 3],
    orientation: [f32; 3],
}

struct SaveGlobals {
    path: PathBuf,
    table: GffFile,
    capsule: Option<(ErfFile, usize)>,
}

impl SaveGlobals {
    fn load(target: PathBuf) -> Result<Self> {
        let path = if target.is_dir() {
            match find_save_file(&target, "globalvars.res")? {
                Some(path) => path,
                None => find_save_file(&target, "savegame.sav")?
                    .context("save folder has neither GLOBALVARS.res nor SAVEGAME.sav")?,
            }
        } else {
            target
        };
        let label = path.to_string_lossy();
        let bytes = fs::read(&path).with_context(|| format!("cannot read {label}"))?;
        let (table, capsule) = if bytes.starts_with(b"ERF V1.0") || bytes.starts_with(b"SAV V1.0") {
            let archive = ErfFile::parse(&bytes, &label)?;
            let res = ResType::from_extension("res").context("missing resource type RES")?;
            let mut matches = archive
                .resources()
                .iter()
                .enumerate()
                .filter(|(_, member)| {
                    member.res_type == res.0 && member.resref.eq_ignore_ascii_case("globalvars")
                });
            let (index, member) = matches.next().context("capsule has no GLOBALVARS.res")?;
            ensure!(
                matches.next().is_none(),
                "capsule contains duplicate GLOBALVARS.res entries"
            );
            let table = GffFile::parse(&member.data, "globalvars.res")?;
            (table, Some((archive, index)))
        } else {
            (GffFile::parse(&bytes, &label)?, None)
        };
        Ok(Self {
            path,
            table,
            capsule,
        })
    }

    fn encode(self) -> Result<Vec<u8>> {
        let data = self.table.to_bytes()?;
        let Some((mut archive, index)) = self.capsule else {
            return Ok(data);
        };
        let mut member = archive.resources()[index].clone();
        member.data = data;
        archive.upsert_resource(member)?;
        Ok(archive.to_bytes()?)
    }
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    match args.action {
        Action::Globals { target } => {
            let save = SaveGlobals::load(target)?;
            ctx.out
                .json_value(&json!({"source": save.path, "globals": projected(&save.table)?}))?;
        }
        Action::SetGlobal(args) => {
            let value = match serde_json::from_str(&args.value)
                .context("expected a JSON boolean, integer 0–255, string, or location")?
            {
                InputValue::Boolean(value) => GlobalValue::Boolean(value),
                InputValue::Number(value) => GlobalValue::Number(value),
                InputValue::String(value) => GlobalValue::String(value),
                InputValue::Location(Location {
                    position,
                    orientation,
                }) => GlobalValue::Location {
                    position,
                    orientation,
                },
            };
            let mut save = SaveGlobals::load(args.target)?;
            let before = args.dry_run.then(|| projected(&save.table)).transpose()?;
            set_global(&mut save.table, &args.name, value)?;
            if let Some(before) = before {
                emit_dry_run(
                    ctx,
                    &save.path.to_string_lossy(),
                    &before,
                    &projected(&save.table)?,
                )?;
            } else {
                let output = match args.output {
                    Some(path) => path,
                    None if args.in_place => save.path.clone(),
                    None => bail!("pass --output or --in-place to write the edited save"),
                };
                let report = write_to_file(&output, &save.encode()?, args.no_backup)?;
                print_write_report(ctx, &report)?;
            }
        }
    }
    Ok(exit::OK)
}

fn find_save_file(directory: &Path, name: &str) -> Result<Option<PathBuf>> {
    let mut found = None;
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        if entry.file_name().eq_ignore_ascii_case(name) {
            ensure!(
                found.is_none(),
                "save folder contains duplicate {name} entries"
            );
            found = Some(entry.path());
        }
    }
    Ok(found)
}

fn projected(table: &GffFile) -> Result<Value> {
    let globals = read_globals(table)?
        .into_iter()
        .map(|(name, value)| {
            let (kind, value) = match value {
                GlobalValue::Boolean(value) => ("boolean", json!(value)),
                GlobalValue::Number(value) => ("number", json!(value)),
                GlobalValue::String(value) => ("string", json!(value)),
                GlobalValue::Location {
                    position,
                    orientation,
                } => (
                    "location",
                    json!({ "position": position, "orientation": orientation }),
                ),
            };
            json!({"name": name, "kind": kind, "value": value})
        })
        .collect();
    Ok(Value::Array(globals))
}
