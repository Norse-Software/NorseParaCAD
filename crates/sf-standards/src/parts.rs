//! Standard parts other than threaded fasteners: pins (parallel, taper and slotted spring pins),
//! ball bearings, retaining rings, parallel keys, O-rings and structural profiles, as the tables of
//! their standards give them.
//!
//! The tables are data files (`crates/sf-standards/data/pins`, `bearings`, `rings`, `keys`,
//! `seals`, `profiles`, read by [`crate::data`]), each row with the standard it is typed from, its
//! licence and whether it was verified; what each table leaves out is said at the top of its file.
//! A size is written as the standard or the trade writes it: `6` (a pin's diameter), `6204` (a
//! bearing), `8x7` (a key), `9.25x1.78` (an O-ring), `40x40x4` (an angle), `100` (an IPE beam).
//! Only rows that were certain are here; a person compares every row with the documents before a
//! release (see docs/KNOWN-LIMITS.md).
//!
//! Profiles: the kinds `hea`, `heb`, `angle_rolled` and `ipe`, and the square and rectangular
//! hollow sections `rhs`, are made with their radii (the root radius of a beam, the root and toe
//! radii of an angle, the outer and inner corner radii of a hollow section, see sf-catalog). The
//! older kinds `en10056` (angle) and `upn` (channel) have sharp corners, so their area is a little
//! off that of the tables (the root radii add). A UPN channel's flanges are tapered (8 %) in the
//! standard; here they are parallel, as thick as the standard's t (measured half way along the
//! flange), which keeps the area close.

use std::sync::OnceLock;

use serde::Serialize;

use crate::data::{self, Provenance, Table};

/// A taper pin's diameter grows by 1 in this length (ISO 2339: 1:50).
pub const TAPER: f64 = 50.0;

/// How a kind of part is made in lengths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Lengths {
    /// One size only (a bearing, a ring, an O-ring).
    None,
    /// Only the nominal lengths of the standard's series (pins, keys).
    Series,
    /// Cut to any length (profiles); the lengths listed are only suggestions.
    Free,
}

/// A kind of standard part that is not a threaded fastener.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PartKind {
    /// What a command calls it: `iso2338`.
    pub id: &'static str,
    /// What a person calls it: `Parallel pin, unhardened`.
    pub name: &'static str,
    /// The standard: `ISO 2338`.
    pub standard: &'static str,
    /// `Pins`, `Bearings`, `Rings`, `Keys`, `Seals` or `Profiles`.
    pub group: &'static str,
    /// Whether and how it is made in lengths.
    pub lengths: Lengths,
}

/// The groups of these parts, in the order they are listed.
pub const GROUPS: [&str; 6] = ["Pins", "Bearings", "Rings", "Keys", "Seals", "Profiles"];

/// The longest a profile is cut (a common stock length is 6 or 12 m).
pub const MAX_FREE_LENGTH: f64 = 12000.0;

/// The tables of these parts, in the order of the data files.
fn tables() -> impl Iterator<Item = &'static Table> {
    data::data()
        .tables
        .iter()
        .filter(|t| GROUPS.contains(&t.group.as_str()))
}

fn lengths_of(t: &Table) -> Lengths {
    match t.lengths.as_str() {
        "series" => Lengths::Series,
        "free" => Lengths::Free,
        _ => Lengths::None,
    }
}

fn all() -> &'static [PartKind] {
    static KINDS: OnceLock<Vec<PartKind>> = OnceLock::new();
    KINDS.get_or_init(|| {
        tables()
            .map(|t| PartKind {
                id: &t.id,
                name: &t.name,
                standard: &t.standard,
                group: &t.group,
                lengths: lengths_of(t),
            })
            .collect()
    })
}

fn key(s: &str) -> String {
    s.to_lowercase().replace([' ', '-', '_'], "")
}

/// Every kind there are tables for.
pub fn kinds() -> &'static [PartKind] {
    all()
}

/// The kind called this: its id (`iso2338`) or its standard (`ISO 2338`, `iso 2338`). Two kinds
/// share EN 10219-2 (square and round hollow sections): the standard finds the first.
pub fn kind(name: &str) -> Option<&'static PartKind> {
    let want = key(name);
    if want.is_empty() {
        return None;
    }
    all()
        .iter()
        .find(|k| key(k.id) == want || key(k.standard) == want)
}

/// One row of a table: the size as written, and its values by name.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    /// The size: `6204`, `8x7`, `40x40x4`.
    pub size: &'static str,
    /// The values of the row, in the order of the table, in millimetres.
    pub values: Vec<(&'static str, f64)>,
}

