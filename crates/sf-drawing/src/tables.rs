//! The geometry of a table's cells, and tables read from comma-separated text.

use crate::model::Table;

/// A rectangle on the sheet: left, bottom, right, top.
pub type CellRect = (f64, f64, f64, f64);

impl Table {
    /// Where a cell is on the sheet. `row` is the index among the table's rows (0 is the first
    /// row under the headings); `None` is the heading row. Gives nothing for a cell the table
    /// does not have, or for the heading row of a table that shows none.
    pub fn cell_rect(&self, row: Option<usize>, column: usize) -> Option<CellRect> {
        if column >= self.columns.len() {
            return None;
        }
        let line = match row {
            None if self.heading => 0,
            None => return None,
            Some(r) if r < self.rows.len() => r + usize::from(self.heading),
            Some(_) => return None,
        };
        let (x0, _, _, top) = self.bounds();
        let top = top
            - if self.title.is_empty() {
                0.0
            } else {
                self.row_height
            };
        let left = x0 + (0..column).map(|c| self.column_width(c)).sum::<f64>();
        let upper = top - line as f64 * self.row_height;
        Some((
            left,
            upper - self.row_height,
            left + self.column_width(column),
            upper,
        ))
    }

    /// Where the title row is, if the table has one.
    pub fn title_rect(&self) -> Option<CellRect> {
        if self.title.is_empty() {
            return None;
        }
        let (x0, _, x1, top) = self.bounds();
        Some((x0, top - self.row_height, x1, top))
    }
}

/// The separator a text of comma-separated values uses, judged by its first line: whichever of
/// comma, semicolon and tab occurs most outside quotes (a comma when none does).
pub fn detect_delimiter(text: &str) -> char {
    let mut counts = [(',', 0usize), (';', 0), ('\t', 0)];
    let mut quoted = false;
    for c in text.chars() {
        if c == '"' {
            quoted = !quoted;
        } else if c == '\n' && !quoted {
            break;
        } else if !quoted {
            for (d, n) in &mut counts {
                if c == *d {
                    *n += 1;
                }
            }
        }
    }
    let mut best = (',', 0);
    for (d, n) in counts {
        if n > best.1 {
            best = (d, n);
        }
    }
    best.0
}

/// Read comma-separated values into rows of cells: quoted cells may hold the separator, line
/// breaks and doubled quotes; a line break ends a row; blank lines are skipped.
pub fn parse_csv(text: &str, delimiter: char) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut was_quoted = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    let end_row =
        |row: &mut Vec<String>, cell: &mut String, rows: &mut Vec<Vec<String>>, q: bool| {
            if !(row.is_empty() && cell.is_empty() && !q) {
                row.push(std::mem::take(cell));
                rows.push(std::mem::take(row));
            }
            cell.clear();
        };
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cell.push('"');
                } else {
                    quoted = false;
                }
            } else {
                cell.push(c);
            }
        } else if c == '"' && cell.is_empty() {
            quoted = true;
            was_quoted = true;
        } else if c == delimiter {
            row.push(std::mem::take(&mut cell));
            was_quoted = true; // a row with a separator is a row, even when its cells are empty
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            end_row(&mut row, &mut cell, &mut rows, was_quoted);
            was_quoted = false;
        } else {
            cell.push(c);
        }
    }
    end_row(&mut row, &mut cell, &mut rows, was_quoted);
    rows
}
