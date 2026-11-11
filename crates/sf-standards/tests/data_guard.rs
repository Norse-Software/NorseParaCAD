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
    assert_eq!(d.tables.len(), 21, "the 21 kinds");
    let rows: usize = d.tables.iter().map(|t| t.rows.len()).sum();
    assert!(rows > 250, "{rows} rows");
    // every row says where it is from, and none is verified yet (all typed from memory, P0)
    for t in &d.tables {
        for r in &t.rows {
            assert!(!r.provenance.source.is_empty(), "{} {}", t.id, r.size);
            assert_eq!(r.provenance.status(), Verified::Unverified);
        }
    }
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
    assert!(fasteners::provenance("iso4017", "M14").is_none());
    assert!(parts::provenance("iso15", "6299").is_none());
    assert_eq!(
        data::summary(fasteners::provenance("iso4017", "M8").unwrap()),
        "ISO 4017 (values re-keyed)"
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
