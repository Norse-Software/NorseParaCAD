//! The user's own catalogue: parts a person (or a project) keeps for use again, each with a table
//! of variants (rows) over some of the part's parameters (columns) and, per row, the supplier's
//! data (vendor, article number, cost, mass and any other property) that goes into the part's
//! properties when the variant is placed in an assembly.
//!
//! This module is the data and the file format only: no geometry, no session. The commands that
//! make an entry from an open part, place a variant in an assembly and read or write CSV are in
//! `sf-assembly` (`owncatalog.rs`), which can read and write part files.
//!
//! # Where it is kept
//!
//! A catalogue is a folder. The user's catalogue is `SF_OWN_CATALOGUE_DIR`, else `catalogue` in
//! the settings folder (`sf_core::names::config_dir`); a project's catalogue is `catalogue` in
//! the project folder. Each entry is a folder of its own in it, named by the entry's slug:
//!
//! ```text
//! <catalogue>/<slug>/entry.json   the table (this module's `Entry`)
//! <catalogue>/<slug>/part.sforge  the part the variants are made from
//! ```
//!
//! # entry.json (format version 1)
//!
//! ```json
//! {
//!   "format": "norse-paracad-own-catalogue-entry",
//!   "version": 1,
//!   "name": "Angle bracket",
//!   "description": "Folded steel bracket",
//!   "group": "Brackets",
//!   "source": "Supplier price list, 2026",
//!   "currency": "EUR",
//!   "part": "part.sforge",
//!   "columns": ["w", "h"],
//!   "properties": ["Vendor", "ArticleNumber", "Cost", "Mass"],
//!   "rows": [
//!     {"name": "AB-40", "values": {"w": "40", "h": "30"},
//!      "properties": {"Vendor": "Example Ltd", "ArticleNumber": "123-40", "Cost": "2.5", "Mass": "0.12"}}
//!   ]
//! }
//! ```
//!
//! * `columns` are parameter names of the part; a cell is a number or an expression in the
//!   part's parameter language, and an empty (or missing) cell leaves the parameter as the part
//!   has it.
//! * `properties` are the property columns, in order. Names are letters, digits and underscores
//!   starting with a letter, at most 40 characters; values at most 500 characters. `Cost` is a
//!   number in `currency`, `Mass` a number in kilograms (the supplier's mass; it is what a parts
//!   list shows for the part in place of the mass measured from the model). The others are text.
//! * Members this version does not know are kept and written back.
//!
//! # CSV
//!
//! [`to_csv`] writes one line per row: `Variant`, then the columns, then the properties.
//! [`parse_csv`] reads comma, semicolon or tab separated text (whichever the header line uses),
//! with fields in double quotes where needed (RFC 4180). A decimal comma in a number cell is read
//! as a decimal point.
//!
//! # Data policy
//!
//! The entries are the person's own data. Nothing is shipped with the program; the rules of
//! `docs/CATALOGUE-DATA.md` (open sources, no copied tables of purchased standards) apply to what
//! is shipped. `source` says where the person took the supplier data from.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The `format` member of every entry file.
pub const FORMAT: &str = "norse-paracad-own-catalogue-entry";
/// The version this program writes; newer files are refused with a clear message.
pub const VERSION: u32 = 1;
/// The file of an entry, in its folder.
pub const ENTRY_FILE: &str = "entry.json";
/// The part of an entry, in its folder.
pub const PART_FILE: &str = "part.sforge";
/// The folder a catalogue has in a project, and in the settings folder.
pub const FOLDER: &str = "catalogue";
/// The supplier columns a new entry starts with.
pub const SUPPLIER_PROPERTIES: [&str; 4] = ["Vendor", "ArticleNumber", "Cost", "Mass"];
/// The property columns that hold numbers (with the unit they are in).
pub const NUMBER_PROPERTIES: [&str; 2] = ["Cost", "Mass"];
/// Longest name of an entry or a row.
pub const MAX_NAME: usize = 80;
/// Longest property name and value (the same limits as document properties).
pub const MAX_PROPERTY_NAME: usize = 40;
pub const MAX_PROPERTY_VALUE: usize = 500;

