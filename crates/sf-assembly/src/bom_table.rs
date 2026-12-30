//! The bill of materials as a table: level by level, as one flat list of parts, or as what the
//! assembly itself places; with quantities rolled up through the levels, a type per component
//! (normal, phantom, reference, purchased), the parts' own properties as columns, sorting, item
//! numbers and CSV.
//!
//! The rules of the types, as the list counts them:
//!
//! * **normal**: listed; a sub-assembly is followed by its own rows.
//! * **phantom**: not listed itself; what a phantom sub-assembly places is listed in its place, as
//!   if the parent placed it (and counted together with the parent's own rows of the same file).
//!   A phantom part has nothing inside it, so it is simply left out.
//! * **reference**: in the model, never in the list (and not in any quantity).
//! * **purchased**: listed as one line, bought whole: a purchased sub-assembly is not opened, and
//!   the parts-only list counts it as a part.
//!
//! The type is kept on the component in the assembly's file (`bom_type`); `normal` is not written.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::model::{DocKind, Document};
use sf_core::properties::{Measures, Properties};
use sf_core::session::Session;

use crate::bom::property;
use crate::commands::{Ref, assembly_id, built, find_occurrence, invalid, load, store};
use crate::library::{MAX_NESTING, key_for};
use crate::model::{Assembly, Occurrence};
use crate::rebuild::{component_path, label_of};
use crate::variants::{read_variant, variant_key};

const MODULE: &str = "assembly";

/// The types a component can have in the list.
pub const BOM_TYPES: [&str; 4] = ["normal", "phantom", "reference", "purchased"];

/// The type of a component in the list (`normal` when the file says nothing it knows).
pub fn bom_type(o: &Occurrence) -> &'static str {
    let t = o.extra.get("bom_type").and_then(Value::as_str);
    BOM_TYPES
        .iter()
        .find(|k| Some(**k) == t)
        .copied()
        .unwrap_or("normal")
}

/// Which list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum View {
    /// Level by level: 1, 1.1, 1.1.1, each sub-assembly followed by its own rows.
    #[default]
    Structured,
    /// Only parts (and purchased sub-assemblies), each file once, with its total quantity.
    Parts,
    /// Only what the assembly itself places, sub-assemblies as one line each.
    Top,
}

impl View {
    pub fn name(self) -> &'static str {
        match self {
            View::Structured => "structured",
            View::Parts => "parts",
            View::Top => "top",
        }
    }
}

/// Where the properties of a part come from, worked out with what it weighs (a property such as
/// a cost per kilogram reads `Mass`).
pub trait PropertyReader {
    fn read(&self, doc: &Document, mass_g: Option<f64>) -> BTreeMap<String, String>;
}

/// The document's own properties, each as the text a person reads, expressions worked out
/// (`sf_core::properties`). A property that cannot be worked out is an empty cell.
pub struct DocumentProperties;

impl PropertyReader for DocumentProperties {
    fn read(&self, doc: &Document, mass_g: Option<f64>) -> BTreeMap<String, String> {
        let props = Properties::of_document(doc).with_measures(Measures {
            mass_kg: mass_g.map(|g| g / 1000.0),
            ..Measures::default()
        });
        props
            .texts()
            .into_iter()
            .filter(|(_, v)| !v.is_empty())
            .collect()
    }
}

/// One line of the list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    /// `1`, `1.2`, `1.2.1` in the structured list; `1`, `2` in the others.
    pub item: String,
    /// 1 for what the assembly itself places.
    pub level: usize,
    /// How many in the parent (in the parts list: in the whole assembly).
    pub quantity: i64,
    /// How many in the whole assembly: the quantity times the parent's total.
    pub total: i64,
    pub assembly: bool,
    pub bom_type: &'static str,
    pub part_number: String,
    pub description: String,
    pub material: String,
    pub properties: BTreeMap<String, String>,
    /// The mass of one, in grams, when it can be known.
    pub unit_mass_g: Option<f64>,
    pub path: String,
    /// The file (and variant, and type) this line counts.
    pub key: String,
    /// The components of the open assembly this line counts (empty below level 1).
    pub occurrences: Vec<i64>,
}

