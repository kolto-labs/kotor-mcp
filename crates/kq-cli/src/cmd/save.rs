//! Inspect and edit the persistent state of a KotOR save.

use std::{
    fs,
    num::NonZeroU16,
    path::{Path, PathBuf},
};

use anyhow::{bail, ensure, Context, Result};
use kq_edit::{save_journal, write_to_file};
use kq_format::ResType;
use odyssey_formats::{
    erf::ErfFile,
    gff::{GffDocument, GffFile, GffWriteMode},
    gvt::{read_globals, set_global, GlobalValue},
    inventory::{read_inventory, set_inventory_value, InventoryItem, InventoryValue},
    party_table::{read_party_table, set_party_value, PartyValue},
    save_metadata::{read_save_metadata, set_save_title},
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
    /// Show the title, location, and play metadata recorded in a save.
    Metadata {
        /// Save folder, loose SAVENFO.res, or a SAVEGAME.sav containing that resource.
        target: PathBuf,
    },
    /// Change a save's displayed title without renaming its directory.
    Rename(Rename),
    /// Show named global variables and their types.
    Globals {
        /// Save folder, loose GLOBALVARS.res, or a SAVEGAME.sav containing that resource.
        target: PathBuf,
    },
    /// Update one existing global variable.
    SetGlobal(SetGlobal),
    /// Show the party roster and resources.
    Party {
        /// Save folder, loose PARTYTABLE.res, or a SAVEGAME.sav containing that resource.
        target: PathBuf,
    },
    /// Update one existing party resource or companion influence value.
    SetParty(SetParty),
    /// Show saved quest IDs, states, and timestamps from the party table.
    Journal {
        /// Save folder, loose PARTYTABLE.res, or a SAVEGAME.sav containing that resource.
        target: PathBuf,
    },
    /// Change the state of one existing saved journal entry.
    SetJournalState(SetJournalState),
    /// Show saved inventory items and nested container contents.
    Inventory {
        /// Save folder, loose INVENTORY.res, or a SAVEGAME.sav containing that resource.
        target: PathBuf,
    },
    /// Update an existing saved item's stack size or charges.
    SetInventory(SetInventory),
}

#[derive(clap::Args)]
struct Rename {
    /// Save folder, loose SAVENFO.res, or a SAVEGAME.sav containing that resource.
    target: PathBuf,
    /// New display title.
    title: String,
    #[command(flatten)]
    write: SaveWrite,
}

#[derive(clap::Args)]
struct SetGlobal {
    /// Save folder, loose GLOBALVARS.res, or a SAVEGAME.sav containing that resource.
    target: PathBuf,
    /// Name in the save's global variable catalogue.
    name: String,
    /// JSON boolean, byte-sized number, string, or object with position and orientation vectors.
    value: String,
    #[command(flatten)]
    write: SaveWrite,
}

#[derive(clap::Args)]
struct SetParty {
    /// Save folder, loose PARTYTABLE.res, or a SAVEGAME.sav containing that resource.
    target: PathBuf,
    field: PartyField,
    /// New integer value.
    #[arg(allow_negative_numbers = true)]
    value: i64,
    /// Companion slot for an influence edit.
    #[arg(long, required_if_eq("field", "influence"))]
    npc_slot: Option<usize>,
    #[command(flatten)]
    write: SaveWrite,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum PartyField {
    Credits,
    ExperiencePool,
    Components,
    Chemicals,
    Influence,
}

#[derive(clap::Args)]
struct SetJournalState {
    /// Save folder, loose PARTYTABLE.res, or a SAVEGAME.sav containing that resource.
    target: PathBuf,
    /// Existing quest identifier as recorded in the save.
    plot_id: String,
    /// New native signed journal state.
    #[arg(allow_negative_numbers = true)]
    state: i32,
    #[command(flatten)]
    write: SaveWrite,
}

#[derive(clap::Args)]
struct SetInventory {
    /// Save folder, loose INVENTORY.res, or a SAVEGAME.sav containing that resource.
    target: PathBuf,
    /// Zero-based item path separated by dots, for example 2.0 for item 0 inside container 2.
    item: String,
    field: InventoryField,
    value: u16,
    #[command(flatten)]
    write: SaveWrite,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum InventoryField {
    StackSize,
    Charges,
}

#[derive(clap::Args)]
struct SaveWrite {
    /// Write the edited resource or capsule to a different file.
    #[arg(short = 'o', long, conflicts_with = "in_place")]
    output: Option<PathBuf>,
    /// Update the input resource or capsule.
    #[arg(long)]
    in_place: bool,
    /// Show the proposed change without writing anything.
    #[arg(long)]
    dry_run: bool,
    /// Preserve the GFF layout. Edits that need a rebuild will fail.
    #[arg(long)]
    preserve_gff_layout: bool,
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

struct SaveResource {
    path: PathBuf,
    source: SaveSource,
}

enum SaveSource {
    Loose(Vec<u8>),
    Capsule(ErfFile, usize),
}

/// The default file tree and the opt-in layout-preserving tree share the same
/// edit and preview operations.
enum SaveDocument<'a> {
    Rebuild(GffFile),
    Preserve(GffDocument<'a>),
}

impl SaveDocument<'_> {
    fn table_mut(&mut self) -> &mut GffFile {
        match self {
            Self::Rebuild(table) => table,
            Self::Preserve(document) => document.file_mut(),
        }
    }

