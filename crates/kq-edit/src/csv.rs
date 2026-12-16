//! RFC-4180 CSV conversion for `2DA` documents.

use odyssey_formats::twoda::{self, TwoDaFile};

use crate::doc::Doc;
use crate::error::{EditError, Result};

/// Encode a `2DA` document as CSV with row labels in column 0 (`Row Label,col1,...`).
pub fn to_csv(doc: &Doc) -> Result<String> {
    let Doc::TwoDa(table) = doc else {
        return Err(EditError::TypeMismatch {
            path: String::new(),
            message: format!("CSV export only supports 2DA (got {})", doc.format_name()),
        });
    };

    let mut out = String::new();
    write_csv_field(&mut out, "Row Label");
    for c in 0..table.column_count() {
        out.push(',');
        write_csv_field(&mut out, table.column_label(c)?);
    }
    out.push('\n');

    for r in 0..table.row_count() {
        write_csv_field(&mut out, table.row_label(r)?);
        for c in 0..table.column_count() {
            out.push(',');
            write_csv_field(&mut out, table.cell(r, c)?);
        }
        out.push('\n');
    }
    Ok(out)
}

/// Parse CSV text into a `2DA` [`Doc`].
///
/// Row 0 is treated as headers; column 0 is treated as the row label column when
/// its header is `"Row Label"`, `"rowlabel"`, `"@row"`, or empty `""` (otherwise
/// sequential `0..N` row labels are generated).
pub fn from_csv(raw: &str) -> Result<Doc> {
    let rows = parse_csv_rows(raw)?;
    if rows.is_empty() {
        return Err(EditError::Schema("CSV input is empty".into()));
    }
    let header = &rows[0];
    if header.is_empty() {
        return Err(EditError::Schema("CSV header row is empty".into()));
    }

    let first_col = header[0].trim();
    let has_row_label_col = first_col.is_empty()
        || first_col.eq_ignore_ascii_case("row label")
        || first_col.eq_ignore_ascii_case("rowlabel")
        || first_col.eq_ignore_ascii_case("@row");

    let col_start = usize::from(has_row_label_col);
    let cols: Vec<&str> = header[col_start..].iter().map(String::as_str).collect();
    if cols.is_empty() {
        return Err(EditError::Schema("CSV has no data columns".into()));
    }

    let mut row_storage: Vec<(String, Vec<String>)> = Vec::new();
    for (idx, row) in rows[1..].iter().enumerate() {
        let label = if has_row_label_col {
            row.first().cloned().unwrap_or_else(|| idx.to_string())
        } else {
            idx.to_string()
        };
        let mut cells = Vec::with_capacity(cols.len());
        for c in 0..cols.len() {
            let cell = row
                .get(col_start + c)
                .map(String::as_str)
                .unwrap_or("")
                .trim();
            cells.push(if cell.is_empty() {
                twoda::default_cell().to_string()
            } else {
                row[col_start + c].clone()
            });
        }
        row_storage.push((label, cells));
    }

    if row_storage.is_empty() {
        row_storage.push((
            "0".into(),
            vec![twoda::default_cell().to_string(); cols.len()],
        ));
    }

    let row_refs: Vec<(&str, Vec<&str>)> = row_storage
        .iter()
        .map(|(l, cs)| (l.as_str(), cs.iter().map(String::as_str).collect()))
        .collect();
    let table: TwoDaFile = twoda::build(&cols, &row_refs);
    Ok(Doc::TwoDa(table))
}

fn write_csv_field(out: &mut String, field: &str) {
    if field.contains([',', '"', '\n', '\r']) {
        out.push('"');
        for ch in field.chars() {
            if ch == '"' {
                out.push('"');
            }
            out.push(ch);
        }
        out.push('"');
    } else {
        out.push_str(field);
    }
}

fn parse_csv_rows(raw: &str) -> Result<Vec<Vec<String>>> {
    let mut rows = Vec::new();
    let mut current_row = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = raw.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
        } else {
            match ch {
                '"' if field.is_empty() => {
                    in_quotes = true;
                }
                ',' => {
                    current_row.push(std::mem::take(&mut field));
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    current_row.push(std::mem::take(&mut field));
                    if !current_row.iter().all(|c| c.is_empty()) || current_row.len() > 1 {
                        rows.push(std::mem::take(&mut current_row));
                    } else {
                        current_row.clear();
                    }
                }
                '\n' => {
                    current_row.push(std::mem::take(&mut field));
                    if !current_row.iter().all(|c| c.is_empty()) || current_row.len() > 1 {
                        rows.push(std::mem::take(&mut current_row));
                    } else {
                        current_row.clear();
                    }
                }
                other => field.push(other),
            }
        }
    }

    if in_quotes {
        return Err(EditError::Schema("unterminated quoted CSV field".into()));
    }
    if !field.is_empty() || !current_row.is_empty() {
        current_row.push(field);
        rows.push(current_row);
    }
    Ok(rows)
}
