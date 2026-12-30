#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The guard of the catalogue's data files (docs/CATALOGUE-DATA.md): every row has a known source
//! and an allowed licence that is its first source's, a row that says it was verified says
//! against what, and the loader refuses files of the wrong shape. The data compiled into the
//! program passes; made-up files that break one rule each are refused with that rule.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use sf_standards::data::{self, FILES, LICENCES, SERIES_FILE, SOURCES_FILE, Verified};
use sf_standards::{Family, Thread, fasteners, parts};

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("data")
}

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn the_data_compiled_into_the_program_has_the_right_shape_and_keeps_the_policy() {
    let (d, problems) = data::parse(SOURCES_FILE, SERIES_FILE, FILES);
    assert!(problems.is_empty(), "shape: {problems:#?}");
    let problems = data::check(&d);
    assert!(problems.is_empty(), "policy: {problems:#?}");
    // and the loader the program uses agrees
    assert_eq!(data::data(), &d);
    // the 21 kinds of P0, the 19 fastener, pin and washer kinds of P2 and the 9 kinds of wave 3
    // (HEA, HEB, rolled angle, round and square bar, two roller bearings, shaft seal, metric O-ring)
    assert_eq!(d.tables.len(), 49, "the kinds");
    let rows: usize = d.tables.iter().map(|t| t.rows.len()).sum();
    assert!(rows > 600, "{rows} rows");
    // every row says where it is from. None is checked by a person yet; a row that says it was
    // cross-checked was compared with the one registered second source, which is for checking
    // only, and says which of its columns were compared
    let check = data::source("xcheck-open-tables").unwrap();
    assert_eq!(check.usage, "cross-check only");
    let mut crossed = 0;
    for t in &d.tables {
        for r in &t.rows {
            let p = &r.provenance;
            assert!(!p.source.is_empty(), "{} {}", t.id, r.size);
            match p.status() {
                Verified::Unverified => assert_eq!(p.source.len(), 1, "{} {}", t.id, r.size),
                Verified::CrossChecked => {
                    crossed += 1;
                    assert_eq!(p.source[1], check.id, "{} {}", t.id, r.size);
                    assert!(
                        p.checked.contains("agree with xcheck-open-tables"),
                        "{} {}: {}",
                        t.id,
                        r.size,
                        p.checked
                    );
                }
                Verified::HumanChecked => {
                    panic!("{} {}: no person has checked a row", t.id, r.size)
                }
            }
        }
    }
    assert!(crossed > 300, "{crossed} rows cross-checked");
}

fn walk(at: &Path, out: &mut BTreeSet<String>) {
    for e in fs::read_dir(at).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x == "toml") {
            let rel = p
                .strip_prefix(dir())
                .unwrap()
                .to_string_lossy()
                .into_owned();
            out.insert(rel);
        }
    }
}

#[test]
fn every_data_file_on_disk_is_compiled_in_and_is_the_same_text() {
    let mut on_disk = BTreeSet::new();
    walk(&dir(), &mut on_disk);
    on_disk.remove("sources.toml");
    on_disk.remove("series.toml");
    // the generator kinds have no rows: their one file is compiled in on its own
    assert!(on_disk.remove("generators.toml"));
    assert_eq!(
        fs::read_to_string(dir().join("generators.toml")).unwrap(),
        data::GENERATORS_FILE
    );
    // nor have the property classes
    assert!(on_disk.remove("property_classes.toml"));
    assert_eq!(
        fs::read_to_string(dir().join("property_classes.toml")).unwrap(),
        data::CLASSES_FILE
    );
    let listed: BTreeSet<String> = FILES.iter().map(|(p, _)| (*p).to_owned()).collect();
    assert_eq!(
        on_disk, listed,
        "a data file is not in data::FILES, or the other way"
    );
    for (p, text) in FILES {
        assert_eq!(fs::read_to_string(dir().join(p)).unwrap(), *text, "{p}");
    }
}

#[test]
fn a_fastener_row_is_named_by_the_thread_of_its_diameter() {
    for k in fasteners::kinds() {
        let t = data::table(k.id).unwrap();
        let named: Vec<&str> = t.rows.iter().map(|r| r.size.as_str()).collect();
        assert_eq!(named, fasteners::sizes(k.id), "{}", k.id);
        for r in &t.rows {
            let th = Thread::find(&r.size).unwrap();
            assert_eq!(th.family, Family::MetricCoarse);
            assert_eq!(Some(th.major), r.get("d"), "{} {}", k.id, r.size);
        }
    }
    // and every kind of both lists is a table, in the same order
    let ids: Vec<&str> = fasteners::kinds()
        .iter()
        .map(|k| k.id)
        .chain(parts::kinds().iter().map(|k| k.id))
        .collect();
    let tables: Vec<&str> = data::data().tables.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, tables);
}

