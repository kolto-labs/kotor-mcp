use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use kq_edit::{faction, to_typed_json, write_to_file, Doc};
use odyssey_formats::erf::{extension_to_res_type, ErfFile};
use odyssey_formats::gff::GffFile;

use crate::edit_target::{emit_dry_run, print_write_report};
use crate::{exit, Ctx};

#[derive(clap::Args)]
pub struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(clap::Subcommand)]
enum Command {
    /// Show faction slots and directional reputation values.
    Show {
        /// A save directory, SAVEGAME.sav, or loose FAC.
        target: PathBuf,
    },
    /// Edit how one faction perceives another.
    SetReputation {
        /// A save directory, SAVEGAME.sav, or loose FAC.
        target: PathBuf,
        /// The observing faction ID or name.
        observer: String,
        /// The observed faction ID or name.
        subject: String,
        /// Reputation to store, from 0 to 100.
        value: u32,
        #[command(flatten)]
        write: WriteArgs,
    },
}

#[derive(clap::Args)]
struct WriteArgs {
    /// Write the edited FAC or full save capsule to this file.
    #[arg(short, long, conflicts_with = "in_place")]
    output: Option<PathBuf>,
    /// Update the selected FAC or save capsule with an automatic backup.
    #[arg(long)]
    in_place: bool,
    /// Preview the changes to REPUTE.FAC without writing.
    #[arg(long)]
    dry_run: bool,
    /// Omit the backup when replacing an existing file.
    #[arg(long)]
    no_backup: bool,
}

struct Loaded {
    path: PathBuf,
    fac: GffFile,
    archive: Option<ErfFile>,
}

fn save_file(target: &Path) -> Result<PathBuf> {
    if !target.is_dir() {
        return Ok(target.to_owned());
    }
    let mut matches = Vec::new();
    for entry in fs::read_dir(target).with_context(|| format!("reading {}", target.display()))? {
        let entry = entry?;
        if entry.file_name().eq_ignore_ascii_case("savegame.sav") && entry.path().is_file() {
            matches.push(entry.path());
        }
    }
    let [path] = matches.as_slice() else {
        bail!("expected one SAVEGAME.sav in {}", target.display());
    };
    Ok(path.clone())
}

fn fac_members(archive: &ErfFile) -> impl Iterator<Item = &odyssey_formats::erf::Resource> {
    let fac_type = extension_to_res_type("fac");
    archive.resources().iter().filter(move |resource| {
        resource.res_type == fac_type && resource.resref.eq_ignore_ascii_case("repute")
    })
}

fn load(target: &Path) -> Result<Loaded> {
    let path = save_file(target)?;
    let label = path.to_string_lossy();
    let bytes = fs::read(&path).with_context(|| format!("reading {label}"))?;
    if bytes.starts_with(b"FAC ") {
        let fac = GffFile::parse(&bytes, &label)?;
        return Ok(Loaded {
            path,
            fac,
            archive: None,
        });
    }
    let archive = ErfFile::parse_preserving_names(&bytes, &label)
        .with_context(|| format!("{label} is neither a loose FAC nor a save capsule"))?;
    let fac = {
        let mut members = fac_members(&archive);
        let member = members
            .next()
            .with_context(|| format!("{label} contains no REPUTE.FAC"))?;
        if members.next().is_some() {
            bail!("{label} contains more than one REPUTE.FAC");
        }
        GffFile::parse(&member.data, &format!("{label}/repute.fac"))?
    };
    Ok(Loaded {
        path,
        fac,
        archive: Some(archive),
    })
}

fn edit(
    ctx: &Ctx,
    target: &Path,
    observer: &str,
    subject: &str,
    value: u32,
    write: &WriteArgs,
) -> Result<()> {
    let Loaded {
        path,
        mut fac,
        archive,
    } = load(target)?;
    let before = write.dry_run.then(|| to_typed_json(&Doc::Gff(fac.clone())));
    faction::set_reputation(&mut fac, observer, subject, value)?;
    if let Some(before) = before {
        let label = path.to_string_lossy();
        let label = if archive.is_some() {
            format!("{label}/repute.fac")
        } else {
            label.into_owned()
        };
        return emit_dry_run(ctx, &label, &before, &to_typed_json(&Doc::Gff(fac)));
    }
    let output = match &write.output {
        Some(path) => path,
        None if write.in_place => &path,
        None => bail!("pass --output or --in-place to write the faction data"),
    };
    let mut bytes = fac.to_bytes()?;
    if let Some(mut archive) = archive {
        let member = fac_members(&archive).next().context("missing REPUTE.FAC")?;
        let (name, res_type) = (member.resref.clone(), member.res_type);
        ensure!(
            archive.replace_resource_data(&name, res_type, &bytes),
            "capsule member {name} disappeared before writing"
        );
        bytes = archive.to_bytes()?;
    }
    let report = write_to_file(output, &bytes, write.no_backup)?;
    print_write_report(ctx, &report)
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    match args.command {
        Command::Show { target } => {
            let loaded = load(&target)?;
            let table = faction::read_reputations(&loaded.fac)?;
            if ctx.out.text {
                for faction in table.factions {
                    println!("{}\t{}", faction.id, faction.name);
                }
                for row in table.reputations {
                    println!("{} -> {}\t{}", row.observer, row.subject, row.value);
                }
            } else {
                ctx.out.json_value(&table)?;
            }
        }
        Command::SetReputation {
            target,
            observer,
            subject,
            value,
            write,
        } => {
            edit(ctx, &target, &observer, &subject, value, &write)?;
        }
    }
    Ok(exit::OK)
}
