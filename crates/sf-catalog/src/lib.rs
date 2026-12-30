//! The catalogue of standard parts: bolts, screws, nuts and washers (`sf_standards::fasteners`),
//! and pins, ball bearings, retaining rings, parallel keys, O-rings and structural profiles
//! (`sf_standards::parts`), from the tables of their standards, looked up and made as ordinary
//! parts.
//!
//! A part made from the catalogue is built with the same commands a person would use (sketches,
//! extrusions, primitives, chamfers, holes and threads), with its sizes in parameters, so it can
//! be changed afterwards like any other part.
//!
//! Beside the kinds picked by size from a table, the generator kinds (gears, springs, the
//! roller-chain sprocket, [`generators`]) are made from parameters by the formulas of their
//! standards.
//!
//! The commands: `catalog.list` and `catalog.dimensions` read the tables (and the parameters and
//! formula results of a generator kind), `catalog.make` makes a new part document,
//! `catalog.sources` lists where the numbers come from (the sources registry of
//! `sf_standards::data`, docs/CATALOGUE-DATA.md), and `catalog.gear_pair` gives the centre
//! distance and contact ratio of two gears (and places the second in an assembly). Every answer
//! about a size says its source and whether it was verified. Call [`register`] beside the other
//! modules.

mod gear_pair;
pub mod generators;
mod make;
mod make_gears;
mod make_parts;
mod make_profiles;
mod make_rolling;
mod make_springs;
pub mod own;
pub mod standard;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_standards::data::{self, Provenance, Verified};
use sf_standards::fasteners::{self, FastenerKind};
use sf_standards::parts::{self, PartKind};

const MODULE: &str = "catalog";

/// The groups, in the order they are listed: those of the tables, then those of the generator
/// kinds.
pub const GROUPS: [&str; 13] = [
    "Bolts", "Screws", "Nuts", "Washers", "Pins", "Bearings", "Rings", "Keys", "Seals", "Profiles",
    "Gears", "Springs", "Drives",
];

/// A kind of the catalogue: a threaded fastener, or one of the other standard parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Fastener(&'static FastenerKind),
    Part(&'static PartKind),
}

impl Kind {
    /// Every kind, fasteners first, in the order of their tables.
    fn all() -> Vec<Kind> {
        fasteners::kinds()
            .iter()
            .map(Kind::Fastener)
            .chain(parts::kinds().iter().map(Kind::Part))
            .collect()
    }

    /// The kind called this: its id or its standard.
    fn find(name: &str) -> Option<Kind> {
        fasteners::kind(name)
            .map(Kind::Fastener)
            .or_else(|| parts::kind(name).map(Kind::Part))
    }

    pub(crate) fn id(self) -> &'static str {
        match self {
            Kind::Fastener(k) => k.id,
            Kind::Part(k) => k.id,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Kind::Fastener(k) => k.name,
            Kind::Part(k) => k.name,
        }
    }

    pub(crate) fn standard(self) -> &'static str {
        match self {
            Kind::Fastener(k) => k.standard,
            Kind::Part(k) => k.standard,
        }
    }

    pub(crate) fn group(self) -> &'static str {
        match self {
            Kind::Fastener(k) => k.group,
            Kind::Part(k) => k.group,
        }
    }

    /// Other words the kind is looked up by: older numbers of the same sizes (`DIN 933`), common
    /// names and trade names (only ever here, never in its name).
    pub(crate) fn aliases(self) -> &'static [String] {
        match self {
            Kind::Fastener(k) => fasteners::aliases(k.id),
            Kind::Part(k) => parts::aliases(k.id),
        }
    }

    /// The property classes of ISO 898-1 the kind is made in (empty when they do not apply).
    pub(crate) fn property_classes(self) -> &'static [String] {
        match self {
            Kind::Fastener(k) => fasteners::property_classes(k.id),
            Kind::Part(_) => &[],
        }
    }

    fn sizes(self) -> Vec<String> {
        match self {
            Kind::Fastener(k) => fasteners::sizes(k.id),
            Kind::Part(k) => parts::sizes(k.id),
        }
    }

    fn lengths(self, size: &str) -> Vec<f64> {
        match self {
            Kind::Fastener(k) => fasteners::lengths(k.id, size),
            Kind::Part(k) => parts::lengths(k.id, size),
        }
    }

    fn has_length(self) -> bool {
        match self {
            Kind::Fastener(k) => fasteners::has_length(k.id),
            Kind::Part(k) => parts::has_length(k.id),
        }
    }

    /// Cut to any length (profiles), not only the lengths of a series.
    fn free_length(self) -> bool {
        match self {
            Kind::Fastener(_) => false,
            Kind::Part(k) => parts::free_length(k.id),
        }
    }

    /// Where the row of a size comes from.
    pub(crate) fn provenance(self, size: &str) -> Option<&'static Provenance> {
        match self {
            Kind::Fastener(k) => fasteners::provenance(k.id, size),
            Kind::Part(k) => parts::provenance(k.id, size),
        }
    }
}