/// The columns every list knows, with their headings. The parts' own properties follow them.
pub const STANDARD_COLUMNS: [(&str, &str); 11] = [
    ("item", "Item"),
    ("level", "Level"),
    ("quantity", "Quantity"),
    ("total", "Total quantity"),
    ("kind", "Kind"),
    ("bom_type", "Type"),
    ("part_number", "Part number"),
    ("description", "Description"),
    ("material", "Material"),
    ("unit_mass_g", "Unit mass (g)"),
    ("total_mass_g", "Total mass (g)"),
];

const NUMERIC: [&str; 5] = ["level", "quantity", "total", "unit_mass_g", "total_mass_g"];

/// A property that is one of the standard columns under another spelling (`PartNumber`).
fn is_standard_property(key: &str) -> bool {
    let k: String = key
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>()
        .to_lowercase();
    matches!(k.as_str(), "partnumber" | "description" | "material")
}

/// The columns a list shows, as (id, heading): the standard ones that mean something for this
/// view, then every property any line has, by name.
pub fn columns(lines: &[Line], view: View) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = STANDARD_COLUMNS
        .iter()
        .filter(|(id, _)| view == View::Structured || !matches!(*id, "level" | "total" | "kind"))
        .map(|(id, h)| ((*id).to_owned(), (*h).to_owned()))
        .collect();
    let props: BTreeSet<&String> = lines
        .iter()
        .flat_map(|l| l.properties.keys())
        .filter(|k| !is_standard_property(k))
        .filter(|k| !STANDARD_COLUMNS.iter().any(|(id, _)| id == k))
        .collect();
    out.extend(props.into_iter().map(|k| (k.clone(), k.clone())));
    out
}

fn mass_text(g: Option<f64>, decimal_comma: bool) -> String {
    let t = g.map_or_else(String::new, |g| format!("{g:.2}"));
    if decimal_comma {
        t.replace('.', ",")
    } else {
        t
    }
}

/// The text of one cell.
pub fn cell(line: &Line, column: &str, decimal_comma: bool) -> String {
    match column {
        "item" => line.item.clone(),
        "level" => line.level.to_string(),
        "quantity" => line.quantity.to_string(),
        "total" => line.total.to_string(),
        "kind" => if line.assembly { "Assembly" } else { "Part" }.to_owned(),
        "bom_type" => line.bom_type.to_owned(),
        "part_number" => line.part_number.clone(),
        "description" => line.description.clone(),
        "material" => line.material.clone(),
        "unit_mass_g" => mass_text(line.unit_mass_g, decimal_comma),
        "total_mass_g" => mass_text(
            line.unit_mass_g.map(|m| m * line.total as f64),
            decimal_comma,
        ),
        other => line.properties.get(other).cloned().unwrap_or_default(),
    }
}

// ------------------------------------------------------------------ gathering

/// How the mass of one part in grams is found: its file, its variant, the components of the
/// open assembly that place it and their extra data.
pub type MassOf<'a> =
    dyn FnMut(&Path, Option<&str>, &[i64], &Map<String, Value>) -> Option<f64> + 'a;

/// What the list needs from the world: the files, and the mass of one of a part.
pub struct Ctx<'a> {
    /// By file and variant.
    docs: HashMap<(PathBuf, Option<String>), Option<Document>>,
    props: &'a dyn PropertyReader,
    /// The mass of one part in grams: its file, its variant, the components of the open
    /// assembly that place it (empty below level 1).
    mass: &'a mut MassOf<'a>,
}

impl<'a> Ctx<'a> {
    pub fn new(props: &'a dyn PropertyReader, mass: &'a mut MassOf<'a>) -> Self {
        Ctx {
            docs: HashMap::new(),
            props,
            mass,
        }
    }

    fn doc(&mut self, p: &Path, variant: Option<&str>) -> Option<&Document> {
        self.docs
            .entry((p.to_path_buf(), variant.map(str::to_owned)))
            .or_insert_with(|| read_variant(p, variant).ok())
            .as_ref()
    }
}

struct Group {
    key: String,
    path: Option<PathBuf>,
    name: String,
    variant: Option<String>,
    quantity: i64,
    bom_type: &'static str,
    assembly: bool,
    ids: Vec<i64>,
}

