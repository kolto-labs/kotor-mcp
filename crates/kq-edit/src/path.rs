//! Standardized `kq` edit path parsing for GFF, 2DA, TLK, and SSF.
//!
//! Paths match `kq cat` / `kq grep` output:
//! - GFF: `A.B[3].C` with optional trailing `(strref)` or `(lang0)` selector
//!   (TSLPatcher `A\B\3\C` backslash syntax is also accepted verbatim).
//! - 2DA: `<row>.<column>` where `<row>` is a 0-based index or `@<rowlabel>`.
//! - TLK: `<strref>.<field>` (`text`, `sound`, `sound_length`, `volume_variance`,
//!   `pitch_variance`, `flags`).
//! - SSF: `<ENTRY_LABEL>` (from `odyssey_formats::ssf::ENTRY_LABELS`).

use odyssey_formats::ssf::ENTRY_LABELS;

use crate::error::{EditError, Result};

/// Parsed GFF path normalized to `kotor-formats` backslash notation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GffPath {
    /// Segment sequence without selector, e.g. `["ItemList", "0", "TemplateResRef"]`.
    pub segments: Vec<String>,
    /// Native backslash path without selector, e.g. `"ItemList\\0\\TemplateResRef"`.
    pub kotor_path: String,
    /// Optional localized selector including parens, e.g. `"(strref)"` or `"(lang0)"`.
    pub selector: Option<String>,
}

impl GffPath {
    /// Parse either `A.B[3].C(lang0)` or `A\B\3\C(lang0)` into normalized form.
    pub fn parse(raw: &str) -> Result<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(EditError::InvalidPath {
                path: raw.to_string(),
                message: "GFF path cannot be empty".into(),
            });
        }

        let (base, selector) = split_gff_selector(trimmed, raw)?;
        if base.is_empty() {
            return Err(EditError::InvalidPath {
                path: raw.to_string(),
                message: "missing field path before selector".into(),
            });
        }

        let segments = tokenize_gff_segments(base, raw)?;
        let kotor_path = segments.join("\\");
        Ok(Self {
            segments,
            kotor_path,
            selector,
        })
    }

    /// Native `kotor-formats` path including selector, e.g. `FirstName(lang0)`.
    pub fn with_selector(&self) -> String {
        match &self.selector {
            Some(sel) => format!("{}{}", self.kotor_path, sel),
            None => self.kotor_path.clone(),
        }
    }

    /// Parent path (for `struct_at` / `list_at_mut`) and final segment name.
    pub fn split_parent(&self) -> (String, &str) {
        if self.segments.len() <= 1 {
            (
                String::new(),
                self.segments.first().map(|s| s.as_str()).unwrap_or(""),
            )
        } else {
            let last = self.segments.last().map(|s| s.as_str()).unwrap_or("");
            let parent = self.segments[..self.segments.len() - 1].join("\\");
            (parent, last)
        }
    }
}

fn split_gff_selector<'a>(trimmed: &'a str, raw: &str) -> Result<(&'a str, Option<String>)> {
    if !trimmed.ends_with(')') {
        return Ok((trimmed, None));
    }
    let Some(open) = trimmed.rfind('(') else {
        return Err(EditError::InvalidPath {
            path: raw.to_string(),
            message: "unmatched ')' in path".into(),
        });
    };
    let inside = &trimmed[open + 1..trimmed.len() - 1];
    let lower = inside.to_ascii_lowercase();
    let valid = lower == "strref"
        || lower
            .strip_prefix("lang")
            .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()));
    if !valid {
        return Err(EditError::InvalidPath {
            path: raw.to_string(),
            message: format!(
                "unknown localized selector `({inside})`; expected `(strref)` or `(langN)`"
            ),
        });
    }
    Ok((&trimmed[..open], Some(format!("({lower})"))))
}