static USER_FOLDER: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Use `folder` as the user's catalogue (tests and the GUI's own tests use it so they do not
/// touch a person's catalogue); `None` goes back to the settings folder.
pub fn set_user_folder(folder: Option<PathBuf>) {
    if let Ok(mut g) = USER_FOLDER.lock() {
        *g = folder;
    }
}

/// The user's catalogue folder (see the module's notes). Nothing is made.
pub fn user_folder() -> PathBuf {
    if let Some(p) = USER_FOLDER.lock().ok().and_then(|g| g.clone()) {
        return p;
    }
    if let Some(p) = std::env::var_os("SF_OWN_CATALOGUE_DIR").filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    sf_core::names::config_dir().join(FOLDER)
}

/// A project's catalogue folder.
pub fn project_folder(project: &Path) -> PathBuf {
    project.join(FOLDER)
}

/// One variant: its name, a cell per column it sets, and its property values.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Row {
    pub name: String,
    #[serde(default)]
    pub values: BTreeMap<String, String>,
    #[serde(default)]
    pub properties: BTreeMap<String, String>,
}

/// One entry of a catalogue (one `entry.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub format: String,
    pub version: u32,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub source: String,
    /// The currency `Cost` is in (`EUR`, `NOK` ...); a label, never converted.
    #[serde(default)]
    pub currency: String,
    /// The part file, in the entry's folder.
    #[serde(default = "part_file")]
    pub part: String,
    #[serde(default)]
    pub columns: Vec<String>,
    #[serde(default)]
    pub properties: Vec<String>,
    #[serde(default)]
    pub rows: Vec<Row>,
    /// Members this version does not know, written back as they were.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn part_file() -> String {
    PART_FILE.to_owned()
}

impl Entry {
    /// A new entry with the supplier columns and no rows.
    pub fn new(name: &str) -> Entry {
        Entry {
            format: FORMAT.to_owned(),
            version: VERSION,
            name: name.to_owned(),
            description: String::new(),
            group: String::new(),
            source: String::new(),
            currency: String::new(),
            part: PART_FILE.to_owned(),
            columns: Vec::new(),
            properties: SUPPLIER_PROPERTIES
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            rows: Vec::new(),
            extra: Map::new(),
        }
    }

    /// The folder name of the entry.
    pub fn slug(&self) -> String {
        slug(&self.name)
    }

    pub fn row(&self, name: &str) -> Option<&Row> {
        self.rows.iter().find(|r| r.name == name)
    }

    /// The row's cell for a column, trimmed; empty when the row leaves the parameter as it is.
    pub fn cell(&self, row: &Row, column: &str) -> String {
        row.values
            .get(column)
            .map(|s| s.trim().to_owned())
            .unwrap_or_default()
    }

    /// Add a row, or change the cells and properties of the one of that name (the cells and
    /// properties given replace those there; an empty text clears one). A property new to the
    /// entry becomes a column of it; a cell must be for one of the columns.
    pub fn set_row(
        &mut self,
        name: &str,
        values: &BTreeMap<String, String>,
        properties: &BTreeMap<String, String>,
    ) -> Result<(), String> {
        check_name("variant", name)?;
        for c in values.keys() {
            if !self.columns.contains(c) {
                return Err(format!(
                    "`{c}` is not a column of `{}` (its columns are: {}).",
                    self.name,
                    list_or_none(&self.columns)
                ));
            }
        }
        let mut props = BTreeMap::new();
        for (k, v) in properties {
            check_property_name(k)?;
            props.insert(k.clone(), property_value(k, v)?);
        }
        for k in props.keys() {
            if !self.properties.contains(k) {
                self.properties.push(k.clone());
            }
        }
        let at = match self.rows.iter().position(|r| r.name == name) {
            Some(i) => i,
            None => {
                self.rows.push(Row {
                    name: name.to_owned(),
                    ..Row::default()
                });
                self.rows.len() - 1
            }
        };
        let row = &mut self.rows[at];
        for (k, v) in values {
            let v = number_cell(v);
            if v.is_empty() {
                row.values.remove(k);
            } else {
                row.values.insert(k.clone(), v);
            }
        }
        for (k, v) in props {
            if v.is_empty() {
                row.properties.remove(&k);
            } else {
                row.properties.insert(k, v);
            }
        }
        Ok(())
    }

