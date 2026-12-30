//! Standard parts: bolts, screws, studs, threaded rod, nuts and washers, as the tables of their
//! standards give them.
//!
//! The tables are data files (`crates/sf-standards/data/fasteners`, read by [`crate::data`]); every
//! row names the standard it is typed from, its licence and whether it was verified. The sizes
//! run from M1.6 to M64 where the standard has them, first and second choice, as far as the thread
//! table goes (M45, M52 and M60 are not in it). Where a table has a minimum and a maximum, the
//! value kept is the nominal one, or the maximum when the standard gives no nominal (head heights,
//! nut heights, head diameters), as a part is drawn at. A person compares every row with the
//! documents before a release (see docs/KNOWN-LIMITS.md).
//!
//! The kinds a property class of ISO 898-1 applies to name the classes they are made in; for a
//! size, [`strength`] gives the stress area of its thread and the loads of each class.
//!
//! The threads themselves come from [`crate::Thread`]: every size here is a metric coarse thread
//! of that table.

use std::sync::OnceLock;

use serde::Serialize;

use crate::Thread;
use crate::data::{self, Provenance, Table, TableRow};

/// A kind of standard part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct FastenerKind {
    /// What a command calls it: `iso4017`.
    pub id: &'static str,
    /// What a person calls it: `Hex head bolt, full thread`.
    pub name: &'static str,
    /// The standard: `ISO 4017`.
    pub standard: &'static str,
    /// `Bolts`, `Screws`, `Nuts` or `Washers`.
    pub group: &'static str,
}

/// The groups of the threaded fasteners; the data files of other groups are [`crate::parts`].
pub const GROUPS: [&str; 4] = ["Bolts", "Screws", "Nuts", "Washers"];

/// The tables of the fasteners, in the order of the data files.
fn tables() -> impl Iterator<Item = &'static Table> {
    data::data()
        .tables
        .iter()
        .filter(|t| GROUPS.contains(&t.group.as_str()))
}

fn all() -> &'static [FastenerKind] {
    static KINDS: OnceLock<Vec<FastenerKind>> = OnceLock::new();
    KINDS.get_or_init(|| {
        tables()
            .map(|t| FastenerKind {
                id: &t.id,
                name: &t.name,
                standard: &t.standard,
                group: &t.group,
            })
            .collect()
    })
}

/// Every kind there are tables for.
pub fn kinds() -> &'static [FastenerKind] {
    all()
}

/// The kind called this: its id (`iso4017`) or its standard (`ISO 4017`, `iso 4017`).
pub fn kind(name: &str) -> Option<&'static FastenerKind> {
    let key = |s: &str| s.to_lowercase().replace([' ', '-', '_'], "");
    let want = key(name);
    all()
        .iter()
        .find(|k| key(k.id) == want || key(k.standard) == want)
}

/// The sizes of a part, as the drawing needs them. A size a kind does not have is `None`.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize)]
pub struct Dimensions {
    /// The thread's major diameter.
    pub d: f64,
    /// The thread's pitch (metric coarse).
    pub pitch: f64,
    /// Across the flats of a hexagon head or nut, or of a hexagon socket.
    pub s: Option<f64>,
    /// Across the corners of a hexagon head or nut: the minimum of the standard.
    pub e: Option<f64>,
    /// The height of a head.
    pub k: Option<f64>,
    /// The diameter of a round head.
    pub dk: Option<f64>,
    /// The depth of a hexagon socket (minimum of the standard).
    pub t: Option<f64>,
    /// The height of a nut.
    pub m: Option<f64>,
    /// The hole of a washer.
    pub d1: Option<f64>,
    /// The outside of a washer.
    pub d2: Option<f64>,
    /// The thickness of a washer (of the section, for a spring washer).
    pub h: Option<f64>,
    /// The width of a slot in a head.
    pub n: Option<f64>,
    /// The diameter of the point of a set screw (flat or cup).
    pub dp: Option<f64>,
    /// The radial width of the section of a spring washer.
    pub b: Option<f64>,
    /// The length of the metal end of a stud.
    pub bm: Option<f64>,
    /// The diameter of a flange.
    pub dc: Option<f64>,
    /// The thickness of a flange at its rim.
    pub c: Option<f64>,
}