fn tokenize_gff_segments(base: &str, raw: &str) -> Result<Vec<String>> {
    let mut segments = Vec::new();
    for piece in base.split(['.', '\\']) {
        if piece.is_empty() {
            return Err(EditError::InvalidPath {
                path: raw.to_string(),
                message: "empty path segment".into(),
            });
        }
        // Handle `Field[3]` or chained `[0][1]`.
        let mut rest = piece;
        if let Some(idx) = rest.find('[') {
            let head = &rest[..idx];
            if !head.is_empty() {
                segments.push(head.to_string());
            } else if segments.is_empty() {
                return Err(EditError::InvalidPath {
                    path: raw.to_string(),
                    message: "index `[N]` cannot start a GFF path".into(),
                });
            }
            rest = &rest[idx..];
            while !rest.is_empty() {
                let Some(stripped) = rest.strip_prefix('[') else {
                    return Err(EditError::InvalidPath {
                        path: raw.to_string(),
                        message: format!("unexpected trailing text `{rest}` after `]`"),
                    });
                };
                let Some(close) = stripped.find(']') else {
                    return Err(EditError::InvalidPath {
                        path: raw.to_string(),
                        message: "unclosed `[` in GFF path".into(),
                    });
                };
                let num = &stripped[..close];
                if num.is_empty() || !num.chars().all(|c| c.is_ascii_digit()) {
                    return Err(EditError::InvalidPath {
                        path: raw.to_string(),
                        message: format!("list index `[{num}]` must be a non-negative integer"),
                    });
                }
                segments.push(num.to_string());
                rest = &stripped[close + 1..];
            }
        } else if rest.contains(']') {
            return Err(EditError::InvalidPath {
                path: raw.to_string(),
                message: "unmatched `]` in GFF path".into(),
            });
        } else {
            segments.push(piece.to_string());
        }
    }
    if segments.is_empty() {
        return Err(EditError::InvalidPath {
            path: raw.to_string(),
            message: "empty GFF path".into(),
        });
    }
    Ok(segments)
}

/// Parsed 2DA path: `<row>.<column>` where row is an index or `@<rowlabel>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TwoDaPath {
    pub row: TwoDaRowRef,
    /// `None` when addressing an entire row (e.g. `set`/`unset`? `get @label` reads the row).
    pub column: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TwoDaRowRef {
    Index(usize),
    Label(String),
}

impl TwoDaPath {
    pub fn parse(raw: &str) -> Result<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(EditError::InvalidPath {
                path: raw.to_string(),
                message:
                    "2DA path cannot be empty (expected `<row>.<column>` or `@<label>.<column>`)"
                        .into(),
            });
        }
        let (row_part, col_part) = match trimmed.split_once('.') {
            Some((r, c)) => {
                if c.is_empty() {
                    return Err(EditError::InvalidPath {
                        path: raw.to_string(),
                        message: "column name after `.` cannot be empty".into(),
                    });
                }
                (r, Some(c.to_string()))
            }
            None => (trimmed, None),
        };

        let row = if let Some(label) = row_part.strip_prefix('@') {
            if label.is_empty() {
                return Err(EditError::InvalidPath {
                    path: raw.to_string(),
                    message: "row label after `@` cannot be empty".into(),
                });
            }
            TwoDaRowRef::Label(label.to_string())
        } else {
            let idx = row_part
                .parse::<usize>()
                .map_err(|_| EditError::InvalidPath {
                    path: raw.to_string(),
                    message: format!(
                        "2DA row `{row_part}` must be a 0-based row index or `@<rowlabel>`"
                    ),
                })?;
            TwoDaRowRef::Index(idx)
        };

        Ok(Self {
            row,
            column: col_part,
        })
    }

    pub fn require_cell(&self, raw: &str) -> Result<(&TwoDaRowRef, &str)> {
        match &self.column {
            Some(col) => Ok((&self.row, col.as_str())),
            None => Err(EditError::InvalidPath {
                path: raw.to_string(),
                message: "expected `<row>.<column>` path".into(),
            }),
        }
    }
}

/// Supported TLK entry fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TlkField {
    Text,
    Sound,
    SoundLength,
    VolumeVariance,
    PitchVariance,
    Flags,
}

/// Parsed TLK path: `<strref>` (entry object) or `<strref>.<field>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TlkPath {
    pub strref: usize,
    pub field: Option<TlkField>,
}

