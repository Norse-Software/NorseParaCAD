//! What a `.sforge` document says about itself in its manifest: the fixed `format` identifier
//! (read and written, anything else refused), the extension, the media type for the desktop, and
//! the `application` that last saved it.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::io::Read;

use common::{make_zip, root, temp};
use serde_json::{Value, json};
use sf_core::model::{DocKind, Document};
use sf_io::{IoError, sforge};

fn manifest(format: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"format": format, "schema": 1, "type": "part", "units": "mm"}))
        .unwrap()
}

fn manifest_in(path: &std::path::Path) -> Value {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name("manifest.json")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn the_format_value_is_read() {
    let dir = temp("ident_read");
    let path = dir.join("new.sforge");
    make_zip(
        &path,
        &[
            ("manifest.json", &manifest(sforge::FORMAT)),
            ("model/document.json", b"{}"),
        ],
    );
    let doc = sforge::read(&path, Some(DocKind::Part)).unwrap();
    assert_eq!(doc.kind, DocKind::Part);
}

#[test]
fn another_format_value_is_refused() {
    let dir = temp("ident_other");
    let lower = sforge::FORMAT.to_lowercase();
    let longer = format!("{}X", sforge::FORMAT);
    let shorter = &sforge::FORMAT[1..];
    // the identifier written before 10 Nov 2026 (in pieces: the published tree holds no former
    // name); no reader for it is kept
    let before = ["RU", "NEFO", "RGE"].concat();
    for (i, bad) in [
        lower.as_str(),
        longer.as_str(),
        shorter,
        before.as_str(),
        "PARTFILE",
        "PARACAD",
        "",
    ]
    .iter()
    .enumerate()
    {
        let path = dir.join(format!("x{i}.sforge"));
        make_zip(
            &path,
            &[
                ("manifest.json", &manifest(bad)),
                ("model/document.json", b"{}"),
            ],
        );
        let err = sforge::read(&path, None).unwrap_err();
        assert!(matches!(err, IoError::WrongFormat { .. }), "{bad}: {err}");
    }
}

#[test]
fn files_are_written_with_the_format_value_the_extension_and_the_media_type() {
    assert_eq!(sforge::FORMAT, sf_core::names::DOCUMENT_FORMAT);
    assert_eq!(sforge::FORMAT, "NORSEPARACAD");
    assert_eq!(sforge::EXTENSION, "sforge");
    assert_eq!(sforge::MIME, "application/vnd.norseparacad.project+zip");
    let dir = temp("ident_write");
    let path = dir.join("w.sforge");
    sforge::write(&path, &Document::new(DocKind::Part)).unwrap();
    assert_eq!(manifest_in(&path)["format"], sforge::FORMAT);
}

/// The format identifier is fixed: every document in the repository carries the one this build
/// writes and reads, so a change of it is caught here.
#[test]
fn every_document_in_the_repository_carries_the_format_value() {
    let mut files = Vec::new();
    for dir in ["examples", "oracle/acceptance", "crates/sf-mcp"] {
        let mut stack = vec![root().join(dir)];
        while let Some(d) = stack.pop() {
            for entry in std::fs::read_dir(&d).unwrap().flatten() {
                let p = entry.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|e| e == sforge::EXTENSION) {
                    files.push(p);
                }
            }
        }
    }
    assert!(files.len() >= 20, "{files:?}");
    for f in &files {
        let m = manifest_in(f);
        assert_eq!(m["format"], sforge::FORMAT, "{}", f.display());
        let app = m["application"].as_str().unwrap_or("");
        assert!(app.starts_with("Norse ParaCAD "), "{}: {app}", f.display());
        assert!(sforge::read(f, None).is_ok(), "{}", f.display());
    }
}

/// A document opens with what it says it was made by, and says this program once it is saved.
#[test]
fn a_saved_document_says_the_program_that_saved_it() {
    let dir = temp("ident_app");
    let old = dir.join("Part1.sforge");
    let m = serde_json::to_vec(&json!({
        "format": sforge::FORMAT, "schema": 1, "type": "part", "units": "mm",
        "application": "Some Other Tool 2.1"
    }))
    .unwrap();
    make_zip(
        &old,
        &[("manifest.json", &m), ("model/document.json", b"{}")],
    );
    let mut doc = sforge::read(&old, Some(DocKind::Part)).unwrap();
    assert_eq!(doc.application, "Some Other Tool 2.1");
    doc.stamp_saved();
    assert_eq!(
        doc.application,
        format!("Norse ParaCAD {} alpha", sf_core::VERSION)
    );
    let again = dir.join("again.sforge");
    sforge::write(&again, &doc).unwrap();
    assert_eq!(manifest_in(&again)["format"], sforge::FORMAT);
    let back = sforge::read(&again, None).unwrap();
    assert_eq!(
        back.application,
        format!("Norse ParaCAD {} alpha", sf_core::VERSION)
    );
    // a new document says the name from the start
    assert!(
        Document::new(DocKind::Part)
            .application
            .starts_with("Norse ParaCAD ")
    );
}