    fn encode(self) -> Result<Vec<u8>> {
        Ok(match self {
            Self::Rebuild(table) => table.to_bytes()?,
            Self::Preserve(document) => document.to_bytes_with(GffWriteMode::Preserve)?,
        })
    }
}

impl SaveResource {
    fn load(target: PathBuf, resref: &str) -> Result<Self> {
        let filename = format!("{resref}.res");
        let path = if target.is_dir() {
            match find_save_file(&target, &filename)? {
                Some(path) => path,
                None => find_save_file(&target, "savegame.sav")?.with_context(|| {
                    format!("save folder has neither {filename} nor SAVEGAME.sav")
                })?,
            }
        } else {
            target
        };
        let label = path.to_string_lossy();
        let bytes = fs::read(&path).with_context(|| format!("cannot read {label}"))?;
        let source = if matches!(
            bytes.get(..8),
            Some(b"ERF V1.0" | b"MOD V1.0" | b"SAV V1.0")
        ) {
            let archive = ErfFile::parse_preserving_names(&bytes, &label)?;
            let res = ResType::from_extension("res").context("missing resource type RES")?;
            let mut matches = archive
                .resources()
                .iter()
                .enumerate()
                .filter(|(_, member)| {
                    member.res_type == res.0 && member.resref.eq_ignore_ascii_case(resref)
                });
            let (index, _) = matches
                .next()
                .with_context(|| format!("capsule has no {filename}"))?;
            ensure!(
                matches.next().is_none(),
                "capsule contains duplicate {filename} entries"
            );
            SaveSource::Capsule(archive, index)
        } else {
            SaveSource::Loose(bytes)
        };
        Ok(Self { path, source })
    }

    fn gff_source(&self) -> &[u8] {
        match &self.source {
            SaveSource::Loose(bytes) => bytes,
            SaveSource::Capsule(archive, index) => &archive.resources()[*index].data,
        }
    }

    fn parse_table(&self) -> Result<GffFile> {
        Ok(GffFile::parse(
            self.gff_source(),
            &self.path.to_string_lossy(),
        )?)
    }