impl Row {
    /// A value by name (`d`, `D`, `B` …). Names are case sensitive: a bearing's `d` is its bore
    /// and `D` its outside.
    pub fn get(&self, name: &str) -> Option<f64> {
        self.values.iter().find(|v| v.0 == name).map(|v| v.1)
    }
}

/// Every row of a kind, smallest first. Empty for a kind that is not here.
pub fn rows(kind: &str) -> Vec<Row> {
    let Some(t) = self::kind(kind).and_then(|k| data::table(k.id)) else {
        return Vec::new();
    };
    t.rows
        .iter()
        .map(|r| Row {
            size: &r.size,
            values: r.values.iter().map(|(n, x)| (n.as_str(), *x)).collect(),
        })
        .collect()
}

/// Where the row of this kind and size comes from: its sources, licence and verified flag.
pub fn provenance(kind: &str, size: &str) -> Option<&'static Provenance> {
    let want = key(size);
    let t = self::kind(kind).and_then(|k| data::table(k.id))?;
    t.rows
        .iter()
        .find(|r| key(&r.size) == want)
        .map(|r| &r.provenance)
}

/// The sizes of a kind, smallest first.
pub fn sizes(kind: &str) -> Vec<String> {
    rows(kind).into_iter().map(|r| r.size.to_owned()).collect()
}

/// The row of a size (`6204`, `8X7`, ` 40 x 40 x 4 `: case and spaces do not matter), or `None`.
pub fn dimensions(kind: &str, size: &str) -> Option<Row> {
    let want = key(size);
    rows(kind).into_iter().find(|r| key(r.size) == want)
}

/// The nominal lengths of a pin or key of this size (from the standard's series and the range of
/// the size), or the suggested lengths of a profile. Empty for parts without a length and for a
/// size the kind does not have.
pub fn lengths(kind: &str, size: &str) -> Vec<f64> {
    let (Some(k), Some(row)) = (self::kind(kind), dimensions(kind, size)) else {
        return Vec::new();
    };
    let Some(series) = data::table(k.id)
        .and_then(|t| t.length_series.as_deref())
        .and_then(data::series)
    else {
        return Vec::new();
    };
    match k.lengths {
        Lengths::None => Vec::new(),
        Lengths::Free => series.values.clone(),
        Lengths::Series => match (row.get("l_min"), row.get("l_max")) {
            (Some(lo), Some(hi)) => between(&series.values, lo, hi),
            _ => Vec::new(),
        },
    }
}

/// Other words a kind is looked up by (`dowel pin`, `circlip`); empty for an unknown kind.
pub fn aliases(kind: &str) -> &'static [String] {
    self::kind(kind)
        .and_then(|k| data::table(k.id))
        .map_or(&[], |t| t.aliases.as_slice())
}

/// Whether a kind is made in lengths.
pub fn has_length(kind: &str) -> bool {
    self::kind(kind).is_some_and(|k| k.lengths != Lengths::None)
}

/// Whether a kind is cut to any length (profiles), rather than made in the lengths of a series.
pub fn free_length(kind: &str) -> bool {
    self::kind(kind).is_some_and(|k| k.lengths == Lengths::Free)
}

fn num(x: f64) -> String {
    format!("{x}")
}

/// What the part is called by its standard, without the length: `ISO 15 6204`, `IPE 100`,
/// `DIN 471 20x1.2`, `DIN 6885-1 A 8x7`, `ISO 2338 6 m6`. `None` for a size that is not here.
pub fn designation(kind: &str, size: &str) -> Option<String> {
    let k = self::kind(kind)?;
    let row = dimensions(kind, size)?;
    Some(match k.id {
        "iso2338" => format!("{} {} m6", k.standard, row.size),
        "din471" | "din472" => format!("{} {}x{}", k.standard, row.size, num(row.get("s")?)),
        "din6885" => format!("{} A {}", k.standard, row.size),
        "ipe" => format!("IPE {}", row.size),
        "upn" => format!("UPN {}", row.size),
        "hea" => format!("HEA {}", row.size),
        "heb" => format!("HEB {}", row.size),
        "en10060" => format!("{} round bar {}", k.standard, row.size),
        "en10059" => format!("{} square bar {}", k.standard, row.size),
        "iso15_nu" => format!("{} {}", k.standard, row.size),
        _ => format!("{} {}", k.standard, row.size),
    })
}

/// The nominal lengths of a series between the shortest and the longest of a row, both included.
fn between(series: &[f64], lo: f64, hi: f64) -> Vec<f64> {
    series
        .iter()
        .copied()
        .filter(|l| *l >= lo - 1e-9 && *l <= hi + 1e-9)
        .collect()
}