impl TlkPath {
    pub fn parse(raw: &str) -> Result<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(EditError::InvalidPath {
                path: raw.to_string(),
                message: "TLK path cannot be empty (expected `<strref>.<field>`)".into(),
            });
        }
        let (idx_part, field_part) = match trimmed.split_once('.') {
            Some((i, f)) => (i, Some(f)),
            None => (trimmed, None),
        };
        let strref = idx_part
            .parse::<usize>()
            .map_err(|_| EditError::InvalidPath {
                path: raw.to_string(),
                message: format!("TLK strref `{idx_part}` must be a non-negative integer"),
            })?;

        let field = match field_part {
            None => None,
            Some(name) => Some(match name.to_ascii_lowercase().as_str() {
                "text" => TlkField::Text,
                "sound" | "sound_resref" => TlkField::Sound,
                "sound_length" => TlkField::SoundLength,
                "volume_variance" => TlkField::VolumeVariance,
                "pitch_variance" => TlkField::PitchVariance,
                "flags" => TlkField::Flags,
                other => {
                    return Err(EditError::InvalidPath {
                        path: raw.to_string(),
                        message: format!(
                            "unknown TLK field `{other}` (expected text, sound, sound_length, volume_variance, pitch_variance, or flags)"
                        ),
                    });
                }
            }),
        };

        Ok(Self { strref, field })
    }

    pub fn require_field(&self, raw: &str) -> Result<(usize, TlkField)> {
        match self.field {
            Some(field) => Ok((self.strref, field)),
            None => Err(EditError::InvalidPath {
                path: raw.to_string(),
                message: "expected `<strref>.<field>` (e.g. `0.text`)".into(),
            }),
        }
    }
}

/// Canonicalize an SSF soundset entry label using `ENTRY_LABELS` (case-insensitive).
pub fn resolve_ssf_label(raw: &str) -> Result<&'static str> {
    let trimmed = raw.trim();
    ENTRY_LABELS
        .iter()
        .copied()
        .find(|label| label.eq_ignore_ascii_case(trimmed))
        .ok_or_else(|| EditError::InvalidPath {
            path: raw.to_string(),
            message: format!(
                "`{trimmed}` is not a valid SSF entry label (examples: \"Battlecry 1\", \"Select 1\", \"Attack\")"
            ),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gff_dot_bracket_and_backslash_normalize_identically() {
        let a = GffPath::parse("ClassList[0].Class").unwrap();
        let b = GffPath::parse(r"ClassList\0\Class").unwrap();
        assert_eq!(a, b);
        assert_eq!(a.kotor_path, r"ClassList\0\Class");
        assert_eq!(a.split_parent(), (r"ClassList\0".to_string(), "Class"));

        let c = GffPath::parse("A.B[3].C(strref)").unwrap();
        assert_eq!(c.kotor_path, r"A\B\3\C");
        assert_eq!(c.selector.as_deref(), Some("(strref)"));
        assert_eq!(c.with_selector(), r"A\B\3\C(strref)");

        let d = GffPath::parse(r"EntryList\4\Text(LANG0)").unwrap();
        assert_eq!(d.kotor_path, r"EntryList\4\Text");
        assert_eq!(d.selector.as_deref(), Some("(lang0)"));
    }

    #[test]
    fn gff_rejects_malformed_paths() {
        for bad in ["", "[0]", "A[]", "A.B(foo)", "A..B", "A]B"] {
            assert!(GffPath::parse(bad).is_err(), "{bad} should fail");
        }
    }

    #[test]
    fn twoda_parses_index_and_label_rows() {
        let a = TwoDaPath::parse("12.race").unwrap();
        assert_eq!(a.row, TwoDaRowRef::Index(12));
        assert_eq!(a.column.as_deref(), Some("race"));

        let b = TwoDaPath::parse("@my_row.column_x").unwrap();
        assert_eq!(b.row, TwoDaRowRef::Label("my_row".into()));
        assert_eq!(b.column.as_deref(), Some("column_x"));

        assert!(TwoDaPath::parse("@").is_err());
        assert!(TwoDaPath::parse("abc.col").is_err());
        assert!(TwoDaPath::parse("1.").is_err());
    }

    #[test]
    fn tlk_parses_fields_and_rejects_unknowns() {
        let a = TlkPath::parse("42.text").unwrap();
        assert_eq!(a.strref, 42);
        assert_eq!(a.field, Some(TlkField::Text));

        for (raw, expected) in [
            ("0.sound", TlkField::Sound),
            ("1.sound_length", TlkField::SoundLength),
            ("2.volume_variance", TlkField::VolumeVariance),
            ("3.pitch_variance", TlkField::PitchVariance),
            ("4.flags", TlkField::Flags),
        ] {
            assert_eq!(TlkPath::parse(raw).unwrap().field, Some(expected));
        }
        assert!(TlkPath::parse("4.bogus").is_err());
        assert!(TlkPath::parse("abc.text").is_err());
    }

    #[test]
    fn ssf_label_lookup_is_case_insensitive() {
        assert_eq!(resolve_ssf_label("battlecry 1").unwrap(), "Battlecry 1");
        assert_eq!(resolve_ssf_label("LOW HEALTH").unwrap(), "Low health");
        assert!(resolve_ssf_label("Nonexistent").is_err());
    }
}