#[test]
fn provenance_is_found_for_every_size_and_names_its_standard() {
    for k in fasteners::kinds() {
        for s in fasteners::sizes(k.id) {
            let p = fasteners::provenance(k.id, &s).unwrap();
            assert_eq!(data::source(&p.source[0]).unwrap().cites, k.standard);
            // written another way, the same row
            let low = s.to_lowercase();
            assert_eq!(fasteners::provenance(k.id, &low), Some(p));
        }
    }
    for k in parts::kinds() {
        for s in parts::sizes(k.id) {
            let p = parts::provenance(k.id, &s).unwrap();
            assert_eq!(data::source(&p.source[0]).unwrap().cites, k.standard);
            assert_eq!(parts::provenance(k.id, &s.to_uppercase()), Some(p));
        }
    }
    // M45 is not in the thread table, so no kind has it
    assert!(fasteners::provenance("iso4017", "M45").is_none());
    assert!(parts::provenance("iso15", "6299").is_none());
    assert_eq!(
        data::summary(fasteners::provenance("iso4017", "M8").unwrap()),
        "ISO 4017 (values re-keyed), cross-checked with Independent open fastener tables"
    );
    assert_eq!(
        data::summary(fasteners::provenance("iso7040", "M8").unwrap()),
        "ISO 7040 (values re-keyed)"
    );
}

// ---- made-up files, each breaking one rule

const SOURCES: &str = r#"
[[source]]
id = "std"
kind = "standard"
cites = "ISO 1"
title = "A standard"
licence = "facts"
use = "values re-keyed"

[[source]]
id = "lib"
kind = "library"
cites = "A permissive library"
title = "Values to check against"
licence = "Apache-2.0"
use = "cross-check only"
"#;

const SERIES: &str = r#"
[[series]]
id = "l"
unit = "mm"
what = "lengths"
values = [1.0, 2.0]
source = ["std"]
licence = "facts"
verified = "unverified"
"#;

/// A kind file with one row, whose provenance is `meta`.
fn kind(meta: &str) -> String {
    format!(
        r#"
id = "k"
name = "A kind"
standard = "ISO 1"
group = "Pins"
lengths = "series"
length_series = "l"
columns = [ {{ name = "d", unit = "mm", what = "diameter" }} ]
rows = [ {{ size = "1", d = 1.0, {meta} }} ]
"#
    )
}

fn problems_of(sources: &str, series: &str, file: &str) -> Vec<String> {
    let (d, mut p) = data::parse(sources, series, &[("k.toml", file)]);
    p.extend(data::check(&d));
    p
}

fn refused(meta: &str, want: &str) {
    let p = problems_of(SOURCES, SERIES, &kind(meta));
    assert!(
        p.iter().any(|x| x.contains(want)),
        "{meta}: wanted a problem with {want:?}, got {p:#?}"
    );
}

#[test]
fn a_good_made_up_file_passes() {
    let ok = r#"source = ["std"], licence = "facts", verified = "unverified""#;
    assert_eq!(
        problems_of(SOURCES, SERIES, &kind(ok)),
        Vec::<String>::new()
    );
    let checked = r#"source = ["std", "lib"], licence = "facts", verified = "cross-checked", checked = "2026-11-09, against the library's table""#;
    assert_eq!(
        problems_of(SOURCES, SERIES, &kind(checked)),
        Vec::<String>::new()
    );
    let by_hand = r#"source = ["std"], licence = "facts", verified = "human-checked", checked = "2027-01-10, against ISO 1:2020""#;
    assert_eq!(
        problems_of(SOURCES, SERIES, &kind(by_hand)),
        Vec::<String>::new()
    );
}

