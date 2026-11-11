#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Every number the catalogue's tables gave before they moved from Rust tables into the data
//! files (`crates/sf-standards/data`), kept as a frozen text: the snapshot in
//! `tests/golden/catalogue-before-data-files.txt` was written by this test from the old Rust
//! tables (commit f183ef2), before they were taken away. Numbers are written with `{:?}`, which
//! prints the shortest text that reads back as the same `f64`, so equal text is equal bits.
//!
//! Write it again only on purpose: `SF_WRITE_GOLDEN=1 cargo test -p sf-standards --test
//! catalogue_golden`, and say why in the roadmap.

use std::fmt::Write as _;
use std::fs;

use sf_standards::{fasteners, parts};

fn snapshot() -> String {
    let mut o = String::new();
    for k in fasteners::kinds() {
        writeln!(
            o,
            "fastener {k:?} has_length={}",
            fasteners::has_length(k.id)
        )
        .unwrap();
        for size in fasteners::sizes(k.id) {
            writeln!(o, "  {size} {:?}", fasteners::dimensions(k.id, &size)).unwrap();
            let lengths = fasteners::lengths(k.id, &size);
            writeln!(o, "  {size} lengths {lengths:?}").unwrap();
            for l in lengths {
                writeln!(
                    o,
                    "  {size} x {l:?} thread {:?}",
                    fasteners::thread_length(k.id, &size, l)
                )
                .unwrap();
            }
            // lengths off the series still get a thread length
            for l in [1.0, 125.0, 126.0, 200.0, 201.0, 1000.0] {
                writeln!(
                    o,
                    "  {size} x {l:?} thread {:?}",
                    fasteners::thread_length(k.id, &size, l)
                )
                .unwrap();
            }
        }
        // the ways a size may be written
        for size in ["m8", " M 8 ", "M8x1", "M14", "M36", "8"] {
            writeln!(
                o,
                "  ask {size:?} {:?} {:?}",
                fasteners::dimensions(k.id, size),
                fasteners::lengths(k.id, size)
            )
            .unwrap();
        }
    }
    for k in parts::kinds() {
        writeln!(
            o,
            "part {k:?} has_length={} free={}",
            parts::has_length(k.id),
            parts::free_length(k.id)
        )
        .unwrap();
        for row in parts::rows(k.id) {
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
        writeln!(o, "  sizes {:?}", parts::sizes(k.id)).unwrap();
    }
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
    o
}

#[test]
fn every_number_the_old_tables_gave_is_given_unchanged() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/golden/catalogue-before-data-files.txt"
    );
    let now = snapshot();
    if std::env::var_os("SF_WRITE_GOLDEN").is_some() {
        fs::create_dir_all(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden")).unwrap();
        fs::write(path, &now).unwrap();
    }
    let want = fs::read_to_string(path).expect("the frozen snapshot");
    for (i, (a, b)) in want.lines().zip(now.lines()).enumerate() {
        assert_eq!(a, b, "line {} differs from the old tables", i + 1);
    }
    assert_eq!(
        want.lines().count(),
        now.lines().count(),
        "the number of lines differs from the old tables"
    );
    // the snapshot is not empty or trivial: all 21 kinds and their rows are in it
    assert!(want.lines().filter(|l| l.starts_with("fastener ")).count() == 7);
    assert!(want.lines().filter(|l| l.starts_with("part ")).count() == 14);
    assert!(
        want.contains("\"6204\""),
        "the bearing 6204 is in the snapshot"
    );
}
