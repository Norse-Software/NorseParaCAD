#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Every number the catalogue's tables give, kept as frozen text.
//!
//! 1. `tests/golden/catalogue-before-data-files.txt` was written by this test from the old Rust
//!    tables (commit f183ef2), before they moved into the data files. The kinds and sizes it
//!    holds must still give exactly what they gave then: the snapshot of those kinds and sizes is
//!    made again here in the old shape and compared line by line. Only the answers that the
//!    growth of the tables (phase P2) changed on purpose are left out of the comparison: whether
//!    M14 and M36 are there (they are now, for most kinds).
//! 2. `tests/golden/catalogue-p2.txt` holds everything the tables give now, every kind and size,
//!    so any later change of a number shows.
//!
//! Numbers are written with `{:?}`, which prints the shortest text that reads back as the same
//! `f64`, so equal text is equal bits. Write the second file again only on purpose:
//! `SF_WRITE_GOLDEN=1 cargo test -p sf-standards --test catalogue_golden`, and say why in the
//! roadmap. The first is never written again by the test; it was edited by hand once, on
//! purpose (see below).

use std::fmt::Write as _;
use std::fs;

use sf_standards::fasteners::{self, Dimensions};
use sf_standards::{data, parts};

/// The questions whose answers P2 changed on purpose: those sizes were added.
const GROWN: [&str; 2] = ["  ask \"M14\"", "  ask \"M36\""];

/// The dimensions as the old `Dimensions` printed them, before its fields for slots, points,
/// studs, flanges and spring washers were added.
fn old_shape(d: Option<Dimensions>) -> String {
    match d {
        None => "None".to_owned(),
        Some(d) => format!(
            "Some(Dimensions {{ d: {:?}, pitch: {:?}, s: {:?}, e: {:?}, k: {:?}, dk: {:?}, t: {:?}, \
             m: {:?}, d1: {:?}, d2: {:?}, h: {:?} }})",
            d.d, d.pitch, d.s, d.e, d.k, d.dk, d.t, d.m, d.d1, d.d2, d.h
        ),
    }
}

fn fastener_lines(o: &mut String, id: &str, sizes: &[String], old: bool) {
    let k = fasteners::kind(id).unwrap();
    writeln!(
        o,
        "fastener {k:?} has_length={}",
        fasteners::has_length(k.id)
    )
    .unwrap();
    let dims = |size: &str| {
        let d = fasteners::dimensions(k.id, size);
        if old { old_shape(d) } else { format!("{d:?}") }
    };
    for size in sizes {
        writeln!(o, "  {size} {}", dims(size)).unwrap();
        let lengths = fasteners::lengths(k.id, size);
        writeln!(o, "  {size} lengths {lengths:?}").unwrap();
        for l in lengths {
            writeln!(
                o,
                "  {size} x {l:?} thread {:?}",
                fasteners::thread_length(k.id, size, l)
            )
            .unwrap();
        }
        // lengths off the series still get a thread length
        for l in [1.0, 125.0, 126.0, 200.0, 201.0, 1000.0] {
            writeln!(
                o,
                "  {size} x {l:?} thread {:?}",
                fasteners::thread_length(k.id, size, l)
            )
            .unwrap();
        }
        if !old {
            writeln!(o, "  {size} strength {:?}", fasteners::strength(k.id, size)).unwrap();
        }
    }
    // the ways a size may be written
    for size in ["m8", " M 8 ", "M8x1", "M14", "M36", "8"] {
        writeln!(
            o,
            "  ask {size:?} {} {:?}",
            dims(size),
            fasteners::lengths(k.id, size)
        )
        .unwrap();
    }
    if !old {
        writeln!(o, "  aliases {:?}", fasteners::aliases(k.id)).unwrap();
        writeln!(o, "  classes {:?}", fasteners::property_classes(k.id)).unwrap();
    }
}

fn part_lines(o: &mut String, id: &str, sizes: &[String], old: bool) {
    let k = parts::kind(id).unwrap();
    writeln!(
        o,
        "part {k:?} has_length={} free={}",
        parts::has_length(k.id),
        parts::free_length(k.id)
    )
    .unwrap();
    for size in sizes {
        let row = parts::dimensions(k.id, size).unwrap();
        writeln!(o, "  {row:?}").unwrap();
        writeln!(
            o,
            "  {} designation {:?} lengths {:?}",
            row.size,
            parts::designation(k.id, row.size),
            parts::lengths(k.id, row.size)
        )
        .unwrap();
        let shouted = format!(" {} ", row.size.to_uppercase().replace('x', " X "));
        writeln!(
            o,
            "  ask {shouted:?} {:?}",
            parts::dimensions(k.id, &shouted)
        )
        .unwrap();
    }
    writeln!(o, "  sizes {sizes:?}").unwrap();
    if !old {
        writeln!(o, "  aliases {:?}", parts::aliases(k.id)).unwrap();
    }
}