fn base_of(p: &Path) -> PathBuf {
    std::path::absolute(p)
        .ok()
        .and_then(|a| a.parent().map(Path::to_path_buf))
        .unwrap_or_default()
}

/// The lines one assembly places, grouped by file (and variant, and type), with what phantom
/// sub-assemblies place pulled up in their place.
fn gather(
    asm: &Assembly,
    base: &Path,
    depth: usize,
    top: bool,
    ctx: &mut Ctx,
    groups: &mut Vec<Group>,
    index: &mut HashMap<String, usize>,
) {
    for o in asm.occurrences.iter().filter(|o| !o.suppressed) {
        let t = bom_type(o);
        if t == "reference" {
            continue;
        }
        let path = if base.as_os_str().is_empty() {
            None
        } else {
            component_path(o, base)
        };
        let variant = crate::variants::variant_of(o);
        let inner = path.as_ref().and_then(|p| {
            ctx.doc(p, variant.as_deref())
                .filter(|d| d.kind == DocKind::Assembly)
                .map(|d| Assembly::from_model(&d.model))
        });
        if t == "phantom" {
            if let (Some(inner), Some(p)) = (&inner, &path)
                && depth < MAX_NESTING
            {
                gather(inner, &base_of(p), depth + 1, false, ctx, groups, index);
            }
            continue;
        }
        let own = match &path {
            Some(p) => key_for(p),
            None => label_of(o).to_lowercase(),
        };
        let key = format!(
            "{}{}",
            variant_key(&own, variant.as_deref()),
            if t == "purchased" { "|purchased" } else { "" }
        );
        if let Some(&g) = index.get(&key) {
            groups[g].quantity += 1;
            if top {
                groups[g].ids.push(o.id);
            }
            continue;
        }
        let stem = |n: &str| match n.rfind('.') {
            Some(i) if i > 0 => n[..i].to_owned(),
            _ => n.to_owned(),
        };
        let mut name = stem(&o.reference.name);
        if name.is_empty() {
            name = label_of(o);
        }
        if let Some(i) = name.rfind(':') {
            name.truncate(i);
        }
        index.insert(key.clone(), groups.len());
        groups.push(Group {
            key,
            path,
            name,
            variant,
            quantity: 1,
            bom_type: t,
            assembly: inner.is_some(),
            ids: if top { vec![o.id] } else { Vec::new() },
        });
    }
}

/// Write the lines of one assembly (and, below, of its sub-assemblies) into `out`; the mass of
/// one of the assembly, when every line's mass is known.
#[allow(clippy::too_many_arguments)]
fn walk(
    asm: &Assembly,
    base: &Path,
    depth: usize,
    prefix: &str,
    parent_total: i64,
    emit_below: bool,
    ctx: &mut Ctx,
    out: &mut Vec<Line>,
) -> Option<f64> {
    let mut groups = Vec::new();
    let mut index = HashMap::new();
    gather(asm, base, depth, depth == 0, ctx, &mut groups, &mut index);
    let mut mass = Some(0.0);
    for (k, g) in groups.into_iter().enumerate() {
        let item = if prefix.is_empty() {
            format!("{}", k + 1)
        } else {
            format!("{prefix}.{}", k + 1)
        };
        let total = g.quantity * parent_total;
        let model = g
            .path
            .as_ref()
            .and_then(|p| ctx.doc(p, g.variant.as_deref()))
            .map(|d| d.model.clone());
        let part_number = property(model.as_ref(), "part_number", &g.name);
        let line = Line {
            item: item.clone(),
            level: depth + 1,
            quantity: g.quantity,
            total,
            assembly: g.assembly,
            bom_type: g.bom_type,
            part_number: match &g.variant {
                Some(v) => format!("{part_number} [{v}]"),
                None => part_number,
            },
            description: property(model.as_ref(), "description", ""),
            // (as `assembly.bom` says it: the part's own material name, the stand-in included)
            material: property(
                model.as_ref(),
                "material",
                model
                    .as_ref()
                    .and_then(|m| m.get("material"))
                    .and_then(Value::as_str)
                    .unwrap_or(""),
            ),
            properties: BTreeMap::new(),
            unit_mass_g: None,
            path: g
                .path
                .as_ref()
                .map_or_else(String::new, |p| p.display().to_string()),
            key: g.key.clone(),
            occurrences: g.ids.clone(),
        };
        let at = out.len();
        out.push(line);
        let unit = if g.assembly {
            let inner = g
                .path
                .as_ref()
                .and_then(|p| ctx.doc(p, g.variant.as_deref()))
                .map(|d| Assembly::from_model(&d.model));
            match (inner, &g.path) {
                (Some(inner), Some(p)) if depth + 1 < MAX_NESTING => {
                    let below = emit_below && g.bom_type != "purchased";
                    let mut scratch = Vec::new();
                    let target = if below { &mut *out } else { &mut scratch };
                    walk(
                        &inner,
                        &base_of(p),
                        depth + 1,
                        &item,
                        total,
                        below,
                        ctx,
                        target,
                    )
                }
                _ => None,
            }
        } else {
            match (&g.path, &model) {
                (Some(p), Some(m)) => (ctx.mass)(p, g.variant.as_deref(), &g.ids, m),
                _ => None,
            }
        };
        out[at].unit_mass_g = unit;
        // (after the mass: a property may be worked out from it)
        let props = ctx.props;
        out[at].properties = g
            .path
            .as_ref()
            .and_then(|p| ctx.doc(p, g.variant.as_deref()))
            .map(|d| props.read(d, unit))
            .unwrap_or_default();
        mass = match (mass, unit) {
            (Some(a), Some(u)) => Some(a + u * g.quantity as f64),
            _ => None,
        };
    }
    mass
}