    /// Rename a row. The new name must be free.
    pub fn rename_row(&mut self, old: &str, new: &str) -> Result<(), String> {
        check_name("variant", new)?;
        if old != new && self.row(new).is_some() {
            return Err(format!("`{}` has a variant `{new}` already.", self.name));
        }
        let r = self
            .rows
            .iter_mut()
            .find(|r| r.name == old)
            .ok_or_else(|| no_row(&self.name, old))?;
        r.name = new.to_owned();
        Ok(())
    }

    /// Take a row out.
    pub fn delete_row(&mut self, name: &str) -> Result<(), String> {
        let at = self
            .rows
            .iter()
            .position(|r| r.name == name)
            .ok_or_else(|| no_row(&self.name, name))?;
        self.rows.remove(at);
        Ok(())
    }

    /// Set the property columns: those left out lose their values in every row.
    pub fn set_property_columns(&mut self, names: &[String]) -> Result<(), String> {
        for n in names {
            check_property_name(n)?;
        }
        let mut seen = Vec::new();
        for n in names {
            if !seen.contains(n) {
                seen.push(n.clone());
            }
        }
        for r in &mut self.rows {
            r.properties.retain(|k, _| seen.contains(k));
        }
        self.properties = seen;
        Ok(())
    }

    /// Set the parameter columns: those left out lose their cells in every row. Whether they are
    /// parameters of the part is for the caller to check.
    pub fn set_columns(&mut self, names: &[String]) -> Result<(), String> {
        let mut seen: Vec<String> = Vec::new();
        for n in names {
            if !sf_core::params::is_identifier(n) {
                return Err(format!("`{n}` is not a parameter name."));
            }
            if !seen.contains(n) {
                seen.push(n.clone());
            }
        }
        for r in &mut self.rows {
            r.values.retain(|k, _| seen.contains(k));
        }
        self.columns = seen;
        Ok(())
    }

    /// The entry as its file has it.
    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    /// An entry from its file's JSON, checked.
    pub fn from_json(v: &Value) -> Result<Entry, String> {
        let format = v.get("format").and_then(Value::as_str).unwrap_or("");
        if format != FORMAT {
            return Err(format!("it is not a catalogue entry (format `{format}`)"));
        }
        let version = v.get("version").and_then(Value::as_u64).unwrap_or(0);
        if version > u64::from(VERSION) {
            return Err(format!(
                "it was written by a newer version of the program (entry format {version}, this one reads {VERSION})"
            ));
        }
        let e: Entry = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
        check_name("entry", &e.name)?;
        let mut names = Vec::new();
        for r in &e.rows {
            if names.contains(&r.name) {
                return Err(format!("the variant `{}` is there twice", r.name));
            }
            names.push(r.name.clone());
        }
        Ok(e)
    }
}

fn list_or_none(l: &[String]) -> String {
    if l.is_empty() {
        "none".to_owned()
    } else {
        l.join(", ")
    }
}

fn no_row(entry: &str, row: &str) -> String {
    format!("`{entry}` has no variant `{row}`.")
}

/// A name for an entry or a variant: letters, digits, spaces and `- _ . ( ) /` would be too much
/// for a file name, so `/` is left out; at most [`MAX_NAME`] characters, not starting with a dot.
pub fn check_name(what: &str, name: &str) -> Result<(), String> {
    let ok = !name.trim().is_empty()
        && name.trim() == name
        && name.chars().count() <= MAX_NAME
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '(' | ')' | '+'));
    if ok {
        Ok(())
    } else {
        Err(format!(
            "`{name}` cannot be the name of a {what}: use letters, digits, spaces and - _ . ( ) +, up to {MAX_NAME} characters, not starting with a dot."
        ))
    }
}