    fn encode(self, data: Vec<u8>) -> Result<Vec<u8>> {
        let SaveSource::Capsule(mut archive, index) = self.source else {
            return Ok(data);
        };
        let member = &archive.resources()[index];
        let (name, res_type) = (member.resref.clone(), member.res_type);
        ensure!(
            archive.replace_resource_data(&name, res_type, &data),
            "capsule member {name} disappeared before writing"
        );
        Ok(archive.to_bytes()?)
    }
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    match args.action {
        Action::Metadata { target } => {
            let save = SaveResource::load(target, "savenfo")?;
            ctx.out.json_value(
                &json!({"source": save.path, "metadata": metadata_json(&save.parse_table()?)?}),
            )?;
        }
        Action::Rename(args) => {
            edit(
                ctx,
                SaveResource::load(args.target, "savenfo")?,
                args.write,
                metadata_json,
                |table| Ok(set_save_title(table, &args.title)?),
            )?;
        }
        Action::Globals { target } => {
            let save = SaveResource::load(target, "globalvars")?;
            ctx.out.json_value(
                &json!({"source": save.path, "globals": projected(&save.parse_table()?)?}),
            )?;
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
            edit(
                ctx,
                SaveResource::load(args.target, "globalvars")?,
                args.write,
                projected,
                |table| Ok(set_global(table, &args.name, value)?),
            )?;
        }
        Action::Party { target } => {
            let save = SaveResource::load(target, "partytable")?;
            ctx.out.json_value(
                &json!({"source": save.path, "party": party_json(&save.parse_table()?)?}),
            )?;
        }
        Action::SetParty(args) => {
            let value = party_value(args.field, args.value, args.npc_slot)?;
            edit(
                ctx,
                SaveResource::load(args.target, "partytable")?,
                args.write,
                party_json,
                |table| Ok(set_party_value(table, value)?),
            )?;
        }
        Action::Journal { target } => {
            let save = SaveResource::load(target, "partytable")?;
            ctx.out.json_value(
                &json!({"source": save.path, "journal": journal_json(&save.parse_table()?)?}),
            )?;
        }
        Action::SetJournalState(args) => {
            edit(
                ctx,
                SaveResource::load(args.target, "partytable")?,
                args.write,
                journal_json,
                |table| Ok(save_journal::set_state(table, &args.plot_id, args.state)?),
            )?;
        }
        Action::Inventory { target } => {
            let save = SaveResource::load(target, "inventory")?;
            ctx.out.json_value(
                &json!({"source": save.path, "inventory": inventory_json(&save.parse_table()?)?}),
            )?;
        }
        Action::SetInventory(args) => {
            let path = args
                .item
                .split('.')
                .map(str::parse::<usize>)
                .collect::<Result<Vec<_>, _>>()
                .context("expected a zero-based item path such as 2.0")?;
            let value = match args.field {
                InventoryField::StackSize => InventoryValue::StackSize(
                    NonZeroU16::new(args.value).context("stack size must be at least 1")?,
                ),
                InventoryField::Charges => InventoryValue::Charges(
                    u8::try_from(args.value).context("charges must be between 0 and 255")?,
                ),
            };
            edit(
                ctx,
                SaveResource::load(args.target, "inventory")?,
                args.write,
                inventory_json,
                |table| Ok(set_inventory_value(table, &path, value)?),
            )?;
        }
    }
    Ok(exit::OK)
}

fn edit(
    ctx: &Ctx,
    save: SaveResource,
    write: SaveWrite,
    project: fn(&GffFile) -> Result<Value>,
    apply: impl FnOnce(&mut GffFile) -> Result<()>,
) -> Result<()> {
    let label = save.path.to_string_lossy();
    let mut document = if write.preserve_gff_layout {
        SaveDocument::Preserve(GffDocument::parse(save.gff_source(), &label)?)
    } else {
        SaveDocument::Rebuild(save.parse_table()?)
    };
    let before = write
        .dry_run
        .then(|| project(document.table_mut()))
        .transpose()?;
    apply(document.table_mut())?;
    if let Some(before) = before {
        let after = project(document.table_mut())?;
        if write.preserve_gff_layout {
            document.encode()?;
        }
        return emit_dry_run(ctx, &label, &before, &after);
    }
    let output = match write.output {
        Some(path) => path,
        None if write.in_place => save.path.clone(),
        None => bail!("pass --output or --in-place to write the edited save"),
    };
    let data = document.encode()?;
    let report = write_to_file(&output, &save.encode(data)?, write.no_backup)?;
    print_write_report(ctx, &report)
}

fn journal_json(table: &GffFile) -> Result<Value> {
    Ok(serde_json::to_value(save_journal::read(table)?)?)
}

fn metadata_json(table: &GffFile) -> Result<Value> {
    let info = read_save_metadata(table)?;
    Ok(json!({
        "title": info.title,
        "area_name": info.area_name,
        "last_module": info.last_module,
        "time_played": info.time_played,
        "cheat_used": info.cheat_used,
    }))
}

fn party_value(field: PartyField, value: i64, npc_slot: Option<usize>) -> Result<PartyValue> {
    ensure!(
        npc_slot.is_none() || matches!(field, PartyField::Influence),
        "--npc-slot only applies to influence"
    );
    let unsigned = || u32::try_from(value).context("value must fit an unsigned 32-bit integer");
    let signed = || i32::try_from(value).context("value must fit a signed 32-bit integer");
    Ok(match field {
        PartyField::Credits => PartyValue::Credits(unsigned()?),
        PartyField::ExperiencePool => PartyValue::ExperiencePool(signed()?),
        PartyField::Components => PartyValue::Components(unsigned()?),
        PartyField::Chemicals => PartyValue::Chemicals(unsigned()?),
        PartyField::Influence => PartyValue::Influence {
            npc_slot: npc_slot.context("influence requires --npc-slot")?,
            value: signed()?,
        },
    })
}

fn party_json(table: &GffFile) -> Result<Value> {
    let party = read_party_table(table)?;
    let members: Vec<_> = party
        .members
        .into_iter()
        .map(|member| json!({"npc_slot": member.npc_slot, "is_leader": member.is_leader}))
        .collect();
    let companions: Vec<_> = party.companions.into_iter().map(|companion| {
        json!({"available": companion.available, "selectability": companion.selectability})
    }).collect();
    Ok(json!({
        "credits": party.credits,
        "experience_pool": party.experience_pool,
        "controlled_npc": party.controlled_npc,
        "solo_mode": party.solo_mode,
        "members": members,
        "companions": companions,
        "components": party.components,
        "chemicals": party.chemicals,
        "influence": party.influence,
    }))
}

fn inventory_json(table: &GffFile) -> Result<Value> {
    fn item_json(item: InventoryItem<'_>) -> Value {
        let contents: Vec<_> = item.contents.into_iter().map(item_json).collect();
        json!({
            "tag": item.tag,
            "base_item": item.base_item,
            "stack_size": item.stack_size,
            "charges": item.charges,
            "max_charges": item.max_charges,
            "contents": contents,
        })
    }
    Ok(Value::Array(
        read_inventory(table)?.into_iter().map(item_json).collect(),
    ))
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

#[cfg(test)]
mod tests {
    use super::{ResType, SaveResource};
    use odyssey_formats::{
        erf::{ArchiveKind, ErfFile, Resource},
        gff::{FieldValue, GffField, GffFile},
    };
    use std::fs;

    #[test]
    fn save_edit_preserves_distinct_native_capsule_names() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("SAVEGAME.sav");
        let mut archive = ErfFile::create("SAVEGAME.sav", ArchiveKind::Sav);
        let res = ResType::from_extension("res").unwrap().0;
        let tpc = ResType::from_extension("tpc").unwrap().0;
        let mut table = GffFile::new_file("GVT ", "GLOBALVARS.res");
        table
            .root
            .add_field(GffField::new("ValBoolean", FieldValue::Void(vec![0])));
        for (name, res_type, data) in [
            ("GLOBALVARS", res, table.to_bytes().unwrap()),
            ("tile copy", tpc, vec![11]),
            ("tilecopy", tpc, vec![22]),
        ] {
            archive
                .upsert_exact_resource(Resource {
                    resref: name.into(),
                    res_type,
                    reserved_erf: 7,
                    reserved_rim: 0,
                    data,
                })
                .unwrap();
        }
        fs::write(&path, archive.to_bytes().unwrap()).unwrap();

        let save = SaveResource::load(path, "globalvars").unwrap();
        let mut table = save.parse_table().unwrap();
        table.root.field_mut("ValBoolean").unwrap().value = FieldValue::Void(vec![128]);
        let bytes = save.encode(table.to_bytes().unwrap()).unwrap();
        let updated = ErfFile::parse_preserving_names(&bytes, "edited.sav").unwrap();
        assert_eq!(updated.kind, ArchiveKind::Sav);
        assert_eq!(updated.count(), archive.count());
        for (index, (before, after)) in archive
            .resources()
            .iter()
            .zip(updated.resources())
            .enumerate()
        {
            assert_eq!(
                (&before.resref, before.res_type, before.reserved_erf),
                (&after.resref, after.res_type, after.reserved_erf)
            );
            if index == 0 {
                let table = GffFile::parse(&after.data, "GLOBALVARS.res").unwrap();
                assert_eq!(
                    table.root.field("ValBoolean").unwrap().value,
                    FieldValue::Void(vec![128])
                );
            } else {
                assert_eq!(after.data, before.data);
            }
        }
    }
}
