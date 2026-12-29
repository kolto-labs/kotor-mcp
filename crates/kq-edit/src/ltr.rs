//! Edit individual KotOR LTR name-generation probabilities.

use kq_format::ltr::LETTERS;
use odyssey_formats::ltr::{Alphabet, Context, LtrError, LtrFile, Position};
use serde::{Deserialize, Serialize};

use crate::{EditError, Result};

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NamePosition {
    Start,
    Middle,
    End,
}

impl From<NamePosition> for Position {
    fn from(position: NamePosition) -> Self {
        match position {
            NamePosition::Start => Self::Start,
            NamePosition::Middle => Self::Middle,
            NamePosition::End => Self::End,
        }
    }
}

/// One probability-table entry. Context is the preceding zero, one or two letters.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProbabilityEdit {
    #[serde(default)]
    pub context: String,
    pub position: NamePosition,
    pub letter: char,
    pub chance: f64,
}

#[derive(Debug, Serialize)]
pub struct ProbabilityChange {
    pub context: String,
    pub position: NamePosition,
    pub letter: char,
    /// Preserve the original float32 bits even for a nonfinite stored value.
    pub before_bits: u32,
    pub chance: f32,
}

fn letter_index(byte: u8) -> Option<usize> {
    LETTERS.iter().position(|&letter| letter == byte)
}

/// Parse a KotOR table and retain any opaque bytes after it.
pub(crate) fn parse(bytes: &[u8]) -> Result<(LtrFile, &[u8])> {
    // KQ's LTR reader accepts bytes after the complete probability table.
    // Keep that suffix intact when editing a file that the reader accepts.
    let (table, suffix) = match LtrFile::parse(bytes) {
        Err(LtrError::WrongSize { expected, actual }) if actual > expected => {
            let (prefix, suffix) = bytes.split_at(expected);
            (LtrFile::parse(prefix), suffix)
        }
        parsed => (parsed, &[][..]),
    };
    let table = table.map_err(|error| EditError::Format(error.to_string()))?;
    if table.alphabet() != Alphabet::KnightsOfTheOldRepublic {
        return Err(EditError::Format("expected a KotOR 28-letter LTR".into()));
    }
    Ok((table, suffix))
}

/// Apply an ordered batch to native bytes. Every unselected word is serialized unchanged.
pub fn edit_probabilities(
    bytes: &[u8],
    edits: &[ProbabilityEdit],
) -> Result<(Vec<u8>, Vec<ProbabilityChange>)> {
    let (mut table, suffix) = parse(bytes)?;
    if edits.is_empty() {
        return Err(EditError::Schema("expected at least one LTR edit".into()));
    }

    let mut changes = Vec::with_capacity(edits.len());
    for (index, edit) in edits.iter().enumerate() {
        let invalid = |field: &str, expected: &str| EditError::InvalidValue {
            path: format!("edits[{index}].{field}"),
            expected_type: expected.into(),
        };
        let context = edit.context.to_ascii_lowercase();
        let context_index = |letter| {
            letter_index(letter).ok_or_else(|| invalid("context", "KotOR letters (a-z, ' or -)"))
        };
        let context_key = match context.as_bytes() {
            [] => Context::Single,
            [previous] => Context::Pair {
                previous: context_index(*previous)?,
            },
            [first, second] => Context::Triple {
                first: context_index(*first)?,
                second: context_index(*second)?,
            },
            _ => return Err(invalid("context", "at most two preceding letters")),
        };
        let letter = edit.letter.to_ascii_lowercase();
        let letter_key = u8::try_from(u32::from(letter))
            .ok()
            .and_then(letter_index)
            .ok_or_else(|| invalid("letter", "one KotOR letter (a-z, ' or -)"))?;
        if !(0.0..=1.0).contains(&edit.chance) {
            return Err(invalid("chance", "a finite number from 0 to 1"));
        }
        let row = table
            .probabilities_bits_mut(context_key, edit.position.into())
            .ok_or_else(|| invalid("context", "a context in the KotOR alphabet"))?;
        let chance = edit.chance as f32;
        let before_bits = std::mem::replace(&mut row[letter_key], chance.to_bits());
        changes.push(ProbabilityChange {
            context,
            position: edit.position,
            letter,
            before_bits,
            chance,
        });
    }
    let mut encoded = table.to_bytes();
    encoded.extend_from_slice(suffix);
    Ok((encoded, changes))
}