/// A property name: letters, digits and underscores, starting with a letter, at most 40.
pub fn check_property_name(name: &str) -> Result<(), String> {
    let first = name.chars().next().is_some_and(|c| c.is_ascii_alphabetic());
    if first && sf_core::params::is_identifier(name) && name.len() <= MAX_PROPERTY_NAME {
        Ok(())
    } else {
        Err(format!(
            "`{name}` is not a valid property name: letters, digits and underscores, starting with a letter, at most {MAX_PROPERTY_NAME} characters."
        ))
    }
}

/// A number written with a decimal comma (`12,5`) as the program writes it (`12.5`); anything
/// else as it was, trimmed.
pub fn number_cell(text: &str) -> String {
    let t = text.trim();
    if let Some((a, b)) = t.split_once(',') {
        let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
        let a_ok = digits(a.strip_prefix('-').unwrap_or(a));
        if a_ok && digits(b) {
            return format!("{a}.{b}");
        }
    }
    t.to_owned()
}

/// A property value, checked: at most 500 characters, and a number for `Cost` and `Mass`.
pub fn property_value(name: &str, value: &str) -> Result<String, String> {
    if value.chars().count() > MAX_PROPERTY_VALUE {
        return Err(format!(
            "A property value is at most {MAX_PROPERTY_VALUE} characters."
        ));
    }
    let v = if NUMBER_PROPERTIES.contains(&name) {
        let v = number_cell(value);
        if !v.is_empty() && v.parse::<f64>().map_or(true, |x| !x.is_finite()) {
            return Err(format!("`{name}` is a number, and `{value}` is not one."));
        }
        v
    } else {
        value.trim().to_owned()
    };
    Ok(v)
}

/// The folder name for an entry: lower case letters and digits, the rest as `-`.
pub fn slug(name: &str) -> String {
    let mut s = String::new();
    let mut dash = false;
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            s.push(c);
            dash = false;
        } else if !dash && !s.is_empty() {
            s.push('-');
            dash = true;
        }
    }
    while s.ends_with('-') {
        s.pop();
    }
    if s.is_empty() { "entry".to_owned() } else { s }
}

// ------------------------------------------------------------------ files

/// Every entry of a catalogue folder with its folder, by name; folders that are not entries are
/// listed apart, with why.
pub fn load_folder(folder: &Path) -> (Vec<(PathBuf, Entry)>, Vec<String>) {
    let mut found = Vec::new();
    let mut skipped = Vec::new();
    let Ok(dir) = std::fs::read_dir(folder) else {
        return (found, skipped);
    };
    for d in dir.flatten() {
        let p = d.path();
        if !p.is_dir() {
            continue;
        }
        let file = p.join(ENTRY_FILE);
        if !file.exists() {
            continue;
        }
        match read_entry(&p) {
            Ok(e) => found.push((p, e)),
            Err(why) => skipped.push(format!("{}: {why}", p.display())),
        }
    }
    found.sort_by_key(|a| a.1.name.to_lowercase());
    skipped.sort();
    (found, skipped)
}

/// The entry kept in a folder.
pub fn read_entry(dir: &Path) -> Result<Entry, String> {
    let text = std::fs::read_to_string(dir.join(ENTRY_FILE)).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("not JSON: {e}"))?;
    Entry::from_json(&v)
}

/// Write an entry's file into its folder (made when missing).
pub fn write_entry(dir: &Path, e: &Entry) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(&e.to_json()).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{ENTRY_FILE}.tmp"));
    std::fs::write(&tmp, text + "\n").map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join(ENTRY_FILE)).map_err(|e| e.to_string())
}

