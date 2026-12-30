//! The catalogue's tables as data files: `crates/sf-standards/data`, compiled into the program
//! (`include_str!`), read once and kept for as long as the program runs.
//!
//! - `sources.toml`: every source the numbers come from (a standard, a regulation, a library, the
//!   program's own choice), with its licence and how it was used.
//! - `series.toml`: the series of nominal lengths the kinds choose from.
//! - one file per kind (`fasteners/iso4017.toml` …): what the kind is, its columns with their
//!   units, and one row per size. Every row names its sources, its licence and whether it was
//!   verified.
//!
//! [`parse`] reads the files and reports what is wrong with their shape; [`check`] holds them to
//! the data policy (docs/CATALOGUE-DATA.md): every row has a known source and a licence that is
//! allowed and is the licence of its first source, and a row that says it was verified says
//! against what. The tables of [`crate::fasteners`] and [`crate::parts`] are built from
//! [`data`], which refuses files that fail either.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

/// The licences a row or source may have. `facts`: dimensions re-keyed by the program's makers
/// from a standard or another document (facts, not a work; nothing of the document is copied).
/// The others are the SPDX ids of licences that may be shipped in an MIT tree.
pub const LICENCES: &[&str] = &[
    "facts",
    "MIT",
    "CC0-1.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "Apache-2.0",
    "CC-BY-4.0",
];

/// What a source can be.
pub const SOURCE_KINDS: &[&str] = &["standard", "regulation", "government", "library", "own"];

/// How a source was used. `formulas applied`: the program computes its numbers from the
/// formulas the document is known for (a gear from its basic rack, a spring from its rate); no
/// table and no text of it is copied.
pub const USES: &[&str] = &[
    "values re-keyed",
    "values copied",
    "cross-check only",
    "own choice",
    "formulas applied",
];

/// The units a column may be in.
pub const UNITS: &[&str] = &["mm"];

/// The fields of a row that are not values.
const ROW_FIELDS: &[&str] = &["size", "source", "licence", "verified", "checked", "note"];

