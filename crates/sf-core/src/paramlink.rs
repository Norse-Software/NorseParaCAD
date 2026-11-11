//! Parameters that come from somewhere else, and parameters with a list of values.
//!
//! * A **multi-value** parameter keeps a list of values (expressions) and the index of the one in
//!   use. Its expression is always the one in use, so it works like any parameter in expressions.
//! * A **linked** parameter is read from a file: a shared parameter file (`.sfparams`, JSON) that
//!   several parts read, or a spreadsheet saved as CSV. The file is named in the parameter (name
//!   and path); it is read again when the part is rebuilt, and the part keeps the last values it
//!   read, so it still builds when the file is away. A linked parameter cannot be edited in the part.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::params::{Parameter, ParameterTable, is_identifier};

/// What a parameter file or a spreadsheet row says about one parameter.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceParam {
    pub name: String,
    pub expression: String,
    pub unit: String,
    pub comment: String,
}

/// Where a linked parameter comes from.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    /// The path as it was given (relative to the document's folder, or absolute).
    pub file: String,
    /// The parameter's name in the file.
    pub name: String,
    /// `file` (a shared parameter file) or `csv`.
    pub kind: String,
}

impl Link {
    pub fn to_json(&self) -> Value {
        json!({"file": self.file, "name": self.name, "kind": self.kind})
    }

    pub fn from_json(v: &Value) -> Option<Link> {
        Some(Link {
            file: v.get("file")?.as_str()?.to_owned(),
            name: v.get("name")?.as_str()?.to_owned(),
            kind: v
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("file")
                .to_owned(),
        })
    }
}

/// The path of a link, from the folder of the document that holds it.
pub fn resolve(base: &Path, file: &str) -> PathBuf {
    let p = Path::new(file);
    if p.is_absolute() || base.as_os_str().is_empty() {
        p.to_path_buf()
    } else {
        base.join(p)
    }
}

impl Parameter {
    /// Where this parameter is read from, if it is linked.
    pub fn link(&self) -> Option<Link> {
        self.extra.get("link").and_then(Link::from_json)
    }

    /// The list of values of a multi-value parameter.
    pub fn values(&self) -> Option<Vec<String>> {
        let list = self.extra.get("values")?.as_array()?;
        Some(
            list.iter()
                .map(|v| match v {
                    Value::String(s) => s.clone(),
                    other => crate::params::py_str(other),
                })
                .collect(),
        )
    }

    /// The index of the value in use.
    pub fn selected(&self) -> usize {
        self.extra
            .get("selected")
            .and_then(Value::as_u64)
            .map_or(0, |n| usize::try_from(n).unwrap_or(0))
    }
}

// ------------------------------------------------------------------ the files

/// The files the program reads parameters from, by what the name ends in: a spreadsheet saved as
/// CSV (or TSV), else a shared parameter file.
pub fn kind_of(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("csv" | "tsv" | "txt") => "csv",
        _ => "file",
    }
}

fn bad_name(name: &str) -> bool {
    !is_identifier(name) || crate::expr::FUNCTIONS.contains(&name)
}

/// Read a shared parameter file or a CSV.
pub fn read_source(path: &Path) -> Result<Vec<SourceParam>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("could not read {}: {e}", path.display()))?;
    match kind_of(path) {
        "csv" => parse_csv(&text),
        _ => parse_shared(&text),
    }
    .map_err(|e| format!("{}: {e}", path.display()))
}

/// The text of a shared parameter file.
pub fn shared_json(params: &[SourceParam]) -> String {
    let list: Vec<Value> = params
        .iter()
        .map(|p| {
            json!({"name": p.name, "expression": p.expression, "unit": p.unit,
                   "comment": p.comment})
        })
        .collect();
    serde_json::to_string_pretty(&json!({"sforge_parameters": 1, "parameters": list}))
        .unwrap_or_default()
}

pub fn parse_shared(text: &str) -> Result<Vec<SourceParam>, String> {
    let v: Value =
        serde_json::from_str(text).map_err(|e| format!("this is not a parameter file ({e})"))?;
    let list = v
        .get("parameters")
        .and_then(Value::as_array)
        .ok_or("this is not a parameter file: it has no `parameters` list")?;
    let mut out: Vec<SourceParam> = Vec::new();
    for (i, entry) in list.iter().enumerate() {
        let name = entry
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("parameter {} has no name", i + 1))?;
        if bad_name(name) {
            return Err(format!("`{name}` is not a valid parameter name"));
        }
        if out.iter().any(|p| p.name == name) {
            return Err(format!("`{name}` is in the file twice"));
        }
        let text_of = |k: &str, d: &str| match entry.get(k) {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Null) | None => d.to_owned(),
            Some(other) => crate::params::py_str(other),
        };
        out.push(SourceParam {
            name: name.to_owned(),
            expression: text_of("expression", "0"),
            unit: text_of("unit", "mm"),
            comment: text_of("comment", ""),
        });
    }
    Ok(out)
}