impl Dimensions {
    /// The values that are set, by name, in a fixed order.
    pub fn named(&self) -> Vec<(&'static str, f64)> {
        let mut v = vec![("d", self.d), ("pitch", self.pitch)];
        for (n, x) in [
            ("s", self.s),
            ("e", self.e),
            ("k", self.k),
            ("dk", self.dk),
            ("t", self.t),
            ("m", self.m),
            ("d1", self.d1),
            ("d2", self.d2),
            ("h", self.h),
            ("n", self.n),
            ("dp", self.dp),
            ("b", self.b),
            ("bm", self.bm),
            ("dc", self.dc),
            ("c", self.c),
        ] {
            if let Some(x) = x {
                v.push((n, x));
            }
        }
        v
    }
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// The metric coarse thread of a size (`M8`, `m8`, ` M 8 `).
fn thread_of(size: &str) -> Option<Thread> {
    Thread::find(size).filter(|t| t.family == crate::Family::MetricCoarse)
}

/// The diameters a kind has rows for.
fn diameters(kind: &FastenerKind) -> Vec<f64> {
    data::table(kind.id)
        .map(|t| t.rows.iter().filter_map(|r| r.get("d")).collect())
        .unwrap_or_default()
}

/// The row of a kind for a thread's major diameter.
fn row(kind: &FastenerKind, d: f64) -> Option<&'static TableRow> {
    data::table(kind.id)?
        .rows
        .iter()
        .find(|r| r.get("d").is_some_and(|x| same(x, d)))
}

/// The sizes of a kind, as thread designations (`M3` … `M30`). Empty for a kind that is not in
/// the tables.
pub fn sizes(kind: &str) -> Vec<String> {
    let Some(k) = self::kind(kind) else {
        return Vec::new();
    };
    diameters(k)
        .into_iter()
        .filter_map(|d| {
            Thread::of(crate::Family::MetricCoarse)
                .into_iter()
                .find(|t| same(t.major, d))
                .map(|t| t.designation)
        })
        .collect()
}

/// The nominal lengths of a bolt or screw of this size, shortest first. Empty for nuts and
/// washers, and for a size the kind does not have.
pub fn lengths(kind: &str, size: &str) -> Vec<f64> {
    let (Some(k), Some(t)) = (self::kind(kind), thread_of(size)) else {
        return Vec::new();
    };
    let (Some(table), Some(r)) = (data::table(k.id), row(k, t.major)) else {
        return Vec::new();
    };
    let (Some(series), Some(lo), Some(hi)) = (
        table.length_series.as_deref().and_then(data::series),
        r.get("l_min"),
        r.get("l_max"),
    ) else {
        return Vec::new();
    };
    series
        .values
        .iter()
        .copied()
        .filter(|l| *l >= lo - 1e-9 && *l <= hi + 1e-9)
        .collect()
}

/// Whether a kind is made in lengths (a bolt or a screw), or has one size only (nuts, washers).
pub fn has_length(kind: &str) -> bool {
    self::kind(kind)
        .and_then(|k| data::table(k.id))
        .is_some_and(|t| t.lengths != "none")
}

/// The sizes of a part of this kind and size, or `None` when the tables have no such row.
pub fn dimensions(kind: &str, size: &str) -> Option<Dimensions> {
    let k = self::kind(kind)?;
    let t = thread_of(size)?;
    let r = row(k, t.major)?;
    Some(Dimensions {
        d: t.major,
        pitch: t.pitch,
        s: r.get("s"),
        e: r.get("e"),
        k: r.get("k"),
        dk: r.get("dk"),
        t: r.get("t"),
        m: r.get("m"),
        d1: r.get("d1"),
        d2: r.get("d2"),
        h: r.get("h"),
        n: r.get("n"),
        dp: r.get("dp"),
        b: r.get("b"),
        bm: r.get("bm"),
        dc: r.get("dc"),
        c: r.get("c"),
    })
}

/// Where the row of this kind and size comes from: its sources, licence and verified flag.
pub fn provenance(kind: &str, size: &str) -> Option<&'static Provenance> {
    let k = self::kind(kind)?;
    let t = thread_of(size)?;
    row(k, t.major).map(|r| &r.provenance)
}