/// The entry of a catalogue by name (or slug), with its folder.
pub fn find_entry(folder: &Path, name: &str) -> Result<(PathBuf, Entry), String> {
    let (all, _) = load_folder(folder);
    let want = slug(name);
    if let Some(x) = all
        .iter()
        .find(|(_, e)| e.name == name)
        .or_else(|| all.iter().find(|(_, e)| e.name.eq_ignore_ascii_case(name)))
        .or_else(|| {
            all.iter()
                .find(|(p, _)| p.file_name().is_some_and(|f| f == want.as_str()))
        })
    {
        return Ok(x.clone());
    }
    let names: Vec<String> = all.iter().map(|(_, e)| e.name.clone()).collect();
    Err(if names.is_empty() {
        format!("The catalogue {} has no entries.", folder.display())
    } else {
        format!(
            "The catalogue {} has no entry `{name}` (it has: {}).",
            folder.display(),
            names.join(", ")
        )
    })
}

// ------------------------------------------------------------------ CSV

fn needs_quotes(field: &str, sep: char) -> bool {
    field.contains(sep)
        || field.contains('"')
        || field.contains('\n')
        || field.contains('\r')
        || field.trim() != field
}

fn csv_field(field: &str, sep: char) -> String {
    if needs_quotes(field, sep) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_owned()
    }
}

/// The header of an entry's CSV: `Variant`, the columns, the properties.
pub fn csv_header(e: &Entry) -> Vec<String> {
    let mut h = vec!["Variant".to_owned()];
    h.extend(e.columns.iter().cloned());
    h.extend(e.properties.iter().cloned());
    h
}

/// The entry's table as CSV with `sep` between fields and a line end after each line.
pub fn to_csv(e: &Entry, sep: char) -> String {
    let mut lines = vec![csv_header(e)];
    for r in &e.rows {
        let mut l = vec![r.name.clone()];
        l.extend(e.columns.iter().map(|c| e.cell(r, c)));
        l.extend(
            e.properties
                .iter()
                .map(|p| r.properties.get(p).cloned().unwrap_or_default()),
        );
        lines.push(l);
    }
    let mut out = String::new();
    for l in lines {
        let f: Vec<String> = l.iter().map(|x| csv_field(x, sep)).collect();
        out.push_str(&f.join(&sep.to_string()));
        out.push_str("\r\n");
    }
    out
}

/// The separator of a CSV text: the one of comma, semicolon and tab that its first line has most
/// of outside quotes (comma when none).
pub fn detect_separator(text: &str) -> char {
    let mut counts = [(',', 0usize), (';', 0), ('\t', 0)];
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            '\n' if !quoted => break,
            _ if !quoted => {
                for (s, n) in &mut counts {
                    if c == *s {
                        *n += 1;
                    }
                }
            }
            _ => {}
        }
    }
    counts
        .iter()
        .max_by_key(|(_, n)| *n)
        .filter(|(_, n)| *n > 0)
        .map_or(',', |(s, _)| *s)
}

/// The lines of a CSV text, each a list of fields. Blank lines are left out.
pub fn parse_csv(text: &str) -> Result<Vec<Vec<String>>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let sep = detect_separator(text);
    let mut lines = Vec::new();
    let mut line: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut was_quoted = false;
    let mut chars = text.chars().peekable();
    let mut number = 1;
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                }
            } else {
                if c == '\n' {
                    number += 1;
                }
                field.push(c);
            }
            continue;
        }
        match c {
            '"' if field.trim().is_empty() && !was_quoted => {
                field.clear();
                quoted = true;
                was_quoted = true;
            }
            '"' => {
                return Err(format!(
                    "line {number}: a quote in the middle of a field (write it as two quotes inside a quoted field)"
                ));
            }
            c if c == sep => {
                line.push(take_field(&mut field, was_quoted));
                was_quoted = false;
            }
            '\r' => {}
            '\n' => {
                line.push(take_field(&mut field, was_quoted));
                was_quoted = false;
                if !(line.len() == 1 && line[0].is_empty()) {
                    lines.push(std::mem::take(&mut line));
                } else {
                    line.clear();
                }
                number += 1;
            }
            c => {
                if was_quoted {
                    if !c.is_whitespace() {
                        return Err(format!(
                            "line {number}: text after the closing quote of a field"
                        ));
                    }
                } else {
                    field.push(c);
                }
            }
        }
    }
    if quoted {
        return Err(format!("line {number}: a quoted field is not closed"));
    }
    if !field.is_empty() || was_quoted || !line.is_empty() {
        line.push(take_field(&mut field, was_quoted));
        if !(line.len() == 1 && line[0].is_empty()) {
            lines.push(line);
        }
    }
    Ok(lines)
}