/// One row of a CSV as its cells. Quotes hold a delimiter or a line break; `""` is a quote.
fn csv_rows(text: &str, delim: char) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    cell.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                cell.push(c);
            }
        } else if c == '"' && cell.is_empty() {
            quoted = true;
        } else if c == delim {
            row.push(std::mem::take(&mut cell));
        } else if c == '\n' || c == '\r' {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut cell));
            rows.push(std::mem::take(&mut row));
        } else {
            cell.push(c);
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

/// A spreadsheet saved as CSV: a header row with `name` and `value` (also `expression`), and
/// optionally `unit` and `comment` (also `description`), in any order. The delimiter is a comma,
/// a semicolon or a tab, whichever the header uses. In a file with semicolons a value written
/// with a decimal comma (`1,5`) is read as 1.5.
pub fn parse_csv(text: &str) -> Result<Vec<SourceParam>, String> {
    let text = text.trim_start_matches('\u{feff}');
    let first = text.lines().next().unwrap_or("");
    let delim = [';', '\t', ',']
        .into_iter()
        .max_by_key(|d| first.matches(*d).count())
        .filter(|d| first.contains(*d))
        .unwrap_or(',');
    let rows = csv_rows(text, delim);
    let Some(header) = rows.first() else {
        return Err("the file is empty: it needs a header row `name,value,unit,comment`".into());
    };
    let find = |names: &[&str]| {
        header.iter().position(|h| {
            let h = h.trim().to_ascii_lowercase();
            names.contains(&h.as_str())
        })
    };
    let Some(c_name) = find(&["name"]) else {
        return Err(
            "the header row has no `name` column (expected: name,value,unit,comment)".into(),
        );
    };
    let Some(c_value) = find(&["value", "expression"]) else {
        return Err(
            "the header row has no `value` column (expected: name,value,unit,comment)".into(),
        );
    };
    let c_unit = find(&["unit", "units"]);
    let c_comment = find(&["comment", "description", "note"]);
    let mut out: Vec<SourceParam> = Vec::new();
    for (n, row) in rows.iter().enumerate().skip(1) {
        if row.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        let cell = |i: usize| row.get(i).map_or("", |s| s.trim());
        let name = cell(c_name);
        if bad_name(name) {
            return Err(format!(
                "row {}: `{name}` is not a valid parameter name (letters, digits and underscores, not starting with a digit)",
                n + 1
            ));
        }
        if out.iter().any(|p| p.name == name) {
            return Err(format!("row {}: `{name}` is in the file twice", n + 1));
        }
        let mut value = cell(c_value).to_owned();
        if value.is_empty() {
            return Err(format!("row {}: `{name}` has no value", n + 1));
        }
        if delim == ';' && value.matches(',').count() == 1 && !value.contains('.') {
            let swapped = value.replace(',', ".");
            if swapped.parse::<f64>().is_ok() {
                value = swapped;
            }
        }
        out.push(SourceParam {
            name: name.to_owned(),
            expression: value,
            unit: c_unit.map_or("mm", cell).to_owned(),
            comment: c_comment.map_or("", cell).to_owned(),
        });
    }
    if out.is_empty() {
        return Err("the file has a header row but no parameters".into());
    }
    Ok(out)
}

// ------------------------------------------------------------------ the table

/// What reading the files again did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LinkReport {
    /// Linked parameters whose expression, unit or comment is now different.
    pub changed: Vec<String>,
    /// Things worth telling the person, in plain words.
    pub notes: Vec<String>,
    /// The files that were read (resolved), for knowing when a part is out of date.
    pub files: Vec<PathBuf>,
}

impl ParameterTable {
    /// The linked parameters, with where each comes from.
    pub fn links(&self) -> Vec<(String, Link)> {
        self.iter()
            .filter_map(|p| p.link().map(|l| (p.name.clone(), l)))
            .collect()
    }