/// The kind files, in the order the kinds are listed: (path under `data/`, text).
pub const FILES: &[(&str, &str)] = &[
    (
        "fasteners/iso4017.toml",
        include_str!("../data/fasteners/iso4017.toml"),
    ),
    (
        "fasteners/iso4014.toml",
        include_str!("../data/fasteners/iso4014.toml"),
    ),
    (
        "fasteners/din976-1.toml",
        include_str!("../data/fasteners/din976-1.toml"),
    ),
    (
        "fasteners/din938.toml",
        include_str!("../data/fasteners/din938.toml"),
    ),
    (
        "fasteners/din835.toml",
        include_str!("../data/fasteners/din835.toml"),
    ),
    (
        "fasteners/iso4762.toml",
        include_str!("../data/fasteners/iso4762.toml"),
    ),
    (
        "fasteners/iso10642.toml",
        include_str!("../data/fasteners/iso10642.toml"),
    ),
    (
        "fasteners/iso7380-1.toml",
        include_str!("../data/fasteners/iso7380-1.toml"),
    ),
    (
        "fasteners/iso1207.toml",
        include_str!("../data/fasteners/iso1207.toml"),
    ),
    (
        "fasteners/iso1580.toml",
        include_str!("../data/fasteners/iso1580.toml"),
    ),
    (
        "fasteners/iso4026.toml",
        include_str!("../data/fasteners/iso4026.toml"),
    ),
    (
        "fasteners/iso4029.toml",
        include_str!("../data/fasteners/iso4029.toml"),
    ),
    (
        "fasteners/iso4032.toml",
        include_str!("../data/fasteners/iso4032.toml"),
    ),
    (
        "fasteners/iso4033.toml",
        include_str!("../data/fasteners/iso4033.toml"),
    ),
    (
        "fasteners/iso4035.toml",
        include_str!("../data/fasteners/iso4035.toml"),
    ),
    (
        "fasteners/iso7040.toml",
        include_str!("../data/fasteners/iso7040.toml"),
    ),
    (
        "fasteners/en1661.toml",
        include_str!("../data/fasteners/en1661.toml"),
    ),
    (
        "fasteners/iso7089.toml",
        include_str!("../data/fasteners/iso7089.toml"),
    ),
    (
        "fasteners/iso7090.toml",
        include_str!("../data/fasteners/iso7090.toml"),
    ),
    (
        "fasteners/iso7091.toml",
        include_str!("../data/fasteners/iso7091.toml"),
    ),
    (
        "fasteners/iso7092.toml",
        include_str!("../data/fasteners/iso7092.toml"),
    ),
    (
        "fasteners/iso7093-1.toml",
        include_str!("../data/fasteners/iso7093-1.toml"),
    ),
    (
        "fasteners/iso7094.toml",
        include_str!("../data/fasteners/iso7094.toml"),
    ),
    (
        "fasteners/din127.toml",
        include_str!("../data/fasteners/din127.toml"),
    ),
    (
        "pins/iso2338.toml",
        include_str!("../data/pins/iso2338.toml"),
    ),
    (
        "pins/iso8734.toml",
        include_str!("../data/pins/iso8734.toml"),
    ),
    (
        "pins/iso2339.toml",
        include_str!("../data/pins/iso2339.toml"),
    ),
    (
        "pins/iso8752.toml",
        include_str!("../data/pins/iso8752.toml"),
    ),
    (
        "pins/iso13337.toml",
        include_str!("../data/pins/iso13337.toml"),
    ),
    (
        "bearings/iso15.toml",
        include_str!("../data/bearings/iso15.toml"),
    ),
    (
        "rings/din471.toml",
        include_str!("../data/rings/din471.toml"),
    ),
    (
        "rings/din472.toml",
        include_str!("../data/rings/din472.toml"),
    ),
    (
        "keys/din6885.toml",
        include_str!("../data/keys/din6885.toml"),
    ),
    (
        "seals/iso3601.toml",
        include_str!("../data/seals/iso3601.toml"),
    ),
    (
        "profiles/rhs.toml",
        include_str!("../data/profiles/rhs.toml"),
    ),
    (
        "profiles/chs.toml",
        include_str!("../data/profiles/chs.toml"),
    ),
    (
        "profiles/en10056.toml",
        include_str!("../data/profiles/en10056.toml"),
    ),
    (
        "profiles/en10058.toml",
        include_str!("../data/profiles/en10058.toml"),
    ),
    (
        "profiles/ipe.toml",
        include_str!("../data/profiles/ipe.toml"),
    ),
    (
        "profiles/upn.toml",
        include_str!("../data/profiles/upn.toml"),
    ),
    (
        "profiles/hea.toml",
        include_str!("../data/profiles/hea.toml"),
    ),
    (
        "profiles/heb.toml",
        include_str!("../data/profiles/heb.toml"),
    ),
    (
        "profiles/en10056_rolled.toml",
        include_str!("../data/profiles/en10056_rolled.toml"),
    ),
    (
        "profiles/en10060.toml",
        include_str!("../data/profiles/en10060.toml"),
    ),
    (
        "profiles/en10059.toml",
        include_str!("../data/profiles/en10059.toml"),
    ),
    (
        "bearings/iso15_nu.toml",
        include_str!("../data/bearings/iso15_nu.toml"),
    ),
    (
        "bearings/iso355.toml",
        include_str!("../data/bearings/iso355.toml"),
    ),
    (
        "seals/iso6194.toml",
        include_str!("../data/seals/iso6194.toml"),
    ),
    (
        "seals/iso3601_metric.toml",
        include_str!("../data/seals/iso3601_metric.toml"),
    ),
];

/// The sources registry.
pub const SOURCES_FILE: &str = include_str!("../data/sources.toml");

/// The series of nominal lengths.
pub const SERIES_FILE: &str = include_str!("../data/series.toml");

/// The generator kinds (gears, springs, sprockets): parts made from parameters and formulas,
/// not from a table of sizes.
pub const GENERATORS_FILE: &str = include_str!("../data/generators.toml");

/// The units a parameter of a generator may be in (`""` for a plain number such as a count or a
/// coefficient).
pub const PARAM_UNITS: &[&str] = &["mm", "deg", "", "MPa", "N"];

/// What a parameter of a generator is: a number, a whole number, or one of some words.
pub const PARAM_KINDS: &[&str] = &["number", "whole", "choice"];

/// The value of a parameter: a number, or one of the words of a choice.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum ParamValue {
    Number(f64),
    Word(String),
}

impl ParamValue {
    pub fn number(&self) -> Option<f64> {
        match self {
            ParamValue::Number(x) => Some(*x),
            ParamValue::Word(_) => None,
        }
    }

    pub fn word(&self) -> Option<&str> {
        match self {
            ParamValue::Word(w) => Some(w),
            ParamValue::Number(_) => None,
        }
    }
}

/// One parameter of a generator kind.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Param {
    pub name: String,
    /// One of [`PARAM_UNITS`].
    pub unit: String,
    /// One of [`PARAM_KINDS`].
    pub kind: String,
    pub default: ParamValue,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// The words of a choice.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
    /// What it is, in one line.
    pub what: String,
}

