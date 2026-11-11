//! What a part made from the catalogue is (its kind, size, length and thread), read back from its
//! file, and what it can be changed to: the other sizes of its kind, and the kinds that can stand
//! in its place (a bolt for a screw, a nut for a nut). Used by the assembly to change the size of
//! a placed standard part.

use serde_json::{Map, Value};

use crate::Kind;
use crate::make::{part_title, title};

/// A standard part as the catalogue made it.
#[derive(Debug, Clone, PartialEq)]
pub struct Standard {
    /// The kind's id: `iso4017`, `iso15`.
    pub kind: String,
    /// The size as the tables write it: `M6`, `6204`.
    pub size: String,
    /// The nominal length, for a kind made in lengths.
    pub length: Option<f64>,
    /// How its thread is shown: `cosmetic`, `modelled` or `none`.
    pub thread: String,
}

fn find(kind: &str) -> Option<Kind> {
    Kind::find(kind)
}

/// The sizes a kind is made in (empty for an unknown kind).
pub fn sizes_of(kind: &str) -> Vec<String> {
    find(kind).map(Kind::sizes).unwrap_or_default()
}

/// The lengths a size of a kind is made in (empty for a kind without lengths, or one cut to any
/// length, whose list is only examples).
pub fn lengths_of(kind: &str, size: &str) -> Vec<f64> {
    find(kind).map(|k| k.lengths(size)).unwrap_or_default()
}

/// Whether a kind is made in lengths.
pub fn has_length(kind: &str) -> bool {
    find(kind).is_some_and(Kind::has_length)
}

/// Whether a kind is cut to any length (profiles).
pub fn free_length(kind: &str) -> bool {
    find(kind).is_some_and(Kind::free_length)
}

/// The kind's id, name and standard, for what a person reads.
pub fn kind_names(kind: &str) -> Option<(&'static str, &'static str, &'static str)> {
    find(kind).map(|k| (k.id(), k.name(), k.standard()))
}

/// Which kinds can stand in each other's place: bolts and screws (a threaded shank under a head),
/// and otherwise the kinds of one group.
fn class(k: Kind) -> &'static str {
    match k.group() {
        "Bolts" | "Screws" => "Bolts",
        g => g,
    }
}

/// The other kinds that can take this one's place, in catalogue order, the kind itself left out.
pub fn similar_kinds(kind: &str) -> Vec<&'static str> {
    let Some(k) = find(kind) else {
        return Vec::new();
    };
    Kind::all()
        .into_iter()
        .filter(|o| *o != k && class(*o) == class(k))
        .map(Kind::id)
        .collect()
}

/// The title the catalogue gives a part of this kind, size and length (`ISO 4017 M8x30`), which
/// is also the name of its file.
pub fn file_title(kind: &str, size: &str, length: Option<f64>) -> Option<String> {
    Some(match find(kind)? {
        Kind::Fastener(k) => title(k, size, length),
        Kind::Part(k) => part_title(k, size, length),
    })
}

/// The file name the catalogue window saves a part as, beside an assembly: the title, and the
/// thread when it is not only noted.
pub fn file_name(kind: &str, size: &str, length: Option<f64>, thread: &str) -> Option<String> {
    let t = file_title(kind, size, length)?;
    let threaded = matches!(find(kind)?, Kind::Fastener(f) if f.group != "Washers");
    Some(if threaded && thread != "cosmetic" && !thread.is_empty() {
        format!("{t} ({thread}).sforge")
    } else {
        format!("{t}.sforge")
    })
}

/// The length nearest to `want` that the size is made in: `want` itself when it is one of them
/// (or for a profile cut to any length), else the closest, the shorter of two as close.
pub fn nearest_length(kind: &str, size: &str, want: Option<f64>) -> Option<f64> {
    if !has_length(kind) {
        return None;
    }
    if free_length(kind) {
        return want.or_else(|| lengths_of(kind, size).first().copied());
    }
    let series = lengths_of(kind, size);
    let want = want.unwrap_or_else(|| series.first().copied().unwrap_or(0.0));
    series
        .iter()
        .copied()
        .min_by(|a, b| (a - want).abs().total_cmp(&(b - want).abs()))
}

fn text(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|s| !s.is_empty())
}

/// What a part file is, when the catalogue made it: from what `catalog.make` writes into it, or
/// for a part made before that, from its kind and its title. `None` for any other part.
pub fn identify(model: &Map<String, Value>) -> Option<Standard> {
    if let Some(c) = model.get("catalogue").and_then(Value::as_object) {
        let kind = text(c.get("kind"))?;
        let k = find(&kind)?;
        return Some(Standard {
            kind: k.id().to_owned(),
            size: text(c.get("size"))?,
            length: c.get("length").and_then(Value::as_f64),
            thread: text(c.get("thread")).unwrap_or_else(|| "cosmetic".to_owned()),
        });
    }
    // an older part: its kind is in its properties, and its title says the size and length
    let props = model.get("properties").and_then(Value::as_object)?;
    let k = find(&text(props.get("Catalogue"))?)?;
    let title_now = text(props.get("Title")).or_else(|| text(model.get("title")))?;
    for size in k.sizes() {
        let lengths: Vec<Option<f64>> = if k.has_length() && !k.free_length() {
            k.lengths(&size).into_iter().map(Some).collect()
        } else {
            vec![None]
        };
        for l in lengths {
            if file_title(k.id(), &size, l).as_deref() == Some(title_now.as_str()) {
                return Some(Standard {
                    kind: k.id().to_owned(),
                    size,
                    length: l,
                    thread: "cosmetic".to_owned(),
                });
            }
        }
        if k.free_length()
            && let Some(base) = file_title(k.id(), &size, None)
            && let Some(rest) = title_now.strip_prefix(&format!("{base} x "))
            && let Ok(l) = rest.trim().parse::<f64>()
        {
            return Some(Standard {
                kind: k.id().to_owned(),
                size,
                length: Some(l),
                thread: "cosmetic".to_owned(),
            });
        }
    }
    None
}
