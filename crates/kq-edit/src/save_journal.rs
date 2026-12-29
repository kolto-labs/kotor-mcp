//! Inspect and edit journal progress stored in Odyssey PARTYTABLE.res.

use odyssey_formats::gff::{FieldValue, GffFile, GffStruct};
use serde::Serialize;

use crate::{EditError, Result};

const ENTRIES: &str = "JNL_Entries";
const PLOT_ID: &str = "JNL_PlotID";
const STATE: &str = "JNL_State";

#[derive(Debug, Serialize)]
pub struct SavedJournalEntry<'a> {
    pub plot_id: &'a str,
    pub state: i32,
    pub date: Option<u32>,
    pub time: Option<u32>,
}

/// Read entries in stored order. An absent journal is an empty journal.
pub fn read(table: &GffFile) -> Result<Vec<SavedJournalEntry<'_>>> {
    if table.file_type != *b"PT  " {
        return Err(EditError::Format("expected an Odyssey party table".into()));
    }
    let rows = match table.root.field(ENTRIES).map(|field| &field.value) {
        Some(FieldValue::List(rows)) => rows,
        None => return Ok(Vec::new()),
        Some(_) => return Err(wrong_type(ENTRIES.into(), "List")),
    };
    rows.iter()
        .enumerate()
        .map(|(index, row)| {
            let field_path = |field| format!("{ENTRIES}[{index}].{field}");
            let Some(FieldValue::ExoString(plot_id)) = row.field(PLOT_ID).map(|f| &f.value) else {
                return Err(wrong_type(field_path(PLOT_ID), "ExoString"));
            };
            let Some(FieldValue::Int(state)) = row.field(STATE).map(|f| &f.value) else {
                return Err(wrong_type(field_path(STATE), "Int"));
            };
            Ok(SavedJournalEntry {
                plot_id,
                state: *state,
                date: optional_dword(row, "JNL_Date", field_path("JNL_Date"))?,
                time: optional_dword(row, "JNL_Time", field_path("JNL_Time"))?,
            })
        })
        .collect()
}

/// Change one existing plot state, leaving its timestamps and all other fields intact.
pub fn set_state(table: &mut GffFile, plot_id: &str, state: i32) -> Result<()> {
    if plot_id.trim().is_empty() {
        return Err(EditError::Schema("plot ID must not be blank".into()));
    }
    let mut matching = read(table)?
        .into_iter()
        .enumerate()
        .filter(|(_, row)| row.plot_id.eq_ignore_ascii_case(plot_id));
    let Some((index, _)) = matching.next() else {
        return Err(EditError::NotFound {
            path: format!("{ENTRIES}/{plot_id}"),
        });
    };
    if matching.next().is_some() {
        return Err(EditError::Schema(format!(
            "multiple saved journal entries match plot ID {plot_id}"
        )));
    }
    drop(matching);
    let field = table
        .list_at_mut(ENTRIES)?
        .and_then(|rows| rows.get_mut(index))
        .and_then(|row| row.field_mut(STATE))
        .ok_or_else(|| wrong_type(format!("{ENTRIES}[{index}].{STATE}"), "Int"))?;
    field.value = FieldValue::Int(state);
    Ok(())
}

fn optional_dword(row: &GffStruct, label: &str, path: String) -> Result<Option<u32>> {
    match row.field(label).map(|field| &field.value) {
        Some(FieldValue::Dword(value)) => Ok(Some(*value)),
        None => Ok(None),
        Some(_) => Err(wrong_type(path, "Dword")),
    }
}

fn wrong_type(path: String, expected: &str) -> EditError {
    EditError::InvalidValue {
        path,
        expected_type: expected.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use odyssey_formats::gff::GffField;

    #[test]
    fn edits_only_the_unique_existing_plot_state() {
        let mut table = GffFile::new_file("PT  ", "partytable.res");
        assert!(read(&table).unwrap().is_empty());
        assert!(set_state(&mut table, "study", 2).is_err());

        let row = |plot: &str| {
            let mut row = GffStruct::new();
            row.add_field(GffField::new(PLOT_ID, FieldValue::ExoString(plot.into())));
            row.add_field(GffField::new(STATE, FieldValue::Int(1)));
            row.add_field(GffField::new("JNL_Date", FieldValue::Dword(u32::MAX)));
            row.add_field(GffField::new("JNL_Time", FieldValue::Dword(42)));
            row
        };
        table.root.add_field(GffField::new(
            ENTRIES,
            FieldValue::List(vec![row("Study"), row("Neighbor")]),
        ));
        set_state(&mut table, "study", -1).unwrap();
        let entries = read(&table).unwrap();
        assert_eq!(entries[0].state, -1);
        assert_eq!(entries[0].date, Some(u32::MAX));
        assert_eq!(entries[0].time, Some(42));
        assert_eq!(entries[1].state, 1);

        table
            .list_at_mut(ENTRIES)
            .unwrap()
            .unwrap()
            .push(row("STUDY"));
        let before = table.to_bytes().unwrap();
        assert!(set_state(&mut table, "study", 3).is_err());
        assert_eq!(table.to_bytes().unwrap(), before);
    }
}
