//! LTR Markov tables used to generate random character names.
//!
//! Layout (V1.0): `"LTR "`, `"V1.0"`, a letter count that must be 28, then
//! start/middle/end probability triples for singles, then the same for each
//! previous letter (doubles) and each previous pair (triples).

use std::path::Path;

use crate::error::{FormatError, Result};
use crate::reader::Reader;
use odyssey_formats::ltr::{Context, LtrError, LtrFile, Position};

/// KotOR's 28-letter name alphabet, in table order.
pub const LETTERS: &[u8; 28] = b"abcdefghijklmnopqrstuvwxyz'-";

#[derive(Clone, Debug)]
pub struct Chance {
    pub start: f32,
    pub middle: f32,
    pub end: f32,
}

#[derive(Clone, Debug)]
pub struct Ltr {
    pub letter_count: u8,
    /// Per-letter start/middle/end probabilities.
    pub singles: Vec<Chance>,
}

pub fn sniff(data: &[u8]) -> bool {
    data.starts_with(b"LTR ")
}

pub fn read(data: &[u8], path: &Path) -> Result<Ltr> {
    let mut r = Reader::new(data, path);
    r.expect_signature("LTR V1.0")?;
    r.seek(8)?;
    let letter_count = r.u8()?;
    if letter_count != 28 {
        return Err(r.malformed(format!(
            "LTR files that do not handle exactly 28 characters are not supported (got {letter_count})"
        )));
    }
    // The shared reader owns the wire layout and validates every probability table.
    // KQ historically accepts an arbitrary suffix, so retry only the complete
    // prefix whose size the shared reader reports, without repeating its sizing.
    let file = match LtrFile::parse(data) {
        Err(LtrError::WrongSize { expected, actual }) if actual > expected => {
            LtrFile::parse(&data[..expected])
        }
        result => result,
    }
    .map_err(|error| match error {
        LtrError::WrongSize { actual, .. } => {
            // Retain the old cursor's first incomplete float and error category.
            let word = std::mem::size_of::<f32>();
            let offset = r.position() + (actual - r.position()) / word * word;
            FormatError::Truncated {
                path: path.to_path_buf(),
                offset,
                needed: word,
                len: actual,
            }
        }
        error => r.malformed(error.to_string()),
    })?;
    let distribution = |position| {
        file.probabilities_bits(Context::Single, position)
            .expect("the shared LTR codec always provides single-letter distributions")
    };
    let singles = distribution(Position::Start)
        .iter()
        .zip(distribution(Position::Middle))
        .zip(distribution(Position::End))
        .map(|((&start, &middle), &end)| Chance {
            start: f32::from_bits(start),
            middle: f32::from_bits(middle),
            end: f32::from_bits(end),
        })
        .collect();

    Ok(Ltr {
        letter_count,
        singles,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn rejects_wrong_letter_count() {
        let mut data = b"LTR V1.0".to_vec();
        data.push(26);
        assert!(read(&data, Path::new("nwn.ltr")).is_err());
    }
}
