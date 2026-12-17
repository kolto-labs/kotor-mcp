//! Directional NPC faction reputations stored in an Odyssey save's REPUTE.FAC.

use odyssey_formats::gff::{FieldValue as F, GffField, GffFile, GffStruct};
use serde::Serialize;

use crate::{EditError, Result};

#[derive(Debug, Serialize)]
pub struct Faction<'a> {
    pub id: u32,
    pub name: &'a str,
    pub parent_id: Option<u32>,
    pub global_effect: bool,
}

#[derive(Debug, Serialize)]
pub struct Reputation {
    /// The observing faction (FactionID1).
    pub observer: u32,
    /// The observed faction (FactionID2).
    pub subject: u32,
    /// Stored value, before the engine's clamp.
    pub value: u32,
}

#[derive(Debug, Serialize)]
pub struct Reputations<'a> {
    pub factions: Vec<Faction<'a>>,
    pub reputations: Vec<Reputation>,
}

fn type_error(path: impl Into<String>, expected: impl Into<String>) -> EditError {
    EditError::TypeMismatch {
        path: path.into(),
        message: expected.into(),
    }
}

fn invalid(path: impl Into<String>, expected: impl Into<String>) -> EditError {
    EditError::InvalidValue {
        path: path.into(),
        expected_type: expected.into(),
    }
}

fn list<'a>(file: &'a GffFile, key: &str) -> Result<&'a [GffStruct]> {
    match file.root.field(key).map(|field| &field.value) {
        Some(F::List(rows)) => Ok(rows),
        None => Ok(&[]),
        _ => Err(type_error(key, "expected a native list")),
    }
}

fn dword(row: &GffStruct, key: &str, path: &str) -> Result<u32> {
    let Some(F::Dword(value)) = row.field(key).map(|field| &field.value) else {
        return Err(type_error(
            format!("{path}.{key}"),
            "expected a native DWORD",
        ));
    };
    Ok(*value)
}

fn factions(file: &GffFile) -> Result<Vec<Faction<'_>>> {
    if file.type_name().trim() != "FAC" {
        return Err(type_error("repute.fac", "expected a native FAC resource"));
    }
    list(file, "FactionList")?
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let path = format!("FactionList[{index}]");
            let Some(F::ExoString(name)) = row.field("FactionName").map(|field| &field.value)
            else {
                return Err(type_error(
                    format!("{path}.FactionName"),
                    "expected a native ExoString",
                ));
            };
            let parent_id = match row.field("FactionParentID").map(|field| &field.value) {
                None | Some(F::Dword(u32::MAX)) => None,
                Some(F::Dword(value)) => Some(*value),
                _ => {
                    return Err(type_error(
                        format!("{path}.FactionParentID"),
                        "expected a native DWORD",
                    ))
                }
            };
            let global_effect = match row.field("FactionGlobal").map(|field| &field.value) {
                None => true,
                Some(F::Word(value)) => *value != 0,
                _ => {
                    return Err(type_error(
                        format!("{path}.FactionGlobal"),
                        "expected a native WORD",
                    ))
                }
            };
            Ok(Faction {
                id: index as u32,
                name,
                parent_id,
                global_effect,
            })
        })
        .collect()
}

fn reputations(file: &GffFile) -> Result<Vec<Reputation>> {
    list(file, "RepList")?
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let path = format!("RepList[{index}]");
            Ok(Reputation {
                observer: dword(row, "FactionID1", &path)?,
                subject: dword(row, "FactionID2", &path)?,
                value: dword(row, "FactionRep", &path)?,
            })
        })
        .collect()
}

/// Read the faction slots and stored reputation rows in their native order.
pub fn read_reputations(file: &GffFile) -> Result<Reputations<'_>> {
    Ok(Reputations {
        factions: factions(file)?,
        reputations: reputations(file)?,
    })
}

fn faction_id(factions: &[Faction<'_>], input: &str, field: &str) -> Result<u32> {
    if let Ok(id) = input.parse::<u32>() {
        if (id as usize) < factions.len() {
            return Ok(id);
        }
    } else {
        let mut matching = factions
            .iter()
            .filter(|faction| faction.name.eq_ignore_ascii_case(input));
        if let Some(faction) = matching.next() {
            if matching.next().is_none() {
                return Ok(faction.id);
            }
        }
    }
    Err(invalid(field, "an existing faction ID or unambiguous name"))
}

/// Set one directed pair, preserving unrelated rows and previously stored duplicates.
pub fn set_reputation(file: &mut GffFile, observer: &str, subject: &str, value: u32) -> Result<()> {
    if value > 100 {
        return Err(invalid("value", "a reputation from 0 to 100"));
    }
    let factions = factions(file)?;
    let observer = faction_id(&factions, observer, "observer")?;
    let subject = faction_id(&factions, subject, "subject")?;
    if subject == 0 {
        return Err(invalid(
            "subject",
            "a nonzero faction ID; KotOR ignores rows with FactionID2 = 0 when loading",
        ));
    }
    // The engine reads rows in order, so the last occurrence wins.
    let existing = reputations(file)?
        .iter()
        .rposition(|row| row.observer == observer && row.subject == subject);

    // Validation above checked the native list and its row types.
    if let Some(field) = file.root.field_mut("RepList") {
        let F::List(rows) = &mut field.value else {
            return Err(type_error("RepList", "expected a native list"));
        };
        if let Some(index) = existing {
            let field = rows[index]
                .field_mut("FactionRep")
                .ok_or_else(|| type_error("FactionRep", "expected a native DWORD"))?;
            field.value = F::Dword(value);
        } else {
            rows.push(new_row(rows.len() as u32, observer, subject, value));
        }
    } else {
        file.root.add_field(GffField::new(
            "RepList",
            F::List(vec![new_row(0, observer, subject, value)]),
        ));
    }
    Ok(())
}

fn new_row(id: u32, observer: u32, subject: u32, value: u32) -> GffStruct {
    let mut row = GffStruct::new();
    row.type_id = id;
    for (key, value) in [
        ("FactionID1", observer),
        ("FactionID2", subject),
        ("FactionRep", value),
    ] {
        row.add_field(GffField::new(key, F::Dword(value)));
    }
    row
}
