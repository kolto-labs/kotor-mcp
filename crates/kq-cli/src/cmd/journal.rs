//! Inspect and edit KotOR module journals.

use anyhow::{bail, Result};
use kq_edit::{to_typed_json, Doc};
use odyssey_formats::{
    gff::ExoLocString,
    jrl::{plot, read_journal, set_entry_end, xp_percentage},
};
use serde_json::{json, Value};

use crate::{
    edit_target::{commit_doc_write, load_doc, WriteFlags},
    exit, Ctx,
};

#[derive(clap::Args)]
pub struct Args {
    #[command(subcommand)]
    action: Action,
}

#[derive(clap::Subcommand)]
enum Action {
    /// List quests and entry states.
    Show(Input),
    /// Change an existing entry's completion flag.
    SetEnd(SetEnd),
}

#[derive(clap::Args)]
struct Input {
    /// JRL resource name, binary file, or kq-typed-1 JSON.
    target: String,
    /// Read an indexed resource from this container.
    #[arg(long)]
    from: Option<String>,
}

#[derive(clap::Args)]
struct SetEnd {
    #[command(flatten)]
    input: Input,
    /// Existing quest tag.
    quest: String,
    /// Existing entry state ID.
    entry: u32,
    state: State,
    #[command(flatten)]
    write: WriteFlags,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum State {
    Active,
    Completed,
}

pub fn run(ctx: &Ctx, args: Args) -> Result<i32> {
    match args.action {
        Action::Show(input) => {
            let loaded = load_doc(ctx, &input.target, input.from.as_deref())?;
            let Doc::Gff(file) = &loaded.doc else {
                bail!("expected a JRL module journal");
            };
            let quests = read_journal(file)?
                .into_iter()
                .map(|quest| {
                    let plot = plot(&quest)?;
                    let entries = quest
                        .entries
                        .into_iter()
                        .map(|entry| {
                            Ok(json!({
                                "id": entry.id,
                                "end": entry.end,
                                "text": localized(entry.text),
                                "xp_percentage": xp_percentage(&entry)?,
                            }))
                        })
                        .collect::<Result<Vec<_>>>()?;
                    Ok(json!({
                        "tag": quest.tag,
                        "name": localized(quest.name),
                        "comment": quest.comment,
                        "priority": quest.priority,
                        "picture": quest.picture,
                        "plot_index": plot.index,
                        "planet_id": plot.planet_id,
                        "entries": entries,
                    }))
                })
                .collect::<Result<Vec<_>>>()?;
            ctx.out
                .json_value(&json!({"source": loaded.label, "quests": quests}))?;
        }
        Action::SetEnd(args) => {
            let mut loaded = load_doc(ctx, &args.input.target, args.input.from.as_deref())?;
            let before = to_typed_json(&loaded.doc);
            let Doc::Gff(file) = &mut loaded.doc else {
                bail!("expected a JRL module journal");
            };
            set_entry_end(
                file,
                &args.quest,
                args.entry,
                matches!(args.state, State::Completed),
            )?;
            commit_doc_write(
                ctx,
                &mut loaded.doc,
                &before,
                &loaded.filename,
                &loaded.origin,
                &args.write,
                &loaded.label,
            )?;
        }
    }
    Ok(exit::OK)
}

fn localized(value: Option<&ExoLocString>) -> Option<Value> {
    value.map(|value| {
        let substrings = value
            .substrings
            .iter()
            .map(|entry| json!({"string_id": entry.string_id, "text": entry.text}))
            .collect::<Vec<_>>();
        json!({"strref": value.strref, "substrings": substrings})
    })
}