/// A generator kind: a part made from parameters by the formulas of its standard.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Generator {
    pub id: String,
    pub name: String,
    /// The standard whose formulas it applies, as it is cited (`ISO 53`).
    pub standard: String,
    pub group: String,
    /// Other words it is looked up by (trade names are only ever here, never in a name).
    pub aliases: Vec<String>,
    pub params: Vec<Param>,
    pub provenance: Provenance,
}

impl Generator {
    pub fn param(&self, name: &str) -> Option<&Param> {
        self.params.iter().find(|p| p.name == name)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGenerators {
    generator: Vec<RawGenerator>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGenerator {
    id: String,
    name: String,
    standard: String,
    group: String,
    #[serde(default)]
    aliases: Vec<String>,
    params: Vec<Param>,
    #[serde(default)]
    source: Vec<String>,
    #[serde(default)]
    licence: String,
    #[serde(default)]
    verified: String,
    #[serde(default)]
    checked: String,
    #[serde(default)]
    note: String,
}

/// Read the generator kinds and hold them to the shape and the data policy (the same rules of
/// provenance as a row, against the sources of `data`): a known source, an allowed licence that is
/// that of the first source, a parameter with a known unit and kind whose default is inside its
/// limits (or one of its words). The kinds that could be read, and what is wrong.
pub fn parse_generators(text: &str, data: &Data) -> (Vec<Generator>, Vec<String>) {
    let mut problems = Vec::new();
    let raw: RawGenerators = match toml::from_str(text) {
        Ok(r) => r,
        Err(e) => return (Vec::new(), vec![format!("generators.toml: {e}")]),
    };
    let mut out: Vec<Generator> = Vec::new();
    for g in raw.generator {
        let at = format!("generators.toml, {}", g.id);
        if out.iter().any(|o| o.id == g.id) || data.table(&g.id).is_some() {
            problems.push(format!("{at}: the kind is there twice"));
        }
        if g.name.trim().is_empty() || g.standard.trim().is_empty() || g.group.trim().is_empty() {
            problems.push(format!("{at}: needs a name, a standard and a group"));
        }
        if g.params.is_empty() {
            problems.push(format!("{at}: no parameters"));
        }
        for (i, p) in g.params.iter().enumerate() {
            let at = format!("{at}, parameter {}", p.name);
            if p.name.is_empty()
                || !p
                    .name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
            {
                problems.push(format!("{at}: a name is lower-case letters, digits and _"));
            }
            if g.params[..i].iter().any(|o| o.name == p.name) {
                problems.push(format!("{at}: there twice"));
            }
            if !PARAM_UNITS.contains(&p.unit.as_str()) {
                problems.push(format!(
                    "{at}: unit `{}` is not one of {PARAM_UNITS:?}",
                    p.unit
                ));
            }
            if p.what.trim().is_empty() {
                problems.push(format!("{at}: says not what it is"));
            }
            match p.kind.as_str() {
                "choice" => match p.default.word() {
                    Some(w) if p.choices.iter().any(|c| c == w) => {}
                    _ => problems.push(format!("{at}: the default is not one of its choices")),
                },
                "number" | "whole" => match p.default.number() {
                    Some(x) => {
                        if !p.choices.is_empty() {
                            problems.push(format!("{at}: a number has no choices"));
                        }
                        if p.min.is_none() || p.max.is_none() {
                            problems.push(format!("{at}: a number needs `min` and `max`"));
                        }
                        let (lo, hi) = (p.min.unwrap_or(x), p.max.unwrap_or(x));
                        if !(lo <= x && x <= hi) {
                            problems.push(format!("{at}: the default {x} is not in {lo} to {hi}"));
                        }
                        if p.kind == "whole" && (x.fract() != 0.0 || lo.fract() != 0.0) {
                            problems.push(format!("{at}: a whole number with a fraction"));
                        }
                    }
                    None => problems.push(format!("{at}: the default is not a number")),
                },
                other => problems.push(format!(
                    "{at}: kind `{other}` is not one of {PARAM_KINDS:?}"
                )),
            }
        }
        let provenance = Provenance {
            source: g.source,
            licence: g.licence,
            verified: g.verified,
            checked: g.checked,
            note: g.note,
        };
        check_provenance(data, &at, &provenance, &mut problems);
        if let Some(first) = provenance.source.first().and_then(|id| data.source(id))
            && first.usage == "cross-check only"
        {
            problems.push(format!(
                "{at}: its first source `{}` is for cross-checking only",
                first.id
            ));
        }
        out.push(Generator {
            id: g.id,
            name: g.name,
            standard: g.standard,
            group: g.group,
            aliases: g.aliases,
            params: g.params,
            provenance,
        });
    }
    (out, problems)
}

/// The generator kinds compiled into the program, read once and held to the policy like the
/// tables (a file that fails stops the program with the list of what is wrong).
pub fn generators() -> &'static [Generator] {
    static GENERATORS: OnceLock<Vec<Generator>> = OnceLock::new();
    GENERATORS.get_or_init(|| {
        let (g, problems) = parse_generators(GENERATORS_FILE, data());
        if !problems.is_empty() {
            panic!(
                "the catalogue's generators.toml is wrong:\n{}",
                problems.join("\n")
            );
        }
        g
    })
}

/// The generator kind with this id.
pub fn generator(id: &str) -> Option<&'static Generator> {
    generators().iter().find(|g| g.id == id)
}

/// The mechanical property classes of bolts, screws and studs of carbon and alloy steel
/// (ISO 898-1): what the strength numbers of a class are, re-keyed as facts.
pub const CLASSES_FILE: &str = include_str!("../data/property_classes.toml");

/// One property class of ISO 898-1 for a range of thread diameters (`d_from` < d <= `d_to`): a
/// class whose numbers change with the size (8.8 above M16) has a row for each range. Stresses
/// in MPa (N/mm2).
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PropertyClass {
    /// As it is marked on the head: `8.8`.
    pub class: String,
    /// The range of thread diameters the row is for, in mm: above `d_from`, up to `d_to`.
    pub d_from: f64,
    pub d_to: f64,
    /// The nominal tensile strength (the first number of the class times 100).
    pub rm_nominal: f64,
    /// The least tensile strength.
    pub rm_min: f64,
    /// The least lower yield strength, or the least 0.2 % proof strength of a class without a
    /// marked yield point.
    pub yield_min: f64,
    /// The stress under the proof load: a bolt must carry it without lasting stretch.
    pub proof_stress: f64,
}

/// The property classes and where their numbers come from.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Classes {
    pub rows: Vec<PropertyClass>,
    pub provenance: Provenance,
}