/// The lines of the list of `asm` (whose relative paths are relative to `base`).
pub fn lines(asm: &Assembly, base: &Path, view: View, ctx: &mut Ctx) -> Vec<Line> {
    let mut all = Vec::new();
    walk(asm, base, 0, "", 1, view != View::Top, ctx, &mut all);
    match view {
        View::Structured | View::Top => all,
        View::Parts => {
            let mut out: Vec<Line> = Vec::new();
            for l in all
                .into_iter()
                .filter(|l| !l.assembly || l.bom_type == "purchased")
            {
                if let Some(seen) = out.iter_mut().find(|o| o.key == l.key) {
                    seen.total += l.total;
                    seen.quantity = seen.total;
                    seen.occurrences.extend(&l.occurrences);
                    continue;
                }
                out.push(Line {
                    level: 1,
                    quantity: l.total,
                    ..l
                });
            }
            for (k, l) in out.iter_mut().enumerate() {
                l.item = (k + 1).to_string();
            }
            out
        }
    }
}

// ------------------------------------------------------------------ sorting

fn compare_items(a: &str, b: &str) -> std::cmp::Ordering {
    let parts = |s: &str| -> Vec<u64> { s.split('.').map(|p| p.parse().unwrap_or(0)).collect() };
    parts(a).cmp(&parts(b))
}

fn compare_cells(column: &str, a: &Line, b: &Line) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    if column == "item" {
        return compare_items(&a.item, &b.item);
    }
    let (x, y) = (cell(a, column, false), cell(b, column, false));
    match (x.is_empty(), y.is_empty()) {
        (true, true) => return Ordering::Equal,
        (true, false) => return Ordering::Greater,
        (false, true) => return Ordering::Less,
        _ => {}
    }
    if (NUMERIC.contains(&column) || column.ends_with("_g"))
        && let (Ok(p), Ok(q)) = (x.parse::<f64>(), y.parse::<f64>())
    {
        return p.total_cmp(&q);
    }
    // a property holding numbers sorts as numbers too
    if let (Ok(p), Ok(q)) = (x.trim().parse::<f64>(), y.trim().parse::<f64>()) {
        return p.total_cmp(&q);
    }
    x.to_lowercase().cmp(&y.to_lowercase())
}