#[test]
fn the_loader_the_program_uses_refuses_what_the_guard_refuses() {
    let good = kind(r#"source = ["std"], licence = "facts", verified = "unverified""#);
    let loaded = data::load(SOURCES, SERIES, &[("k.toml", &good)]).expect("a good file");
    assert_eq!(loaded.tables[0].rows[0].get("d"), Some(1.0));
    let gpl = kind(r#"source = ["std"], licence = "GPL-2.0-only", verified = "unverified""#);
    let refused = data::load(SOURCES, SERIES, &[("k.toml", &gpl)]).unwrap_err();
    assert!(
        refused.iter().any(|p| p.contains("GPL-2.0-only")),
        "{refused:#?}"
    );
    let shape = good.replace("d = 1.0", "d = \"one\"");
    assert!(data::load(SOURCES, SERIES, &[("k.toml", &shape)]).is_err());
    assert_eq!(
        data::load(SOURCES_FILE, SERIES_FILE, FILES).as_ref(),
        Ok(data::data())
    );
}

#[test]
fn a_row_without_a_source_or_licence_is_refused() {
    refused(r#"licence = "facts", verified = "unverified""#, "no source");
    refused(
        r#"source = [], licence = "facts", verified = "unverified""#,
        "no source",
    );
    refused(
        r#"source = ["nobody"], licence = "facts", verified = "unverified""#,
        "source `nobody` is not in sources.toml",
    );
    refused(r#"source = ["std"], verified = "unverified""#, "no licence");
    refused(r#"source = ["std"], licence = "facts""#, "verified is ``");
}

#[test]
fn a_licence_off_the_allowed_list_is_refused() {
    for bad in [
        "GPL-2.0-only",
        "LGPL-2.1-or-later",
        "CC-BY-SA-4.0",
        "CC-BY-NC-4.0",
        "all rights reserved",
    ] {
        refused(
            &format!(r#"source = ["std"], licence = "{bad}", verified = "unverified""#),
            "is not one that may be shipped",
        );
    }
    // allowed, but not the licence of the source the row was typed from
    refused(
        r#"source = ["std"], licence = "CC0-1.0", verified = "unverified""#,
        "is not that of its source `std`",
    );
    // a source with a licence that may not be shipped
    let gpl = SOURCES.replace("Apache-2.0", "GPL-3.0-only");
    let p = problems_of(
        &gpl,
        SERIES,
        &kind(r#"source = ["std"], licence = "facts", verified = "unverified""#),
    );
    assert!(
        p.iter()
            .any(|x| x.contains("sources.toml, lib") && x.contains("may be shipped")),
        "{p:#?}"
    );
    // nor may values be typed from a source that is only for checking
    refused(
        r#"source = ["lib"], licence = "Apache-2.0", verified = "unverified""#,
        "for cross-checking only",
    );
}

#[test]
fn a_row_that_says_verified_must_say_against_what() {
    refused(
        r#"source = ["std"], licence = "facts", verified = "human-checked""#,
        "says human-checked without a note",
    );
    refused(
        r#"source = ["std", "lib"], licence = "facts", verified = "cross-checked", checked = " ""#,
        "says cross-checked without a note",
    );
    refused(
        r#"source = ["std"], licence = "facts", verified = "cross-checked", checked = "against itself""#,
        "names only one source",
    );
    refused(
        r#"source = ["std"], licence = "facts", verified = "yes""#,
        "verified is `yes`",
    );
    refused(
        r#"source = ["std"], licence = "facts", verified = "unverified", checked = "2026""#,
        "but is unverified",
    );
}

#[test]
fn the_registry_refuses_unknown_kinds_and_uses_and_copied_facts() {
    let row = kind(r#"source = ["std"], licence = "facts", verified = "unverified""#);
    for (from, to, want) in [
        (
            "kind = \"library\"",
            "kind = \"forum post\"",
            "kind `forum post`",
        ),
        (
            "use = \"cross-check only\"",
            "use = \"borrowed\"",
            "use `borrowed`",
        ),
        (
            "use = \"values re-keyed\"",
            "use = \"values copied\"",
            "never copied",
        ),
    ] {
        let p = problems_of(&SOURCES.replace(from, to), SERIES, &row);
        assert!(p.iter().any(|x| x.contains(want)), "{to}: {p:#?}");
    }
    // a series is held to the same rules as a row
    let p = problems_of(SOURCES, &SERIES.replace("licence = \"facts\"\n", ""), &row);
    assert!(
        p.iter()
            .any(|x| x.contains("series.toml, l") && x.contains("no licence")),
        "{p:#?}"
    );
}

#[test]
fn the_loader_refuses_files_of_the_wrong_shape() {
    let meta = r#"source = ["std"], licence = "facts", verified = "unverified""#;
    let good = kind(meta);
    for (from, to, want) in [
        ("d = 1.0", "d = \"one\"", "`d` is not a number"),
        ("d = 1.0", "e = 1.0", "no value for `d`"),
        ("d = 1.0", "d = 1.0, e = 2.0", "`e` is not a column"),
        ("unit = \"mm\"", "unit = \"inch\"", "is in `inch`"),
        ("size = \"1\", ", "", "has no `size`"),
        (
            "length_series = \"l\"",
            "length_series = \"m\"",
            "no series `m`",
        ),
        (
            "lengths = \"series\"",
            "lengths = \"some\"",
            "`lengths` is `some`",
        ),
        ("group = \"Pins\"", "grup = \"Pins\"", "k.toml"),
    ] {
        let file = good.replace(from, to);
        assert_ne!(file, good, "{from}");
        let p = problems_of(SOURCES, SERIES, &file);
        assert!(p.iter().any(|x| x.contains(want)), "{to}: {p:#?}");
    }
    // a size twice
    let twice = good.replace(
        "rows = [ {",
        &format!("rows = [ {{ size = \"1\", d = 2.0, {meta} }}, {{"),
    );
    let p = problems_of(SOURCES, SERIES, &twice);
    assert!(p.iter().any(|x| x.contains("there twice")), "{p:#?}");
    // a series that falls
    let p = problems_of(SOURCES, &SERIES.replace("[1.0, 2.0]", "[2.0, 1.0]"), &good);
    assert!(p.iter().any(|x| x.contains("must rise")), "{p:#?}");
}

/// What `docs/CATALOGUE-DATA.md` must say: the allowed licences, and every source whose values
/// were copied under a licence (not re-keyed facts) by its id, with its licence.
#[test]
fn the_public_catalogue_data_page_names_the_allowed_licences_and_every_copied_source() {
    let page = fs::read_to_string(repo().join("docs/CATALOGUE-DATA.md")).expect("the page");
    for l in LICENCES {
        assert!(page.contains(&format!("`{l}`")), "the page names `{l}`");
    }
    for s in data::sources() {
        if s.usage == "values copied" {
            assert!(
                page.contains(&format!("`{}`", s.id)) && page.contains(&s.licence),
                "{} is copied under {} and must be credited on the page",
                s.id,
                s.licence
            );
        }
    }
    let notices = fs::read_to_string(repo().join("THIRD-PARTY-NOTICES.md")).unwrap();
    assert!(
        notices.contains("## Catalogue data") && notices.contains("docs/CATALOGUE-DATA.md"),
        "the notices point at the page"
    );
}

// ------------------------------------------------------------------ the generator kinds

#[test]
fn the_generator_kinds_compiled_in_keep_the_policy_and_name_their_formula_standard() {
    let (g, problems) = data::parse_generators(data::GENERATORS_FILE, data::data());
    assert!(problems.is_empty(), "{problems:#?}");
    assert_eq!(data::generators(), &g[..]);
    let ids: Vec<&str> = g.iter().map(|k| k.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "spur_gear",
            "helical_gear",
            "internal_gear",
            "rack",
            "compression_spring",
            "extension_spring",
            "torsion_spring",
            "sprocket"
        ]
    );
    for k in &g {
        // its first source is the standard it cites, whose formulas it applies
        let first = data::source(&k.provenance.source[0]).unwrap();
        assert_eq!(first.cites, k.standard, "{}", k.id);
        assert_eq!(first.usage, "formulas applied", "{}", k.id);
        // nothing is checked against a standard yet
        assert_eq!(k.provenance.status(), Verified::Unverified, "{}", k.id);
        assert!(
            ["Gears", "Springs", "Drives"].contains(&k.group.as_str()),
            "{}",
            k.id
        );
        for p in &k.params {
            assert!(!p.what.is_empty(), "{} {}", k.id, p.name);
        }
    }
    // the module series of ISO 54 is a re-keyed fact, cited on its own
    assert_eq!(data::source("iso54").unwrap().usage, "values re-keyed");
}

/// A generator file with one kind whose provenance is `meta` and one parameter `param`.
fn generator(meta: &str, param: &str) -> String {
    format!(
        r#"
[[generator]]
id = "g"
name = "A gear"
standard = "ISO 1"
group = "Gears"
{meta}
params = [ {param} ]
"#
    )
}

const PARAM: &str = r#"{ name = "teeth", unit = "", kind = "whole", default = 20.0, min = 6.0, max = 300.0, what = "teeth" }"#;
const META: &str = "source = [\"std\"]\nlicence = \"facts\"\nverified = \"unverified\"";

fn generator_problems(meta: &str, param: &str) -> Vec<String> {
    let (d, p) = data::parse(SOURCES, SERIES, &[]);
    assert!(p.is_empty(), "{p:#?}");
    data::parse_generators(&generator(meta, param), &d).1
}

#[test]
fn a_generator_is_held_to_the_rules_of_a_row_and_its_parameters_to_their_shape() {
    assert_eq!(generator_problems(META, PARAM), Vec::<String>::new());
    let bad = |meta: &str, param: &str, want: &str| {
        let p = generator_problems(meta, param);
        assert!(
            p.iter().any(|x| x.contains(want)),
            "{meta} {param}: wanted {want:?}, got {p:#?}"
        );
    };
    // provenance, as for a row
    bad(
        "licence = \"facts\"\nverified = \"unverified\"",
        PARAM,
        "no source",
    );
    bad(
        &META.replace("facts", "GPL-3.0-only"),
        PARAM,
        "may be shipped",
    );
    bad(
        &META.replace("\"std\"", "\"lib\""),
        PARAM,
        "cross-checking only",
    );
    bad(
        &META.replace("unverified", "human-checked"),
        PARAM,
        "without a note",
    );
    // parameters
    bad(
        META,
        &PARAM.replace("default = 20.0", "default = 2.0"),
        "not in 6 to 300",
    );
    bad(
        META,
        &PARAM.replace("unit = \"\"", "unit = \"inch\""),
        "unit `inch`",
    );
    bad(META, &PARAM.replace("whole", "fraction"), "kind `fraction`");
    bad(
        META,
        &PARAM.replace("default = 20.0", "default = 20.5"),
        "with a fraction",
    );
    bad(
        META,
        &PARAM.replace(", max = 300.0", ""),
        "needs `min` and `max`",
    );
    bad(
        META,
        &PARAM.replace("what = \"teeth\"", "what = \"\""),
        "says not what",
    );
    bad(META, &PARAM.replace("\"teeth\"", "\"Teeth\""), "lower-case");
    bad(META, &format!("{PARAM}, {PARAM}"), "there twice");
    let choice = r#"{ name = "hand", unit = "", kind = "choice", default = "up", choices = ["right", "left"], what = "hand" }"#;
    bad(META, choice, "not one of its choices");
    assert!(generator_problems(META, &choice.replace("\"up\"", "\"left\"")).is_empty());
}

// ------------------------------------------------------------------ P2: classes, aliases, checks

#[test]
fn the_property_classes_compiled_in_keep_the_policy_and_every_kind_names_known_ones() {
    let (c, problems) = data::parse_classes(data::CLASSES_FILE, data::data());
    assert!(problems.is_empty(), "{problems:#?}");
    assert_eq!(data::classes(), &c);
    assert_eq!(
        c.names(),
        [
            "4.6", "4.8", "5.6", "5.8", "6.8", "8.8", "9.8", "10.9", "12.9"
        ]
    );
    assert_eq!(
        data::source(&c.provenance.source[0]).unwrap().cites,
        "ISO 898-1"
    );
    // the class number says the nominal tensile strength (first number times 100) and the ratio
    // of yield to tensile strength (second number over 10), within the rounding of the standard
    for r in &c.rows {
        let (a, b) = r.class.split_once('.').unwrap();
        let (a, b): (f64, f64) = (a.parse().unwrap(), b.parse().unwrap());
        assert_eq!(r.rm_nominal, 100.0 * a, "{}", r.class);
        let ratio = r.yield_min / r.rm_min;
        assert!(
            (ratio - b / 10.0).abs() < 0.11,
            "{}: yield {} over tensile {} is {ratio}",
            r.class,
            r.yield_min,
            r.rm_min
        );
    }
    // 8.8 has a row up to M16 and one above
    assert_eq!(c.find("8.8", 16.0).unwrap().proof_stress, 580.0);
    assert_eq!(c.find("8.8", 20.0).unwrap().proof_stress, 600.0);
    assert!(c.find("8.8", 42.0).is_none(), "ISO 898-1 ends at M39");
    assert!(c.find("9.8", 20.0).is_none(), "9.8 is only up to M16");
    // nuts, washers and set screws name no class; the bolts and cap screws do
    for k in fasteners::kinds() {
        let classes = fasteners::property_classes(k.id);
        match k.group {
            "Nuts" | "Washers" => assert!(classes.is_empty(), "{}", k.id),
            _ if k.id.starts_with("iso402") => assert!(classes.is_empty(), "{}", k.id),
            _ => assert!(!classes.is_empty(), "{}", k.id),
        }
    }
}

#[test]
fn a_property_class_file_that_breaks_a_rule_is_refused() {
    let file = |meta: &str, row: &str| {
        format!(
            "{meta}\nclasses = [\n  {{ class = \"8.8\", d_from = 1.5, d_to = 16.0, {row} }},\n]\n"
        )
    };
    let good_meta = r#"source = ["iso898-1"]
licence = "facts"
verified = "unverified""#;
    let good_row = "rm_nominal = 800.0, rm_min = 800.0, yield_min = 640.0, proof_stress = 580.0";
    // against the registry only (no kinds that name classes)
    let registry = data::Data {
        sources: data::sources().to_vec(),
        ..data::Data::default()
    };
    let (c, p) = data::parse_classes(&file(good_meta, good_row), &registry);
    assert!(p.is_empty(), "{p:#?}");
    assert_eq!(c.rows.len(), 1);
    let (_, p) = data::parse_classes(
        &file(&good_meta.replace("facts", "GPL-2.0-only"), good_row),
        &registry,
    );
    assert!(p.iter().any(|x| x.contains("GPL-2.0-only")), "{p:#?}");
    let (_, p) = data::parse_classes(
        &file(
            good_meta,
            &good_row.replace("proof_stress = 580.0", "proof_stress = 700.0"),
        ),
        &registry,
    );
    assert!(p.iter().any(|x| x.contains("must rise")), "{p:#?}");
    let (_, p) = data::parse_classes(
        &file(good_meta, good_row).replace("d_to = 16.0", "d_to = 1.0"),
        &registry,
    );
    assert!(p.iter().any(|x| x.contains("range of diameters")), "{p:#?}");
    // against the program's kinds, which name 10.9 and others this one-class file lacks
    let (_, p) = data::parse_classes(&file(good_meta, good_row), data::data());
    assert!(
        p.iter()
            .any(|x| x.contains("property class `10.9` is not in")),
        "{p:#?}"
    );
}

/// Trade names are only ever search words, never part of a kind's name (Tux's decision 8).
const TRADE_NAMES: [&str; 9] = [
    "nyloc",
    "allen",
    "torx",
    "pozidriv",
    "phillips",
    "heli-coil",
    "seeger",
    "loctite",
    "circlip",
];

#[test]
fn aliases_are_search_words_only_and_trade_names_stay_out_of_kind_names() {
    let mut with_aliases = 0;
    for t in &data::data().tables {
        let name = t.name.to_lowercase();
        for w in TRADE_NAMES {
            assert!(!name.contains(w), "{}: the name {} has {w}", t.id, t.name);
        }
        for a in &t.aliases {
            assert!(!a.trim().is_empty() && a.len() <= 40, "{}: {a:?}", t.id);
        }
        if !t.aliases.is_empty() {
            with_aliases += 1;
        }
        // the API gives the same words
        let api = if fasteners::kind(&t.id).is_some() {
            fasteners::aliases(&t.id)
        } else {
            parts::aliases(&t.id)
        };
        assert_eq!(api, t.aliases.as_slice(), "{}", t.id);
    }
    assert!(with_aliases >= 29, "{with_aliases} kinds have aliases");
    // an older number of the same sizes is found as an alias
    assert!(fasteners::aliases("iso4762").iter().any(|a| a == "DIN 912"));
    assert!(
        fasteners::aliases("iso7093-1")
            .iter()
            .any(|a| a == "DIN 9021")
    );
}

#[test]
fn a_cross_checked_row_names_columns_of_its_table() {
    for t in &data::data().tables {
        for r in &t.rows {
            let p = &r.provenance;
            if p.status() != Verified::CrossChecked {
                continue;
            }
            // "<date>, the makers' comparison: s, k agree with ..."
            let list = p
                .checked
                .split_once(": ")
                .and_then(|(_, rest)| rest.split_once(" agree with"))
                .map(|(cols, _)| cols)
                .unwrap_or_else(|| panic!("{} {}: {}", t.id, r.size, p.checked));
            for c in list.split(", ") {
                assert!(
                    t.columns.iter().any(|x| x.name == c),
                    "{} {}: `{c}` is not a column",
                    t.id,
                    r.size
                );
            }
        }
    }
}