impl Classes {
    /// The row of a class for a thread diameter, or `None` when the class has no row that covers
    /// it (ISO 898-1 stops at M39).
    pub fn find(&self, class: &str, d: f64) -> Option<&PropertyClass> {
        self.rows
            .iter()
            .find(|r| r.class == class && d > r.d_from + 1e-9 && d <= r.d_to + 1e-9)
    }

    /// The classes there are, each once, in the order of the file.
    pub fn names(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for r in &self.rows {
            if !out.contains(&r.class.as_str()) {
                out.push(&r.class);
            }
        }
        out
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawClasses {
    source: Vec<String>,
    licence: String,
    verified: String,
    #[serde(default)]
    checked: String,
    #[serde(default)]
    note: String,
    classes: Vec<PropertyClass>,
}

/// Read the property classes and hold them to the shape and the policy: the provenance of a row,
/// numbers that make sense (the least tensile strength above the yield, the proof stress under
/// the yield, ranges that rise and do not overlap), and every class a kind names in `data` must be
/// there. The classes that could be read, and what is wrong.
pub fn parse_classes(text: &str, data: &Data) -> (Classes, Vec<String>) {
    let mut problems = Vec::new();
    let raw: RawClasses = match toml::from_str(text) {
        Ok(r) => r,
        Err(e) => {
            return (
                Classes::default(),
                vec![format!("property_classes.toml: {e}")],
            );
        }
    };
    let provenance = Provenance {
        source: raw.source,
        licence: raw.licence,
        verified: raw.verified,
        checked: raw.checked,
        note: raw.note,
    };
    check_provenance(data, "property_classes.toml", &provenance, &mut problems);
    for (i, r) in raw.classes.iter().enumerate() {
        let at = format!("property_classes.toml, {} up to {}", r.class, r.d_to);
        if !(r.d_from < r.d_to && r.d_from >= 0.0) {
            problems.push(format!("{at}: the range of diameters is empty"));
        }
        if !(r.yield_min < r.rm_min && r.proof_stress < r.yield_min && r.proof_stress > 0.0) {
            problems.push(format!(
                "{at}: proof stress, yield and tensile strength must rise in that order"
            ));
        }
        if raw.classes[..i]
            .iter()
            .any(|o| o.class == r.class && o.d_from < r.d_to && r.d_from < o.d_to)
        {
            problems.push(format!("{at}: overlaps another row of the class"));
        }
    }
    let classes = Classes {
        rows: raw.classes,
        provenance,
    };
    for t in &data.tables {
        for c in &t.property_classes {
            if !classes.rows.iter().any(|r| r.class == *c) {
                problems.push(format!(
                    "{}: property class `{c}` is not in property_classes.toml",
                    t.file
                ));
            }
        }
    }
    (classes, problems)
}

/// The property classes compiled into the program, read once and held to the policy like the
/// tables.
pub fn classes() -> &'static Classes {
    static CLASSES: OnceLock<Classes> = OnceLock::new();
    CLASSES.get_or_init(|| {
        let (c, problems) = parse_classes(CLASSES_FILE, data());
        if !problems.is_empty() {
            panic!(
                "the catalogue's property_classes.toml is wrong:\n{}",
                problems.join("\n")
            );
        }
        c
    })
}

/// How far a row was checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Verified {
    /// Typed from a source and not compared with anything since.
    Unverified,
    /// Compared with a second, independent source (named in `source`).
    CrossChecked,
    /// Compared by a person with the document itself (`checked` says which edition, and when).
    HumanChecked,
}