/// Sort the lines by a column. In the structured list only lines with the same parent change
/// places, and each sub-assembly keeps its own rows under it. Lines that are equal keep their
/// order; an empty cell goes last.
pub fn sort_lines(lines: Vec<Line>, column: &str, descending: bool) -> Vec<Line> {
    let Some(min) = lines.iter().map(|l| l.level).min() else {
        return lines;
    };
    let mut blocks: Vec<(Line, Vec<Line>)> = Vec::new();
    for l in lines {
        if l.level == min || blocks.is_empty() {
            blocks.push((l, Vec::new()));
        } else if let Some(b) = blocks.last_mut() {
            b.1.push(l);
        }
    }
    blocks.sort_by(|a, b| {
        // an empty cell goes last whichever way the rest is sorted
        let empty = |l: &Line| column != "item" && cell(l, column, false).is_empty();
        match (empty(&a.0), empty(&b.0)) {
            (true, true) => return std::cmp::Ordering::Equal,
            (true, false) => return std::cmp::Ordering::Greater,
            (false, true) => return std::cmp::Ordering::Less,
            _ => {}
        }
        let o = compare_cells(column, &a.0, &b.0);
        if descending { o.reverse() } else { o }
    });
    let mut out = Vec::new();
    for (head, rest) in blocks {
        out.push(head);
        out.extend(sort_lines(rest, column, descending));
    }
    out
}

/// Number the lines again in the order they stand: 1, 2, 3 (and 2.1, 2.2 under 2).
pub fn renumber(lines: &mut [Line]) {
    let mut counters: Vec<usize> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for l in lines.iter_mut() {
        let depth = l.level.max(1);
        counters.truncate(depth);
        names.truncate(depth - 1);
        while counters.len() < depth {
            counters.push(0);
        }
        counters[depth - 1] += 1;
        let own = counters[depth - 1].to_string();
        l.item = if names.is_empty() {
            own.clone()
        } else {
            format!("{}.{own}", names.join("."))
        };
        names.push(own);
    }
}

// ------------------------------------------------------------------ CSV

fn csv_field(s: &str, sep: char) -> String {
    let needs = s.contains(sep)
        || s.contains('"')
        || s.contains('\n')
        || s.contains('\r')
        || s.starts_with(' ')
        || s.ends_with(' ');
    if needs {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_owned()
    }
}

/// A table as comma-separated values (RFC 4180: a field with the separator, a quote or a line
/// break in it is put in quotes, and a quote in it is written twice; lines end in CR LF).
pub fn to_csv(header: &[String], rows: &[Vec<String>], sep: char) -> String {
    let mut out = String::new();
    for row in std::iter::once(header).chain(rows.iter().map(Vec::as_slice)) {
        let fields: Vec<String> = row.iter().map(|f| csv_field(f, sep)).collect();
        out.push_str(&fields.join(&sep.to_string()));
        out.push_str("\r\n");
    }
    out
}

// ------------------------------------------------------------------ the commands