    /// Read every linked parameter from its file again. The folder `base` is where relative
    /// paths start. A file that is away, or no longer has the parameter, leaves the last values in
    /// place and is noted.
    pub fn refresh_links(&mut self, base: &Path) -> LinkReport {
        let mut report = LinkReport::default();
        let mut cache: Vec<(String, Option<Vec<SourceParam>>)> = Vec::new();
        for (name, link) in self.links() {
            if !cache.iter().any(|(f, _)| *f == link.file) {
                let path = resolve(base, &link.file);
                report.files.push(path.clone());
                let rows = match read_source(&path) {
                    Ok(r) => Some(r),
                    Err(e) => {
                        report.notes.push(format!(
                            "The file of the linked parameters could not be read, so the last values are kept: {e}"
                        ));
                        None
                    }
                };
                cache.push((link.file.clone(), rows));
            }
            let Some(rows) = cache
                .iter()
                .find(|(f, _)| *f == link.file)
                .and_then(|(_, r)| r.as_ref())
            else {
                continue;
            };
            let Some(src) = rows.iter().find(|r| r.name == link.name) else {
                report.notes.push(format!(
                    "`{name}` is linked to `{}` in {}, which no longer has it: the last value is kept.",
                    link.name, link.file
                ));
                continue;
            };
            if let Some(p) = self.params_mut().get_mut(&name)
                && (p.expression != src.expression
                    || p.unit != src.unit
                    || p.comment != src.comment)
            {
                p.expression = src.expression.clone();
                p.unit = src.unit.clone();
                p.comment = src.comment.clone();
                report.changed.push(name.clone());
            }
        }
        self.evaluate_all();
        report
    }

    /// Make `name` a parameter with a list of values, the `selected` one in use.
    pub fn set_values(
        &mut self,
        name: &str,
        values: &[String],
        selected: usize,
        unit: Option<&str>,
        comment: Option<&str>,
    ) -> Result<(), String> {
        if values.len() < 2 {
            return Err("a multi-value parameter needs at least 2 values".into());
        }
        if selected >= values.len() {
            return Err(format!(
                "the selected value {selected} is outside the list: it has {} values (0 to {})",
                values.len(),
                values.len() - 1
            ));
        }
        if values.iter().any(|v| v.trim().is_empty()) {
            return Err("a value of the list is empty".into());
        }
        let chosen = values[selected].trim();
        if self.contains(name) {
            self.set_expression(name, chosen).map_err(|e| e.0)?;
            self.set_meta(name, unit, comment).map_err(|e| e.0)?;
        } else {
            self.add(name, chosen, unit.unwrap_or("mm"), comment.unwrap_or(""))
                .map_err(|e| e.0)?;
        }
        if let Some(p) = self.params_mut().get_mut(name) {
            p.extra.insert(
                "values".into(),
                Value::Array(values.iter().map(|v| json!(v.trim())).collect()),
            );
            p.extra.insert("selected".into(), json!(selected));
        }
        Ok(())
    }

    /// Use another value of a multi-value parameter.
    pub fn select(&mut self, name: &str, selected: usize) -> Result<(), String> {
        let Some(p) = self.get(name) else {
            return Err(format!("there is no parameter `{name}`"));
        };
        let Some(values) = p.values() else {
            return Err(format!(
                "`{name}` has one value: make it a multi-value parameter first (param.set_values)"
            ));
        };
        if selected >= values.len() {
            return Err(format!(
                "the value {selected} is outside the list of `{name}`: it has {} values (0 to {})",
                values.len(),
                values.len() - 1
            ));
        }
        self.set_expression(name, values[selected].trim())
            .map_err(|e| e.0)?;
        if let Some(p) = self.params_mut().get_mut(name) {
            p.extra.insert("selected".into(), json!(selected));
        }
        Ok(())
    }

    /// Make a plain parameter of `name`: no list of values, no link; the value stays.
    pub fn make_plain(&mut self, name: &str) {
        if let Some(p) = self.params_mut().get_mut(name) {
            for k in ["values", "selected", "link"] {
                p.extra.remove(k);
            }
        }
    }

    /// Link `name` to a parameter in a file: it takes the file's expression, unit and comment.
    pub fn set_link(&mut self, name: &str, link: &Link, src: &SourceParam) -> Result<(), String> {
        if self.contains(name) {
            self.set_expression(name, &src.expression)
                .map_err(|e| e.0)?;
            self.set_meta(name, Some(&src.unit), Some(&src.comment))
                .map_err(|e| e.0)?;
        } else {
            self.add(name, &src.expression, &src.unit, &src.comment)
                .map_err(|e| e.0)?;
        }
        if let Some(p) = self.params_mut().get_mut(name) {
            p.extra.remove("values");
            p.extra.remove("selected");
            p.extra.insert("link".into(), link.to_json());
        }
        Ok(())
    }
}

/// The extra keys of a parameter as the window and the commands show them.
pub fn extra_summary(extra: &Map<String, Value>) -> Value {
    json!({
        "values": extra.get("values").cloned().unwrap_or(Value::Null),
        "selected": extra.get("selected").cloned().unwrap_or(Value::Null),
        "link": extra.get("link").cloned().unwrap_or(Value::Null),
    })
}