impl Verified {
    /// What a data file writes.
    pub fn as_str(self) -> &'static str {
        match self {
            Verified::Unverified => "unverified",
            Verified::CrossChecked => "cross-checked",
            Verified::HumanChecked => "human-checked",
        }
    }

    /// The flag a data file writes, or `None` for a word that is not one.
    pub fn parse(word: &str) -> Option<Verified> {
        [
            Verified::Unverified,
            Verified::CrossChecked,
            Verified::HumanChecked,
        ]
        .into_iter()
        .find(|v| v.as_str() == word)
    }

    /// The flag in words a person reads.
    pub fn words(self) -> &'static str {
        match self {
            Verified::Unverified => "unverified: not yet checked against the standard by a person",
            Verified::CrossChecked => "cross-checked against a second source",
            Verified::HumanChecked => "checked against the standard by a person",
        }
    }
}

/// One entry of `sources.toml`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub id: String,
    /// `standard`, `regulation`, `government`, `library` or `own`.
    pub kind: String,
    /// How it is cited: `ISO 4017`.
    pub cites: String,
    /// What it is about, in the program's own words.
    pub title: String,
    /// The edition the values were checked against, or empty when not known.
    #[serde(default)]
    pub edition: String,
    /// One of [`LICENCES`].
    pub licence: String,
    /// One of [`USES`].
    #[serde(rename = "use")]
    pub usage: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub note: String,
}

/// Where a row or a series comes from.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Provenance {
    /// The ids of its sources in `sources.toml`; the first is where it was typed from.
    pub source: Vec<String>,
    /// One of [`LICENCES`]: the licence of the first source.
    pub licence: String,
    /// `unverified`, `cross-checked` or `human-checked` (see [`Verified`]).
    pub verified: String,
    /// For a verified row: against what, by whom and when. Empty for an unverified one.
    pub checked: String,
    pub note: String,
}

impl Provenance {
    /// The flag; a word that is not one counts as unverified (and [`check`] refuses it).
    pub fn status(&self) -> Verified {
        Verified::parse(&self.verified).unwrap_or(Verified::Unverified)
    }
}

/// A column of a kind's table.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    pub name: String,
    pub unit: String,
    pub what: String,
}

/// One row of a table: one size.
#[derive(Debug, Clone, PartialEq)]
pub struct TableRow {
    pub size: String,
    /// The values in the order of the columns.
    pub values: Vec<(String, f64)>,
    pub provenance: Provenance,
}

impl TableRow {
    /// A value by its column's name (case sensitive).
    pub fn get(&self, name: &str) -> Option<f64> {
        self.values.iter().find(|v| v.0 == name).map(|v| v.1)
    }
}

/// The table of one kind.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    /// The file it was read from, under `data/`.
    pub file: String,
    pub id: String,
    pub name: String,
    pub standard: String,
    pub group: String,
    /// `none`, `series` or `free`.
    pub lengths: String,
    /// The series the lengths are taken from (`bolt_lengths` …), for `series` and `free`.
    pub length_series: Option<String>,
    /// Other words the kind is looked up by: an older or national number with the same sizes
    /// (`DIN 125`), a common name, or a trade name (trade names are only ever here, never in a
    /// name).
    pub aliases: Vec<String>,
    /// The property classes of ISO 898-1 the kind is commonly made in (`8.8`, `10.9`), each one of
    /// [`classes`]; empty for a kind the classes do not apply to (nuts, washers, pins).
    pub property_classes: Vec<String>,
    pub columns: Vec<Column>,
    pub rows: Vec<TableRow>,
}