fn default_true() -> bool {
    true
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TableInput {
    doc: Option<String>,
    /// structured (level by level, the default), parts (each part once with its total) or top
    /// (only what the assembly itself places).
    #[serde(default)]
    view: View,
    /// The columns, by id (see `columns` in the answer; a part's own property by its name). All
    /// when left out.
    columns: Option<Vec<String>>,
    /// Sort by this column. In the structured list rows change places only among their siblings.
    sort: Option<String>,
    #[serde(default)]
    descending: bool,
    /// Number the items again in the sorted order (otherwise they keep the numbers of the
    /// assembly's own order).
    #[serde(default)]
    renumber: bool,
    /// Also give the table as CSV text.
    #[serde(default)]
    csv: bool,
    /// The CSV separator: "," (the default) or ";". With ";" numbers are written with a
    /// decimal comma, as a spreadsheet set to such a locale reads them.
    separator: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExportInput {
    doc: Option<String>,
    /// Where to write the CSV file, inside the project folder. `.csv` is added if missing.
    path: String,
    #[serde(default)]
    overwrite: bool,
    #[serde(default)]
    view: View,
    columns: Option<Vec<String>>,
    sort: Option<String>,
    #[serde(default)]
    descending: bool,
    #[serde(default)]
    renumber: bool,
    separator: Option<String>,
    /// Write the column headings as the first line.
    #[serde(default = "default_true")]
    header: bool,
}

struct Table {
    view: View,
    columns: Vec<(String, String)>,
    lines: Vec<Line>,
    sep: char,
}

impl Table {
    fn rows(&self) -> Vec<Vec<String>> {
        let comma = self.sep == ';';
        self.lines
            .iter()
            .map(|l| {
                self.columns
                    .iter()
                    .map(|(id, _)| cell(l, id, comma))
                    .collect()
            })
            .collect()
    }

    fn headings(&self) -> Vec<String> {
        self.columns.iter().map(|(_, h)| h.clone()).collect()
    }
}

fn separator(s: Option<&str>) -> Result<char, CommandError> {
    match s.unwrap_or(",") {
        "," => Ok(','),
        ";" => Ok(';'),
        "\t" | "tab" => Ok('\t'),
        other => Err(invalid(format!(
            "`{other}` is not a separator: give \",\", \";\" or \"tab\"."
        ))),
    }
}

#[allow(clippy::too_many_arguments)]
fn table(
    session: &mut Session,
    doc: Option<&str>,
    view: View,
    columns: Option<&[String]>,
    sort: Option<&str>,
    descending: bool,
    again: bool,
    sep: Option<&str>,
) -> Result<(String, Table), CommandError> {
    let sep = separator(sep)?;
    let (id, b) = built(session, doc)?;
    let mut mass = crate::commands::part_mass(session, &b);
    let props = DocumentProperties;
    let mut ctx = Ctx::new(&props, &mut mass);
    let mut ls = lines(&b.assembly, &b.base, view, &mut ctx);
    let all = self::columns(&ls, view);
    let cols = match columns {
        None => all,
        Some(want) => {
            let mut out = Vec::new();
            for w in want {
                // a standard column this list leaves out by itself (the total of a parts list),
                // or a property no line has yet (an empty column, not a mistake)
                let c = all
                    .iter()
                    .find(|(id, _)| id == w)
                    .cloned()
                    .or_else(|| {
                        STANDARD_COLUMNS
                            .iter()
                            .find(|(id, _)| id == w)
                            .map(|(id, h)| ((*id).to_owned(), (*h).to_owned()))
                    })
                    .unwrap_or_else(|| (w.clone(), w.clone()));
                out.push(c);
            }
            out
        }
    };
    if let Some(s) = sort {
        if !STANDARD_COLUMNS.iter().any(|(id, _)| *id == s)
            && !ls.iter().any(|l| l.properties.contains_key(s))
        {
            return Err(invalid(format!("`{s}` is not a column to sort by.")));
        }
        ls = sort_lines(ls, s, descending);
    }
    if again {
        renumber(&mut ls);
    }
    Ok((
        id,
        Table {
            view,
            columns: cols,
            lines: ls,
            sep,
        },
    ))
}

/// Say which parts of the list have no material: their masses are not real ones.
fn warn_bare(session: &mut Session, doc: &str, out: Output) -> CommandResult {
    let (_, b) = built(session, Some(doc))?;
    // (the list weighs each part by its own file, whatever the assembly says of itself)
    Ok(
        match crate::massprops::unmaterialed_warning(&b.assembly, &Map::new(), &b.base) {
            Some(w) => out.with_warning(w),
            None => out,
        },
    )
}

fn bom_table(session: &mut Session, i: TableInput) -> CommandResult {
    let (doc, t) = table(
        session,
        i.doc.as_deref(),
        i.view,
        i.columns.as_deref(),
        i.sort.as_deref(),
        i.descending,
        i.renumber,
        i.separator.as_deref(),
    )?;
    let rows: Vec<Value> = t
        .lines
        .iter()
        .map(|l| {
            let cells: Map<String, Value> = t
                .columns
                .iter()
                .map(|(id, _)| (id.clone(), json!(cell(l, id, false))))
                .collect();
            json!({
                "item": l.item, "level": l.level, "quantity": l.quantity, "total": l.total,
                "kind": if l.assembly { "assembly" } else { "part" }, "bom_type": l.bom_type,
                "part_number": l.part_number, "description": l.description,
                "material": l.material, "unit_mass_g": l.unit_mass_g,
                "total_mass_g": l.unit_mass_g.map(|m| m * l.total as f64),
                "properties": l.properties, "path": l.path, "occurrences": l.occurrences,
                "cells": cells,
            })
        })
        .collect();
    let mut out = json!({
        "doc": doc,
        "view": t.view.name(),
        "columns": t.columns.iter().map(|(id, h)| json!({"id": id, "title": h})).collect::<Vec<_>>(),
        "rows": rows,
    });
    if i.csv {
        out["csv"] = json!(to_csv(&t.headings(), &t.rows(), t.sep));
    }
    warn_bare(session, &doc, Output::new(out))
}

fn bom_export(session: &mut Session, i: ExportInput) -> CommandResult {
    let mut p = session.resolve_path(&i.path, true)?;
    if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv")) {
        let mut t = p.into_os_string();
        t.push(".csv");
        p = t.into();
    }
    if p.exists() && !i.overwrite {
        return Err(
            CommandError::new("file_exists", format!("{} already exists.", p.display()))
                .with_hint("Choose another name, or set overwrite: true."),
        );
    }
    let (doc, t) = table(
        session,
        i.doc.as_deref(),
        i.view,
        i.columns.as_deref(),
        i.sort.as_deref(),
        i.descending,
        i.renumber,
        i.separator.as_deref(),
    )?;
    let text = if i.header {
        to_csv(&t.headings(), &t.rows(), t.sep)
    } else {
        to_csv(&[], &t.rows(), t.sep)
            .trim_start_matches("\r\n")
            .to_owned()
    };
    std::fs::write(&p, text.as_bytes())
        .map_err(|e| CommandError::new("file_error", format!("{}: {e}", p.display())))?;
    let out = Output::new(json!({
        "doc": doc, "path": p.display().to_string(), "view": t.view.name(),
        "rows": t.lines.len(), "columns": t.columns.len(), "bytes": text.len(),
    }));
    warn_bare(session, &doc, out)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TypeInput {
    doc: Option<String>,
    /// The components, by name or id.
    components: Vec<Ref>,
    /// normal, phantom (a sub-assembly that is not listed; what it places is), reference (in the
    /// model, not in the list) or purchased (listed whole; a sub-assembly is not opened).
    bom_type: String,
}

fn set_bom_type(session: &mut Session, i: TypeInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let Some(t) = BOM_TYPES.iter().find(|t| **t == i.bom_type) else {
        return Err(invalid(format!(
            "`{}` is not a type: give one of {}.",
            i.bom_type,
            BOM_TYPES.join(", ")
        )));
    };
    if i.components.is_empty() {
        return Err(invalid("Give at least one component."));
    }
    let mut asm = load(session, &doc)?;
    let mut names = Vec::new();
    for c in &i.components {
        let at = find_occurrence(&asm, c)?;
        let o = &mut asm.occurrences[at];
        if *t == "normal" {
            o.extra.remove("bom_type");
        } else {
            o.extra.insert("bom_type".into(), json!(t));
        }
        names.push(o.name.clone());
    }
    store(session, &doc, &asm)?;
    Ok(Output::new(
        json!({"doc": doc, "components": names, "bom_type": t}),
    ))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "assembly.bom_table", CommandKind::Read,
        "The bill of materials as a table: structured (level by level, items 1, 1.1, 1.1.1, the quantity in each parent and the total in the whole assembly), parts (each part once with its total) or top (only what the assembly places). Columns: item, level, quantity, total, kind, bom_type, part_number, description, material, unit_mass_g, total_mass_g and every property the parts have; sort by any of them, number the items again, and get it as CSV. Reference components are left out, phantom sub-assemblies are replaced by what they place, purchased ones are one line. Example: {\"view\": \"parts\", \"sort\": \"total\", \"descending\": true, \"csv\": true}",
        bom_table);
    r.add(MODULE, "assembly.bom_export", CommandKind::Session,
        "Write the bill of materials to a CSV file (the same table as assembly.bom_table: view, columns, sort, separator). Fields with the separator, a quote or a line break are quoted (RFC 4180). Example: {\"path\": \"bom.csv\", \"view\": \"structured\", \"separator\": \";\"}",
        bom_export);
    r.mark_writes_files("assembly.bom_export");
    r.add(MODULE, "assembly.set_bom_type", CommandKind::Write,
        "Say how components count in the bill of materials: normal, phantom (the sub-assembly is not listed, what it places is), reference (in the model, never in the list) or purchased (one line, a sub-assembly is not opened). Kept in the assembly's file. Example: {\"components\": [\"bracket:1\"], \"bom_type\": \"purchased\"}",
        set_bom_type);
}