fn tail(o: &mut String) {
    for name in [
        "iso4017",
        "ISO 4017",
        "iso 4017",
        "ISO-4762",
        "iso_10642",
        "ISO 15",
        "EN 10219-2",
        "en10219-2",
        "DIN 6885-1",
        "din 471",
        "IPE",
        "DIN 1025-5",
        "",
        "nonsense",
    ] {
        writeln!(
            o,
            "kind {name:?} fastener {:?} part {:?}",
            fasteners::kind(name).map(|k| k.id),
            parts::kind(name).map(|k| k.id)
        )
        .unwrap();
    }
    writeln!(o, "groups {:?}", parts::GROUPS).unwrap();
    writeln!(o, "max free length {:?}", parts::MAX_FREE_LENGTH).unwrap();
    writeln!(o, "taper {:?}", parts::TAPER).unwrap();
}

/// The kinds of the old snapshot, in its order, each with the sizes it had.
fn old_kinds(old: &str) -> Vec<(bool, String, Vec<String>)> {
    let mut out: Vec<(bool, String, Vec<String>)> = Vec::new();
    let id_of = |l: &str| {
        let at = l.find("id: \"").unwrap() + 5;
        l[at..at + l[at..].find('"').unwrap()].to_owned()
    };
    for l in old.lines() {
        if l.starts_with("fastener ") {
            out.push((true, id_of(l), Vec::new()));
        } else if l.starts_with("part ") {
            out.push((false, id_of(l), Vec::new()));
        } else if let Some((true, _, sizes)) = out.last_mut()
            && let Some(rest) = l.strip_prefix("  ")
            && !rest.starts_with("ask ")
            && let Some((size, _)) = rest.split_once(" Some(Dimensions")
        {
            sizes.push(size.to_owned());
        } else if let Some((false, _, sizes)) = out.last_mut()
            && let Some(list) = l.strip_prefix("  sizes ")
        {
            *sizes = list
                .trim_matches(['[', ']'])
                .split(", ")
                .map(|s| s.trim_matches('"').to_owned())
                .collect();
        }
    }
    out
}

fn old_snapshot(old: &str) -> String {
    let mut o = String::new();
    for (fastener, id, sizes) in old_kinds(old) {
        if fastener {
            fastener_lines(&mut o, &id, &sizes, true);
        } else {
            part_lines(&mut o, &id, &sizes, true);
        }
    }
    tail(&mut o);
    o
}

fn snapshot() -> String {
    let mut o = String::new();
    for k in fasteners::kinds() {
        fastener_lines(&mut o, k.id, &fasteners::sizes(k.id), false);
    }
    for k in parts::kinds() {
        part_lines(&mut o, k.id, &parts::sizes(k.id), false);
    }
    tail(&mut o);
    let c = data::classes();
    for r in &c.rows {
        writeln!(o, "class {r:?}").unwrap();
    }
    o
}

fn kept(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|l| !GROWN.iter().any(|g| l.starts_with(g)))
        .collect()
}

#[test]
fn every_number_the_old_tables_gave_is_given_unchanged() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/golden/catalogue-before-data-files.txt"
    );
    // The one deliberate edit of the frozen file: the trade name "circlip" was taken out of the
    // names of the two ring kinds (`din471`, `din472`; trade names are search words only). Their
    // ids, standards, sizes and numbers are unchanged, so nothing else in the file differs.
    let want = fs::read_to_string(path).expect("the frozen snapshot");
    assert!(!want.contains("circlip"), "the trade name is only an alias");
    let now = old_snapshot(&want);
    let (want_lines, now_lines) = (kept(&want), kept(&now));
    for (i, (a, b)) in want_lines.iter().zip(&now_lines).enumerate() {
        assert_eq!(a, b, "kept line {} differs from the old tables", i + 1);
    }
    assert_eq!(
        want_lines.len(),
        now_lines.len(),
        "the number of lines differs from the old tables"
    );
    // the snapshot is not empty or trivial: all 21 old kinds and their rows are in it, and only
    // the two questions about the grown sizes were left out (one pair per fastener kind)
    let kinds = old_kinds(&want);
    assert_eq!(kinds.iter().filter(|k| k.0).count(), 7);
    assert_eq!(kinds.iter().filter(|k| !k.0).count(), 14);
    assert_eq!(want.lines().count() - want_lines.len(), 2 * 7);
    assert!(
        want.contains("\"6204\""),
        "the bearing 6204 is in the snapshot"
    );
}

#[test]
fn every_number_the_tables_give_now_is_frozen() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/catalogue-p2.txt");
    let now = snapshot();
    if std::env::var_os("SF_WRITE_GOLDEN").is_some() {
        fs::write(path, &now).unwrap();
    }
    let want = fs::read_to_string(path).expect("the frozen snapshot of P2");
    for (i, (a, b)) in want.lines().zip(now.lines()).enumerate() {
        assert_eq!(a, b, "line {} differs from the frozen tables", i + 1);
    }
    assert_eq!(want.lines().count(), now.lines().count());
    // every kind is in it
    assert_eq!(
        want.lines()
            .filter(|l| l.starts_with("fastener ") || l.starts_with("part "))
            .count(),
        fasteners::kinds().len() + parts::kinds().len()
    );
}