/// A series of nominal lengths.
#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    pub id: String,
    pub unit: String,
    pub what: String,
    pub values: Vec<f64>,
    pub provenance: Provenance,
}

/// Everything in the data files.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Data {
    pub sources: Vec<Source>,
    pub series: Vec<Series>,
    pub tables: Vec<Table>,
}

impl Data {
    pub fn source(&self, id: &str) -> Option<&Source> {
        self.sources.iter().find(|s| s.id == id)
    }

    pub fn series(&self, id: &str) -> Option<&Series> {
        self.series.iter().find(|s| s.id == id)
    }

    pub fn table(&self, id: &str) -> Option<&Table> {
        self.tables.iter().find(|t| t.id == id)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSources {
    source: Vec<Source>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSeriesFile {
    series: Vec<RawSeries>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSeries {
    id: String,
    unit: String,
    what: String,
    values: Vec<f64>,
    #[serde(default)]
    source: Vec<String>,
    #[serde(default)]
    licence: String,
    #[serde(default)]
    verified: String,
    #[serde(default)]
    checked: String,
    #[serde(default)]
    note: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawKind {
    id: String,
    name: String,
    standard: String,
    group: String,
    lengths: String,
    length_series: Option<String>,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    property_classes: Vec<String>,
    columns: Vec<Column>,
    rows: Vec<toml::Table>,
}

fn text_of(row: &toml::Table, key: &str) -> Option<String> {
    row.get(key).and_then(|v| v.as_str()).map(str::to_owned)
}

/// The provenance fields of a row. A field that is missing is left empty, for [`check`] to name;
/// one of the wrong type is a problem of shape.
fn provenance_of(row: &toml::Table, at: &str, problems: &mut Vec<String>) -> Provenance {
    let mut p = Provenance::default();
    match row.get("source") {
        None => {}
        Some(toml::Value::Array(a)) => {
            for v in a {
                match v.as_str() {
                    Some(s) => p.source.push(s.to_owned()),
                    None => problems.push(format!("{at}: `source` holds something not a text")),
                }
            }
        }
        Some(_) => problems.push(format!("{at}: `source` is not a list of source ids")),
    }
    for (key, slot) in [
        ("licence", &mut p.licence),
        ("verified", &mut p.verified),
        ("checked", &mut p.checked),
        ("note", &mut p.note),
    ] {
        match row.get(key) {
            None => {}
            Some(v) => match v.as_str() {
                Some(s) => *slot = s.to_owned(),
                None => problems.push(format!("{at}: `{key}` is not a text")),
            },
        }
    }
    p
}

fn number(v: &toml::Value) -> Option<f64> {
    match v {
        toml::Value::Float(f) => Some(*f),
        toml::Value::Integer(i) => Some(*i as f64),
        _ => None,
    }
}

fn kind_of(path: &str, text: &str, problems: &mut Vec<String>) -> Option<Table> {
    let raw: RawKind = match toml::from_str(text) {
        Ok(r) => r,
        Err(e) => {
            problems.push(format!("{path}: {e}"));
            return None;
        }
    };
    if !matches!(raw.lengths.as_str(), "none" | "series" | "free") {
        problems.push(format!(
            "{path}: `lengths` is `{}`, not none, series or free",
            raw.lengths
        ));
    }
    if (raw.lengths == "none") != raw.length_series.is_none() {
        problems.push(format!(
            "{path}: a kind made in lengths names its `length_series`, and only such a kind"
        ));
    }
    if raw.columns.is_empty() {
        problems.push(format!("{path}: no columns"));
    }
    for (i, c) in raw.columns.iter().enumerate() {
        if !UNITS.contains(&c.unit.as_str()) {
            problems.push(format!(
                "{path}: column `{}` is in `{}`, not one of {UNITS:?}",
                c.name, c.unit
            ));
        }
        if c.name.is_empty() || ROW_FIELDS.contains(&c.name.as_str()) {
            problems.push(format!("{path}: a column may not be called `{}`", c.name));
        }
        if raw.columns[..i].iter().any(|o| o.name == c.name) {
            problems.push(format!("{path}: column `{}` is there twice", c.name));
        }
    }
    let mut rows = Vec::new();
    for (i, row) in raw.rows.iter().enumerate() {
        let Some(size) = text_of(row, "size").filter(|s| !s.trim().is_empty()) else {
            problems.push(format!("{path}: row {} has no `size`", i + 1));
            continue;
        };
        let at = format!("{path}, size {size}");
        if rows.iter().any(|r: &TableRow| r.size == size) {
            problems.push(format!("{at}: the size is there twice"));
        }
        for key in row.keys() {
            if !ROW_FIELDS.contains(&key.as_str()) && !raw.columns.iter().any(|c| c.name == *key) {
                problems.push(format!("{at}: `{key}` is not a column of the table"));
            }
        }
        let mut values = Vec::new();
        for c in &raw.columns {
            match row.get(&c.name).map(number) {
                Some(Some(x)) if x.is_finite() => values.push((c.name.clone(), x)),
                Some(_) => problems.push(format!("{at}: `{}` is not a number", c.name)),
                None => problems.push(format!("{at}: no value for `{}`", c.name)),
            }
        }
        let provenance = provenance_of(row, &at, problems);
        rows.push(TableRow {
            size,
            values,
            provenance,
        });
    }
    if rows.is_empty() {
        problems.push(format!("{path}: no rows"));
    }
    for (i, a) in raw.aliases.iter().enumerate() {
        if a.trim().is_empty() || raw.aliases[..i].contains(a) {
            problems.push(format!("{path}: alias `{a}` is empty or there twice"));
        }
    }
    Some(Table {
        file: path.to_owned(),
        id: raw.id,
        name: raw.name,
        standard: raw.standard,
        group: raw.group,
        lengths: raw.lengths,
        length_series: raw.length_series,
        aliases: raw.aliases,
        property_classes: raw.property_classes,
        columns: raw.columns,
        rows,
    })
}

/// Read the data files: the sources, the series and the kinds (path, text). What is wrong with
/// their shape (a file that does not read, a row without a size or with a value that is not a
/// number, a column with no unit, a series that is not there) is in the list; the data is what
/// could be read.
pub fn parse(sources: &str, series: &str, files: &[(&str, &str)]) -> (Data, Vec<String>) {
    let mut problems = Vec::new();
    let mut data = Data::default();
    match toml::from_str::<RawSources>(sources) {
        Ok(s) => data.sources = s.source,
        Err(e) => problems.push(format!("sources.toml: {e}")),
    }
    for (i, s) in data.sources.iter().enumerate() {
        if data.sources[..i].iter().any(|o| o.id == s.id) {
            problems.push(format!("sources.toml: `{}` is there twice", s.id));
        }
    }
    match toml::from_str::<RawSeriesFile>(series) {
        Ok(s) => {
            for r in s.series {
                if !UNITS.contains(&r.unit.as_str()) {
                    problems.push(format!("series.toml, {}: unit `{}`", r.id, r.unit));
                }
                if r.values.is_empty() || r.values.windows(2).any(|w| w[0] >= w[1]) {
                    problems.push(format!(
                        "series.toml, {}: the values must rise and not be empty",
                        r.id
                    ));
                }
                data.series.push(Series {
                    id: r.id,
                    unit: r.unit,
                    what: r.what,
                    values: r.values,
                    provenance: Provenance {
                        source: r.source,
                        licence: r.licence,
                        verified: r.verified,
                        checked: r.checked,
                        note: r.note,
                    },
                });
            }
        }
        Err(e) => problems.push(format!("series.toml: {e}")),
    }
    for (path, text) in files {
        if let Some(t) = kind_of(path, text, &mut problems) {
            if data.tables.iter().any(|o| o.id == t.id) {
                problems.push(format!("{path}: the kind `{}` is there twice", t.id));
            }
            if let Some(s) = &t.length_series
                && data.series(s).is_none()
            {
                problems.push(format!("{path}: there is no series `{s}`"));
            }
            data.tables.push(t);
        }
    }
    (data, problems)
}

/// What is wrong with one provenance under the data policy.
fn check_provenance(data: &Data, at: &str, p: &Provenance, problems: &mut Vec<String>) {
    if p.source.is_empty() {
        problems.push(format!("{at}: no source"));
    }
    for id in &p.source {
        if data.source(id).is_none() {
            problems.push(format!("{at}: source `{id}` is not in sources.toml"));
        }
    }
    if p.licence.is_empty() {
        problems.push(format!("{at}: no licence"));
    } else if !LICENCES.contains(&p.licence.as_str()) {
        problems.push(format!(
            "{at}: licence `{}` is not one that may be shipped ({})",
            p.licence,
            LICENCES.join(", ")
        ));
    } else if let Some(first) = p.source.first().and_then(|id| data.source(id))
        && first.licence != p.licence
    {
        problems.push(format!(
            "{at}: licence `{}` is not that of its source `{}` ({})",
            p.licence, first.id, first.licence
        ));
    }
    match Verified::parse(&p.verified) {
        None => problems.push(format!(
            "{at}: verified is `{}`, not unverified, cross-checked or human-checked",
            p.verified
        )),
        Some(Verified::Unverified) => {
            if !p.checked.trim().is_empty() {
                problems.push(format!(
                    "{at}: says what it was checked against but is unverified"
                ));
            }
        }
        Some(v) => {
            if p.checked.trim().is_empty() {
                problems.push(format!(
                    "{at}: says {} without a note of what it was checked against",
                    v.as_str()
                ));
            }
            if v == Verified::CrossChecked && p.source.len() < 2 {
                problems.push(format!(
                    "{at}: cross-checked, but names only one source (the second is the check)"
                ));
            }
        }
    }
}

/// What the data breaks of the data policy (docs/CATALOGUE-DATA.md): sources whose licence or
/// use is not allowed, and rows or series without a known source, with a licence that is not
/// allowed or not that of their first source, or verified without a note of the check.
pub fn check(data: &Data) -> Vec<String> {
    let mut problems = Vec::new();
    for s in &data.sources {
        let at = format!("sources.toml, {}", s.id);
        if s.id.trim().is_empty() || s.cites.trim().is_empty() || s.title.trim().is_empty() {
            problems.push(format!("{at}: needs an id, what it cites and a title"));
        }
        if !SOURCE_KINDS.contains(&s.kind.as_str()) {
            problems.push(format!(
                "{at}: kind `{}` is not one of {SOURCE_KINDS:?}",
                s.kind
            ));
        }
        if !LICENCES.contains(&s.licence.as_str()) {
            problems.push(format!(
                "{at}: licence `{}` is not one that may be shipped ({})",
                s.licence,
                LICENCES.join(", ")
            ));
        }
        if !USES.contains(&s.usage.as_str()) {
            problems.push(format!("{at}: use `{}` is not one of {USES:?}", s.usage));
        }
        if s.licence == "facts" && s.usage == "values copied" {
            problems.push(format!(
                "{at}: values are re-keyed from a document, never copied from it"
            ));
        }
    }
    for s in &data.series {
        check_provenance(
            data,
            &format!("series.toml, {}", s.id),
            &s.provenance,
            &mut problems,
        );
    }
    for t in &data.tables {
        for r in &t.rows {
            check_provenance(
                data,
                &format!("{}, size {}", t.file, r.size),
                &r.provenance,
                &mut problems,
            );
            // a row is not typed from a source that was only used to check it
            if let Some(first) = r.provenance.source.first().and_then(|id| data.source(id))
                && first.usage == "cross-check only"
            {
                problems.push(format!(
                    "{}, size {}: its first source `{}` is for cross-checking only",
                    t.file, r.size, first.id
                ));
            }
        }
    }
    problems
}

/// Read data files and hold them to the policy: the data, or everything wrong with it (its shape
/// and the policy both).
pub fn load(sources: &str, series: &str, files: &[(&str, &str)]) -> Result<Data, Vec<String>> {
    let (data, mut problems) = parse(sources, series, files);
    problems.extend(check(&data));
    if problems.is_empty() {
        Ok(data)
    } else {
        Err(problems)
    }
}

/// The data files compiled into the program, read once. They are checked by the tests; a file
/// that fails [`parse`] or [`check`] stops the program with the list of what is wrong rather than
/// show numbers of unknown origin.
pub fn data() -> &'static Data {
    static DATA: OnceLock<Data> = OnceLock::new();
    DATA.get_or_init(|| {
        load(SOURCES_FILE, SERIES_FILE, FILES).unwrap_or_else(|problems| {
            panic!(
                "the catalogue's data files are wrong:\n{}",
                problems.join("\n")
            )
        })
    })
}

/// Every source of the registry.
pub fn sources() -> &'static [Source] {
    &data().sources
}

/// The source with this id.
pub fn source(id: &str) -> Option<&'static Source> {
    data().source(id)
}

/// The table of a kind, by its id (`iso4017`).
pub fn table(id: &str) -> Option<&'static Table> {
    data().table(id)
}

/// A series of lengths, by its id (`bolt_lengths`).
pub fn series(id: &str) -> Option<&'static Series> {
    data().series(id)
}

/// Where a row comes from in a few words: `ISO 4017 (values re-keyed)`, or for several sources
/// `ISO 4017 (values re-keyed), cross-checked with …`.
pub fn summary(p: &Provenance) -> String {
    let mut parts = Vec::new();
    for (i, id) in p.source.iter().enumerate() {
        let Some(s) = source(id) else {
            parts.push(id.clone());
            continue;
        };
        if i == 0 {
            parts.push(format!("{} ({})", s.cites, s.usage));
        } else {
            parts.push(format!("cross-checked with {}", s.cites));
        }
    }
    parts.join(", ")
}