/// How long the thread of a bolt or screw is: the whole length for a full thread (ISO 4017,
/// ISO 10642, ISO 7380-1, the set screws and threaded rod here), and for a partial thread the
/// reference length b of the standard, or the whole length when the screw is shorter than that.
/// For a stud it is the thread of the nut end (the metal end is `bm` long).
///
/// ISO 4014, DIN 938, DIN 835: b = 2d + 6 up to 125 long, 2d + 12 up to 200, 2d + 25 above.
/// ISO 4762: b = 2d + 12.
/// ISO 1207, ISO 1580: threaded to the head up to 30 long (M3 and smaller) or 40 long, else b = 25
/// or 38.
pub fn thread_length(kind: &str, size: &str, length: f64) -> Option<f64> {
    let k = self::kind(kind)?;
    let d = dimensions(k.id, size)?.d;
    let b = match k.id {
        "iso4014" | "din938" | "din835" if length <= 125.0 => 2.0 * d + 6.0,
        "iso4014" | "din938" | "din835" if length <= 200.0 => 2.0 * d + 12.0,
        "iso4014" | "din938" | "din835" => 2.0 * d + 25.0,
        "iso4762" => 2.0 * d + 12.0,
        "iso1207" | "iso1580" => {
            let (whole, b) = if d <= 3.0 { (30.0, 25.0) } else { (40.0, 38.0) };
            if length <= whole { length } else { b }
        }
        "iso4017" | "iso10642" | "iso7380-1" | "iso4026" | "iso4029" | "din976-1" => length,
        _ => return None,
    };
    Some(b.min(length))
}

/// Other words a kind is looked up by (`DIN 933`, `grub screw`); empty for an unknown kind.
pub fn aliases(kind: &str) -> &'static [String] {
    self::kind(kind)
        .and_then(|k| data::table(k.id))
        .map_or(&[], |t| t.aliases.as_slice())
}

/// The property classes of ISO 898-1 a kind is commonly made in (`8.8`, `10.9`); empty for a kind
/// they do not apply to (nuts, washers, set screws) and for an unknown kind.
pub fn property_classes(kind: &str) -> &'static [String] {
    self::kind(kind)
        .and_then(|k| data::table(k.id))
        .map_or(&[], |t| t.property_classes.as_slice())
}

/// The tensile stress area of a metric thread (ISO 898-1): As = pi / 4 ((d2 + d3) / 2)^2, with the
/// pitch diameter d2 = d - 0.649519 P and d3 = d - 1.226869 P (the minor diameter of the bolt
/// less a sixth of the fundamental triangle), in mm2.
pub fn stress_area(d: f64, pitch: f64) -> f64 {
    let d2 = d - 0.649_519 * pitch;
    let d3 = d - 1.226_869 * pitch;
    std::f64::consts::PI / 4.0 * ((d2 + d3) / 2.0).powi(2)
}

/// What a property class means for one size: its stresses and the loads they give on the stress
/// area of the thread.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Strength {
    /// `8.8`.
    pub class: String,
    /// The tensile stress area, mm2.
    pub stress_area: f64,
    /// MPa.
    pub rm_nominal: f64,
    pub rm_min: f64,
    pub yield_min: f64,
    pub proof_stress: f64,
    /// The proof load (stress area times proof stress), N.
    pub proof_load: f64,
    /// The least breaking load (stress area times least tensile strength), N.
    pub min_tensile_load: f64,
}

/// The property classes of a kind for a size, each with its loads; a class with no row for the
/// size (ISO 898-1 ends at M39) is left out. Empty for a kind without property classes.
pub fn strength(kind: &str, size: &str) -> Vec<Strength> {
    let Some(dims) = dimensions(kind, size) else {
        return Vec::new();
    };
    let area = stress_area(dims.d, dims.pitch);
    let classes = data::classes();
    property_classes(kind)
        .iter()
        .filter_map(|c| classes.find(c, dims.d))
        .map(|r| Strength {
            class: r.class.clone(),
            stress_area: area,
            rm_nominal: r.rm_nominal,
            rm_min: r.rm_min,
            yield_min: r.yield_min,
            proof_stress: r.proof_stress,
            proof_load: area * r.proof_stress,
            min_tensile_load: area * r.rm_min,
        })
        .collect()
}