fn take_field(field: &mut String, quoted: bool) -> String {
    let f = std::mem::take(field);
    if quoted { f } else { f.trim().to_owned() }
}

/// What a CSV table did to an entry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CsvReport {
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub new_columns: Vec<String>,
    pub new_properties: Vec<String>,
}

/// Bring a CSV table (from [`parse_csv`]) into an entry. The first header is the variant name
/// (`Variant` or `Name`); a header that is a column of the entry, or one of `parameters` (the
/// part's parameters: it becomes a column), is a cell; any other is a property. With `replace`
/// the rows of the table are the entry's rows; without, rows of the same name are changed and
/// new ones added. Nothing is changed when a line is wrong.
pub fn apply_csv(
    e: &mut Entry,
    table: &[Vec<String>],
    parameters: &[String],
    replace: bool,
) -> Result<CsvReport, String> {
    let Some((header, body)) = table.split_first() else {
        return Err("the file is empty".to_owned());
    };
    let first = header.first().map(|h| h.trim().to_lowercase());
    if !matches!(first.as_deref(), Some("variant" | "name")) {
        return Err("the first column must be `Variant` (the name of each row)".to_owned());
    }
    let mut work = e.clone();
    let mut report = CsvReport::default();
    // what each header is
    let mut kinds: Vec<(String, bool)> = Vec::new();
    for h in &header[1..] {
        let h = h.trim().to_owned();
        if h.is_empty() {
            return Err("a column of the header has no name".to_owned());
        }
        if kinds.iter().any(|(k, _)| *k == h) {
            return Err(format!("the column `{h}` is there twice"));
        }
        let is_cell = work.columns.contains(&h) || parameters.contains(&h);
        if is_cell && !work.columns.contains(&h) {
            work.columns.push(h.clone());
            report.new_columns.push(h.clone());
        }
        if !is_cell {
            check_property_name(&h)?;
            if !work.properties.contains(&h) {
                work.properties.push(h.clone());
                report.new_properties.push(h.clone());
            }
        }
        kinds.push((h, is_cell));
    }
    if replace {
        work.rows.clear();
    }
    let mut seen: Vec<String> = Vec::new();
    for (n, line) in body.iter().enumerate() {
        let at = n + 2;
        if line.len() > header.len() {
            return Err(format!(
                "line {at} has {} fields and the header {}",
                line.len(),
                header.len()
            ));
        }
        let name = line[0].trim().to_owned();
        check_name("variant", &name).map_err(|m| format!("line {at}: {m}"))?;
        if seen.contains(&name) {
            return Err(format!("line {at}: the variant `{name}` is there twice"));
        }
        seen.push(name.clone());
        let mut values = BTreeMap::new();
        let mut props = BTreeMap::new();
        for (i, (h, is_cell)) in kinds.iter().enumerate() {
            let v = line.get(i + 1).cloned().unwrap_or_default();
            if *is_cell {
                values.insert(h.clone(), v);
            } else {
                props.insert(h.clone(), v);
            }
        }
        let existed = work.row(&name).is_some();
        work.set_row(&name, &values, &props)
            .map_err(|m| format!("line {at}: {m}"))?;
        if existed && !replace {
            report.changed.push(name);
        } else {
            report.added.push(name);
        }
    }
    *e = work;
    Ok(report)
}