/// The sources of some sizes of a kind, each once, in the order they are first named.
fn sources_of(k: Kind, sizes: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in sizes {
        for id in k.provenance(s).map(|p| p.source.as_slice()).unwrap_or(&[]) {
            if !out.contains(id) {
                out.push(id.clone());
            }
        }
    }
    out
}

/// The least checked of some sizes of a kind.
fn weakest(k: Kind, sizes: &[String]) -> Verified {
    sizes
        .iter()
        .map(|s| {
            k.provenance(s)
                .map_or(Verified::Unverified, Provenance::status)
        })
        .min()
        .unwrap_or(Verified::Unverified)
}

/// Where a row comes from, as the commands answer it: a summary line, the sources with their
/// licences and how they were used, the row's licence and its verified flag.
pub(crate) fn source_json(p: &Provenance) -> Value {
    json!({
        "summary": data::summary(p),
        "sources": p.source.iter().filter_map(|id| data::source(id)).collect::<Vec<_>>(),
        "licence": p.licence,
        "verified": p.verified,
        "verified_words": p.status().words(),
        "checked": p.checked,
        "note": p.note,
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListInput {
    /// Only one group: `Bolts`, `Screws`, `Nuts`, `Washers`, `Pins`, `Bearings`, `Rings`, `Keys`,
    /// `Seals` or `Profiles` (case does not matter).
    group: Option<String>,
    /// Only one standard or kind: `ISO 4017`, `iso4017`, `ISO 15`.
    standard: Option<String>,
    /// Only kinds made in this size, and only that size of them: `M8`, `6204`, `8x7`.
    size: Option<String>,
    /// Words to look for, case does not matter: each must be found in the name, the standard, the
    /// group or the search words (`aliases`) of a kind, or be one of its sizes (`M8`, `6204`), or a
    /// size and length (`M8x30`, `8x7x40`). `M8 hex` lists the hexagon parts that come in M8;
    /// `4762` the socket head cap screw; `DIN 912` the same screw by its older number; `grub` the
    /// set screws; `bearing 6204` the bearing.
    query: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DimensionsInput {
    /// The kind: its id (`iso4017`, `iso15`, `spur_gear`) or its standard (`ISO 4017`). See
    /// catalog.list.
    kind: String,
    /// The size: `M8`, `6204`, `8x7`, `40x40x4`. Not for a generator kind (a gear, spring or
    /// sprocket), which takes `params`.
    size: Option<String>,
    /// For a generator kind: its parameters by name (`{"module": 2, "teeth": 20}`); those left
    /// out take their defaults. catalog.list gives each kind's parameters with unit, default,
    /// limits and meaning.
    params: Option<serde_json::Map<String, Value>>,
    /// For a part made in lengths: a length, checked against the standard (for a bolt or screw,
    /// also to be told how long its thread is).
    length: Option<f64>,
}

fn same(a: &str, b: &str) -> bool {
    let key = |s: &str| s.to_lowercase().replace(' ', "");
    key(a) == key(b)
}

/// A word of a query that names a size, or a size and a length: `M8`, `m8x30`, `8x7x40` (the
/// length is what follows the last `x` that leaves a size before it).
fn size_word(word: &str, sizes: &[String]) -> Option<(String, Option<f64>)> {
    if let Some(s) = sizes.iter().find(|s| same(s, word)) {
        return Some((s.clone(), None));
    }
    let low = word.to_lowercase();
    low.match_indices('x').find_map(|(i, _)| {
        let length = low[i + 1..].parse::<f64>().ok()?;
        sizes
            .iter()
            .find(|s| same(s, &low[..i]))
            .map(|s| (s.clone(), Some(length)))
    })
}

fn kind_json(k: Kind, sizes: &[(String, Vec<f64>)]) -> Value {
    let names: Vec<String> = sizes.iter().map(|(s, _)| s.clone()).collect();
    json!({
        "id": k.id(),
        "name": k.name(),
        "standard": k.standard(),
        "group": k.group(),
        "has_length": k.has_length(),
        "free_length": k.free_length(),
        "sizes": sizes.iter().map(|(s, l)| json!({"size": s, "lengths": l})).collect::<Vec<_>>(),
        "sources": sources_of(k, &names),
        "verified": weakest(k, &names).as_str(),
        "aliases": k.aliases(),
        "property_classes": k.property_classes(),
    })
}

fn list(_: &mut Session, i: ListInput) -> CommandResult {
    let words: Vec<String> = i
        .query
        .as_deref()
        .unwrap_or("")
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    let mut out = Vec::new();
    for k in Kind::all() {
        if let Some(g) = &i.group
            && !same(g, k.group())
        {
            continue;
        }
        if let Some(st) = &i.standard
            && Kind::find(st) != Some(k)
            && !same(st, k.standard())
            && !k.aliases().iter().any(|a| same(a, st))
        {
            continue;
        }
        let all = k.sizes();
        let mut sizes: Vec<String> = all.clone();
        if let Some(want) = &i.size {
            sizes.retain(|s| same(s, want));
        }
        let text = format!(
            "{} {} {} {} {}",
            k.id(),
            k.name(),
            k.standard(),
            k.group(),
            k.aliases().join(" ")
        )
        .to_lowercase();
        let mut length: Option<f64> = None;
        let mut fits = true;
        for w in &words {
            if let Some((size, l)) = size_word(w, &all) {
                sizes.retain(|s| *s == size);
                if l.is_some() {
                    length = l;
                }
            } else if !text.contains(w.as_str()) {
                fits = false;
            }
        }
        if !fits || sizes.is_empty() {
            continue;
        }
        let rows: Vec<(String, Vec<f64>)> = sizes
            .into_iter()
            .map(|s| {
                let mut l = k.lengths(&s);
                if let Some(want) = length {
                    if k.free_length() {
                        // a profile is cut to the length asked, when it can be
                        l = if want > 0.0 && want <= parts::MAX_FREE_LENGTH {
                            vec![want]
                        } else {
                            Vec::new()
                        };
                    } else {
                        l.retain(|x| (x - want).abs() < 1e-9);
                    }
                }
                (s, l)
            })
            .filter(|(_, l)| length.is_none() || !l.is_empty())
            .collect();
        if rows.is_empty() {
            continue;
        }
        out.push(kind_json(k, &rows));
    }
    // the generator kinds have no sizes: a size asked for leaves them out, and a word of the
    // query must be in their name, standard, group or aliases
    if i.size.is_none() {
        for g in sf_standards::data::generators() {
            if let Some(gr) = &i.group
                && !same(gr, &g.group)
            {
                continue;
            }
            if let Some(st) = &i.standard
                && !same(st, &g.standard)
                && !same(st, &g.id)
            {
                continue;
            }
            let text = format!(
                "{} {} {} {} {}",
                g.id,
                g.name,
                g.standard,
                g.group,
                g.aliases.join(" ")
            )
            .to_lowercase()
            .replace('_', " ");
            if words.iter().all(|w| text.contains(w.as_str())) {
                out.push(generators::kind_json(g));
            }
        }
    }
    Ok(Output::new(json!({"kinds": out, "groups": GROUPS})))
}

/// The kind of a name, or an error that lists the kinds there are.
pub(crate) fn find_kind(name: &str) -> Result<Kind, CommandError> {
    Kind::find(name).ok_or_else(|| {
        let names: Vec<String> = Kind::all()
            .iter()
            .map(|k| format!("{} ({}, {})", k.id(), k.name(), k.standard()))
            .collect();
        CommandError::new(
            "unknown_kind",
            format!("There is no standard part `{name}` in the catalogue."),
        )
        .with_hint(format!(
            "The kinds are: {}. See catalog.list.",
            names.join("; ")
        ))
    })
}

/// The size as the tables write it (`m8` is `M8`, `40X40X4` is `40x40x4`), or an error that
/// lists the sizes there are.
pub(crate) fn find_size(k: Kind, size: &str) -> Result<String, CommandError> {
    let sizes = k.sizes();
    sizes
        .iter()
        .find(|s| same(s, size))
        .cloned()
        .ok_or_else(|| {
            CommandError::new(
                "unknown_size",
                format!("{} ({}) has no size `{size}`.", k.standard(), k.name()),
            )
            .with_hint(format!("The sizes are: {}.", sizes.join(", ")))
        })
}

fn lengths_text(l: &[f64]) -> String {
    l.iter()
        .map(|x| format!("{x}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The length a part is made in, checked against the standard's series (or, for a profile cut to
/// length, against what can be cut); `None` for a part without a length, which must not be given
/// one.
pub(crate) fn check_length(
    k: Kind,
    size: &str,
    length: Option<f64>,
) -> Result<Option<f64>, CommandError> {
    let series = k.lengths(size);
    match (k.has_length(), length) {
        (false, None) => Ok(None),
        (false, Some(_)) => Err(CommandError::new(
            "invalid_input",
            format!(
                "A {} ({}) has no length.",
                k.name().to_lowercase(),
                k.standard()
            ),
        )
        .with_hint(match k {
            Kind::Fastener(_) => "Leave `length` out for nuts and washers.",
            Kind::Part(_) => "Leave `length` out for this kind; its size says all there is.",
        })),
        (true, None) => Err(CommandError::new(
            "missing_length",
            format!("{} {size} is made in lengths: give `length`.", k.standard()),
        )
        .with_hint(if k.free_length() {
            format!(
                "It is cut to any length up to {}; for example {}.",
                parts::MAX_FREE_LENGTH,
                lengths_text(&series)
            )
        } else {
            format!("The lengths are: {}.", lengths_text(&series))
        })),
        (true, Some(l)) if k.free_length() => {
            if l.is_finite() && l > 0.0 && l <= parts::MAX_FREE_LENGTH {
                Ok(Some(l))
            } else {
                Err(CommandError::new(
                    "unknown_length",
                    format!("{} {size} cannot be cut {l} long.", k.standard()),
                )
                .with_hint(format!(
                    "Give a length above 0 and up to {} mm.",
                    parts::MAX_FREE_LENGTH
                )))
            }
        }
        (true, Some(l)) => {
            if series.iter().any(|x| (x - l).abs() < 1e-9) {
                Ok(Some(l))
            } else {
                Err(CommandError::new(
                    "unknown_length",
                    format!("{} {size} is not made {l} long.", k.standard()),
                )
                .with_hint(format!("The lengths are: {}.", lengths_text(&series))))
            }
        }
    }
}

/// A number to three decimals, as an answer shows it.
fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

fn no_row(k: Kind, size: &str) -> CommandError {
    CommandError::new(
        "unknown_size",
        format!("{} has no row for {size}.", k.standard()),
    )
}

/// The parameters of a generator kind and the numbers its formulas give for them.
fn generator_dimensions(
    g: &'static sf_standards::data::Generator,
    i: &DimensionsInput,
) -> CommandResult {
    if i.size.is_some() || i.length.is_some() {
        return Err(CommandError::new(
            "invalid_input",
            format!(
                "A {} has no sizes or lengths: give `params`.",
                g.name.to_lowercase()
            ),
        )
        .with_hint("catalog.list gives its parameters with their defaults and limits."));
    }
    let v = generators::values(g, i.params.as_ref())?;
    let rs = generators::results(g, &v)?;
    let mut out = generators::kind_json(g);
    out["values"] = v.to_json();
    out["results"] = generators::results_json(&rs);
    out["source"] = source_json(&g.provenance);
    out["verified"] = json!(g.provenance.verified);
    Ok(Output::new(out))
}

/// The error for a kind that is not made yet, or `None`.
pub(crate) fn not_yet(name: &str) -> Option<CommandError> {
    generators::not_yet(name).map(|why| {
        CommandError::new("not_made_yet", why).with_hint(
            "See catalog.list for the gears that are made: spur, helical, internal and the rack.",
        )
    })
}

/// The size a kind made from a table is asked in.
pub(crate) fn need_size(k: Kind, size: Option<&str>) -> Result<String, CommandError> {
    let Some(size) = size else {
        return Err(CommandError::new(
            "missing_size",
            format!(
                "{} ({}) is made in sizes: give `size`.",
                k.standard(),
                k.name()
            ),
        )
        .with_hint(format!("The sizes are: {}.", k.sizes().join(", "))));
    };
    find_size(k, size)
}

fn dimensions(_: &mut Session, i: DimensionsInput) -> CommandResult {
    if let Some(g) = generators::find(&i.kind) {
        return generator_dimensions(g, &i);
    }
    if let Some(e) = not_yet(&i.kind) {
        return Err(e);
    }
    let k = find_kind(&i.kind)?;
    if i.params.is_some() {
        return Err(CommandError::new(
            "invalid_input",
            format!(
                "{} is picked by size, not made from parameters.",
                k.standard()
            ),
        )
        .with_hint("Leave `params` out; give `size`."));
    }
    let size = need_size(k, i.size.as_deref())?;
    let length = match i.length {
        Some(_) => check_length(k, &size, i.length)?,
        None => None,
    };
    let mut dims = serde_json::Map::new();
    let mut v = json!({
        "id": k.id(),
        "name": k.name(),
        "standard": k.standard(),
        "group": k.group(),
        "size": size,
        "lengths": k.lengths(&size),
    });
    match k {
        Kind::Fastener(f) => {
            let d = fasteners::dimensions(f.id, &size).ok_or_else(|| no_row(k, &size))?;
            for (n, x) in d.named() {
                dims.insert(n.to_owned(), json!(x));
            }
            v["thread"] = json!(size);
            if let Some(l) = length {
                v["thread_length"] = json!(fasteners::thread_length(f.id, &size, l));
            }
            v["property_classes"] = json!(fasteners::property_classes(f.id));
            let strength = fasteners::strength(f.id, &size);
            if !strength.is_empty() {
                v["strength"] = json!(
                    strength
                        .iter()
                        .map(|s| json!({
                            "class": s.class,
                            "stress_area": round3(s.stress_area),
                            "rm_nominal": s.rm_nominal,
                            "rm_min": s.rm_min,
                            "yield_min": s.yield_min,
                            "proof_stress": s.proof_stress,
                            "proof_load_kn": round3(s.proof_load / 1000.0),
                            "min_tensile_load_kn": round3(s.min_tensile_load / 1000.0),
                        }))
                        .collect::<Vec<_>>()
                );
                v["strength_source"] = source_json(&data::classes().provenance);
            }
        }
        Kind::Part(p) => {
            let row = parts::dimensions(p.id, &size).ok_or_else(|| no_row(k, &size))?;
            for (n, x) in &row.values {
                dims.insert((*n).to_owned(), json!(x));
            }
            v["designation"] = json!(parts::designation(p.id, &size));
            v["free_length"] = json!(k.free_length());
        }
    }
    v["dimensions"] = Value::Object(dims);
    if let Some(l) = length {
        v["length"] = json!(l);
    }
    let p = k.provenance(&size).ok_or_else(|| no_row(k, &size))?;
    v["source"] = source_json(p);
    v["verified"] = json!(p.verified);
    if let Some(series) = data::table(k.id())
        .and_then(|t| t.length_series.as_deref())
        .and_then(data::series)
    {
        v["lengths_source"] = source_json(&series.provenance);
    }
    Ok(Output::new(v))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SourcesInput {
    /// Only the sources of one kind: its id (`iso4017`) or its standard (`ISO 4017`).
    kind: Option<String>,
    /// Only one source, by its id in the registry (`iso4017`, `own`).
    id: Option<String>,
}

fn sources(_: &mut Session, i: SourcesInput) -> CommandResult {
    let all = data::data();
    let only = match &i.kind {
        Some(name) => match generators::find(name) {
            Some(g) => Some(g.id.as_str()),
            None => Some(find_kind(name)?.id()),
        },
        None => None,
    };
    if let Some(id) = &i.id
        && all.source(id).is_none()
    {
        let ids: Vec<&str> = all.sources.iter().map(|s| s.id.as_str()).collect();
        return Err(CommandError::new(
            "unknown_source",
            format!("There is no source `{id}` in the catalogue's registry."),
        )
        .with_hint(format!("The sources are: {}.", ids.join(", "))));
    }
    let mut out = Vec::new();
    for s in &all.sources {
        if i.id.as_ref().is_some_and(|id| *id != s.id) {
            continue;
        }
        let mut used_by = Vec::new();
        let mut rows = 0usize;
        for g in sf_standards::data::generators()
            .iter()
            .filter(|g| only.is_none_or(|o| o == g.id))
        {
            if g.provenance.source.contains(&s.id) {
                used_by.push(g.id.clone());
            }
        }
        for t in all.tables.iter().filter(|t| only.is_none_or(|o| o == t.id)) {
            let n = t
                .rows
                .iter()
                .filter(|r| r.provenance.source.contains(&s.id))
                .count();
            if n > 0 {
                used_by.push(t.id.clone());
                rows += n;
            }
        }
        let series: Vec<&str> = all
            .series
            .iter()
            .filter(|x| x.provenance.source.contains(&s.id))
            .filter(|x| {
                only.is_none_or(|o| {
                    all.table(o)
                        .is_some_and(|t| t.length_series.as_deref() == Some(x.id.as_str()))
                })
            })
            .map(|x| x.id.as_str())
            .collect();
        if only.is_some() && used_by.is_empty() && series.is_empty() {
            continue;
        }
        let mut v = serde_json::to_value(s).unwrap_or(Value::Null);
        v["kinds"] = json!(used_by);
        v["rows"] = json!(rows);
        v["series"] = json!(series);
        out.push(v);
    }
    let tables = all.tables.iter().filter(|t| only.is_none_or(|o| o == t.id));
    let (mut rows, mut unverified) = (0usize, 0usize);
    for t in tables {
        rows += t.rows.len();
        unverified += t
            .rows
            .iter()
            .filter(|r| r.provenance.status() == Verified::Unverified)
            .count();
    }
    Ok(Output::new(json!({
        "sources": out,
        "rows": rows,
        "unverified_rows": unverified,
        "licences_allowed": data::LICENCES,
        "verified_values": ["unverified", "cross-checked", "human-checked"],
        "policy": "Values are dimensions re-keyed from the standards cited (licence `facts`: no text, figure or table layout of a standard is reproduced), the program's own choices (MIT), or data copied from openly licensed sources (CC0, MIT, BSD, Apache-2.0, CC BY 4.0, with credit). A row is `unverified` until it has been compared with a second source (`cross-checked`) or with the document by a person (`human-checked`).",
    })))
}

/// Add the catalogue's commands to a registry. `catalog.make` builds its part through the
/// registry the session is given (`Session::attach_registry`), so the part and feature commands
/// (sf-part) and `document.save` (sf-io) must be in that registry too.
pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "catalog.list",
        CommandKind::Read,
        "List the standard parts of the catalogue (bolts, screws, set screws, studs, threaded rod, nuts and washers from M1.6 to M64; parallel, taper and spring pins, ball bearings, retaining rings, parallel keys, O-rings and structural profiles, to ISO, EN and DIN standards) with their sizes and the lengths each size is made in, their search words (`aliases`: older numbers such as DIN 933, common and trade names) and the ISO 898-1 `property_classes` a bolt or screw is made in, and the generator kinds made from parameters (spur, helical and internal gears and the rack to ISO 53, compression, extension and torsion springs to EN 13906, the roller-chain sprocket to ISO 606), each with `generator: true` and its `params` (name, unit, kind, default, min, max, choices, what). Filter by group, standard (or an alias of one) or size, or look for words with `query` (`M8 hex`, `4762`, `DIN 912`, `grub M5`, `M6x20`, `bearing 6204`, `IPE 100`, `gear`). Each kind names its `sources` and the least `verified` of its sizes (see catalog.sources).",
        list,
    );
    r.add(
        MODULE,
        "catalog.dimensions",
        CommandKind::Read,
        "The sizes of a standard part from the tables of its standard: for a bolt, nut or washer across flats s, across corners e, head height k, head diameter dk, socket depth t, nut height m, washer d1, d2 and h and the thread; for the other parts the columns of their table (a bearing's d, D and B, a key's b and h, a profile's h, b and t …). Give a length to have it checked, and to be told how long a bolt's thread is. A bolt, screw or stud also gives its `property_classes` and, up to M39, their `strength` by ISO 898-1: the stress area of its thread (mm2), the strengths (MPa) and the proof and least breaking loads (kN) of each class. For a generator kind give `params` instead of `size`: the answer has the `values` used (defaults for those left out) and the `results` of its formulas (a gear's pitch, base, tip and root diameters, a spring's rate and solid length, a sprocket's pitch diameter …); a bad parameter is refused with its name in `details.param`. The answer also says where the row comes from (`source`: its standard, licence and how it was checked) and whether it was `verified`.",
        dimensions,
    );
    r.add(
        MODULE,
        "catalog.make",
        CommandKind::Session,
        "Make a standard part as a new part document: a bolt, screw, nut, washer, pin, ball bearing, retaining ring, key, O-ring or profile from the catalogue, built from ordinary features with its sizes in parameters (`length`, `diameter`, `head_height`, `width` …) so it can be changed. Steel (an O-ring is rubber). A bolt's thread is noted (`cosmetic`, the default), cut as geometry (`modelled`) or left out (`none`). A pin or key is made in the lengths of its standard, a profile cut to any length. A generator kind (`spur_gear`, `helical_gear`, `internal_gear`, `rack`, `compression_spring`, `extension_spring`, `torsion_spring`, `sprocket`) takes `params` instead of `size`: its teeth are sketched from the involute (or the ISO 606 form) and extruded or lofted, a spring is made with the Coil feature, and the parameters and formula results (`pitch_diameter` …) are kept in the part. Nothing is saved unless `path` is given (inside the project folder); a saved part can be placed in an assembly.",
        make::make,
    );
    r.mark_writes_files("catalog.make");
    r.add(
        MODULE,
        "catalog.gear_pair",
        CommandKind::Session,
        "Two gears that mesh: their centre distance (with the working pressure angle of their profile shifts, and backlash if asked), the transverse contact ratio (and for helical gears the overlap ratio), and the ratio. Give each gear as `params` of a spur, helical or internal gear kind (`gear1`, `gear2`, each `{\"kind\": \"spur_gear\", \"params\": {...}}`), or as an open part document made by catalog.make (`{\"doc\": \"...\"}`). With `assembly`, `component1` and `component2` (two placed gears with bores), the second is held to the first at the centre distance (axes parallel, the faces flush, the distance between the bores' axes) and a gear constraint with the ratio is added.",
        gear_pair::gear_pair,
    );
    r.add(
        MODULE,
        "catalog.sources",
        CommandKind::Read,
        "Where the numbers of the catalogue come from: the sources registry, each source with what it cites, its licence, how it was used (values re-keyed from a standard, the program's own choice …), the kinds and rows that use it, and how many rows are still unverified. Give `kind` for the sources of one kind, or `id` for one source.",
        sources,
    );
}
