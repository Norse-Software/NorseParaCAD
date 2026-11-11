//! `.sforge` and legacy reading: the rules, and every way a file can be wrong.
//! A bad file must give a clear error, never a panic and never half a document.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{make_zip, temp};
use serde_json::{Value, json};
use sf_core::model::{DocKind, Document};
use sf_io::legacy::{self, LEGACY_FORMAT};
use sf_io::{IoError, sforge};

fn sample() -> Document {
    let mut doc = Document::new(DocKind::Part);
    doc.model = serde_json::from_str::<Value>(
        r#"{"units":"mm","parameters":[{"name":"w","expression":"10","unit":"mm","comment":"","pinned":true}],
            "features":[{"id":1,"type":"extrude","name":"Boss"},{"id":2,"type":"hyperdrive","name":"Warp","coil":[3,1,2]}],
            "future_block":{"a":[1,2.50,1e-07],"b":null}}"#,
    )
    .unwrap()
    .as_object()
    .unwrap()
    .clone();
    doc.references = vec![json!({"path": "Base.sforge", "name": "Base"})];
    doc.extra.insert("views.json".into(), json!({"v": [1, 2]}));
    doc.unknown_members
        .insert("notes/readme.bin".into(), vec![0, 1, 2, 255]);
    doc.manifest_extra
        .insert("from_the_future".into(), json!({"keep": "me"}));
    doc.thumbnail = Some(vec![0x89, b'P', b'N', b'G', 1, 2, 3]);
    doc
}

fn manifest(schema: Value, format: &str, kind: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"format": format, "schema": schema, "type": kind, "units": "mm"}))
        .unwrap()
}

#[test]
fn everything_the_document_holds_comes_back() {
    let dir = temp("everything");
    let path = dir.join("a.sforge");
    let doc = sample();
    sforge::write(&path, &doc).unwrap();
    let back = sforge::read(&path, Some(DocKind::Part)).unwrap();
    assert_eq!(back, doc);
    assert_eq!(
        serde_json::to_string(&back.model).unwrap(),
        serde_json::to_string(&doc.model).unwrap()
    );
    assert_eq!(back.unknown_members["notes/readme.bin"], vec![0, 1, 2, 255]);
    assert_eq!(
        back.manifest_extra["from_the_future"],
        json!({"keep": "me"})
    );
}

#[test]
fn unknown_features_and_keys_are_kept_not_dropped() {
    let doc = sample();
    let features = doc.features();
    assert_eq!(features.len(), 2);
    assert_eq!(features[1].type_name, "hyperdrive");
    let table = doc.parameters();
    let mut doc2 = doc.clone();
    doc2.set_parameters(&table);
    assert_eq!(
        doc2.model["parameters"][0]["pinned"],
        json!(true),
        "unknown parameter key lost"
    );
    assert_eq!(doc2.model["future_block"], doc.model["future_block"]);
}

#[test]
fn numbers_keep_their_exact_text() {
    let dir = temp("numbers");
    let path = dir.join("n.sforge");
    sforge::write(&path, &sample()).unwrap();
    let back = sforge::read(&path, None).unwrap();
    let text = serde_json::to_string(&back.model["future_block"]).unwrap();
    assert_eq!(text, r#"{"a":[1,2.50,1e-07],"b":null}"#);
}

#[test]
fn a_newer_schema_is_refused_not_half_read() {
    let dir = temp("newer");
    let path = dir.join("n.sforge");
    make_zip(
        &path,
        &[
            ("manifest.json", &manifest(json!(2), sforge::FORMAT, "part")),
            ("model/document.json", b"{}"),
        ],
    );
    let err = sforge::read(&path, None).unwrap_err();
    assert!(
        matches!(err, IoError::NewerSchema { found: 2, .. }),
        "{err}"
    );
    assert!(err.to_string().contains("newer"), "{err}");
}

#[test]
fn every_kind_of_bad_file_gives_a_clear_error() {
    let dir = temp("bad");
    type Members = Vec<(&'static str, Vec<u8>)>;
    let cases: Vec<(&str, Members, &str)> = vec![
        (
            "wrongformat",
            vec![
                ("manifest.json", manifest(json!(1), "SOMETHING", "part")),
                ("model/document.json", b"{}".to_vec()),
            ],
            "does not read",
        ),
        (
            "noschema",
            vec![
                ("manifest.json", manifest(json!(0), sforge::FORMAT, "part")),
                ("model/document.json", b"{}".to_vec()),
            ],
            "no schema version",
        ),
        (
            "badtype",
            vec![
                ("manifest.json", manifest(json!(1), sforge::FORMAT, "sheet")),
                ("model/document.json", b"{}".to_vec()),
            ],
            "unknown document type",
        ),
        (
            "nomodel",
            vec![("manifest.json", manifest(json!(1), sforge::FORMAT, "part"))],
            "no model data",
        ),
        (
            "badmodel",
            vec![
                ("manifest.json", manifest(json!(1), sforge::FORMAT, "part")),
                ("model/document.json", b"{not json".to_vec()),
            ],
            "unreadable",
        ),
        (
            "badmanifest",
            vec![("manifest.json", b"[1,2".to_vec())],
            "unreadable",
        ),
        (
            "nomanifest",
            vec![("model/document.json", b"{}".to_vec())],
            "no manifest",
        ),
    ];
    for (name, members, wants) in cases {
        let path = dir.join(format!("{name}.sforge"));
        let refs: Vec<(&str, &[u8])> = members.iter().map(|(n, b)| (*n, b.as_slice())).collect();
        make_zip(&path, &refs);
        let err = sforge::read(&path, None).expect_err(name);
        assert!(err.to_string().contains(wants), "{name}: {err}");
    }
}

#[test]
fn files_that_are_not_archives_or_are_cut_short_do_not_panic() {
    let dir = temp("notzip");
    let text = dir.join("text.sforge");
    std::fs::write(&text, "hello").unwrap();
    assert!(matches!(
        sforge::read(&text, None).unwrap_err(),
        IoError::NotArchive { .. }
    ));
    let empty = dir.join("empty.sforge");
    std::fs::write(&empty, "").unwrap();
    assert!(matches!(
        sforge::read(&empty, None).unwrap_err(),
        IoError::NotArchive { .. }
    ));
    assert!(matches!(
        sforge::read(&dir.join("missing.sforge"), None).unwrap_err(),
        IoError::Io { .. }
    ));

    let whole = dir.join("whole.sforge");
    sforge::write(&whole, &sample()).unwrap();
    let bytes = std::fs::read(&whole).unwrap();
    for cut in [bytes.len() / 2, bytes.len() - 5, 30] {
        let short = dir.join(format!("cut{cut}.sforge"));
        std::fs::write(&short, &bytes[..cut]).unwrap();
        assert!(
            sforge::read(&short, None).is_err(),
            "cut at {cut} was accepted"
        );
    }
}

#[test]
fn the_wrong_kind_is_named() {
    let dir = temp("kind");
    let path = dir.join("p.sforge");
    sforge::write(&path, &sample()).unwrap();
    let err = sforge::read(&path, Some(DocKind::Assembly)).unwrap_err();
    assert!(
        err.to_string().contains("is a Part, not a Assembly"),
        "{err}"
    );
    assert_eq!(sforge::peek_kind(&path).unwrap(), DocKind::Part);
}

#[test]
fn a_failed_save_leaves_neither_debris_nor_damage() {
    let dir = temp("atomic");
    let good = dir.join("keep.sforge");
    sforge::write(&good, &sample()).unwrap();
    let before = std::fs::read(&good).unwrap();

    // the target is a folder: the swap cannot happen
    let blocked = dir.join("blocked.sforge");
    std::fs::create_dir(&blocked).unwrap();
    assert!(sforge::write(&blocked, &sample()).is_err());
    assert!(
        !dir.join("blocked.sforge.saving").exists(),
        "temporary file left behind"
    );

    // the folder is read-only: nothing can be written at all
    let ro = temp("atomic-ro");
    let target = ro.join("keep.sforge");
    sforge::write(&target, &sample()).unwrap();
    let kept = std::fs::read(&target).unwrap();
    let mut perms = std::fs::metadata(&ro).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o555);
    std::fs::set_permissions(&ro, perms.clone()).unwrap();
    let result = sforge::write(&target, &Document::new(DocKind::Cam));
    std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
    std::fs::set_permissions(&ro, perms).unwrap();
    assert!(
        result.is_err() || std::fs::read(&target).unwrap() != kept,
        "unreachable"
    );
    if result.is_err() {
        assert_eq!(
            std::fs::read(&target).unwrap(),
            kept,
            "the old file was damaged"
        );
    }
    assert_eq!(std::fs::read(&good).unwrap(), before);
}

#[test]
fn the_extension_is_added_once() {
    use std::path::Path;
    assert_eq!(
        sforge::with_extension(Path::new("a/b")),
        Path::new("a/b.sforge")
    );
    assert_eq!(
        sforge::with_extension(Path::new("a/b.sforge")),
        Path::new("a/b.sforge")
    );
    assert_eq!(
        sforge::with_extension(Path::new("a/b.SFORGE")),
        Path::new("a/b.SFORGE")
    );
    assert_eq!(
        sforge::with_extension(Path::new("a/b.pdat")),
        Path::new("a/b.pdat.sforge")
    );
}

// ------------------------------------------------------------------- legacy

fn legacy_manifest(version: u32, format: &str, kind: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"format": format, "version": version, "type": kind, "units": "in"}))
        .unwrap()
}

#[test]
fn legacy_files_are_checked_as_the_old_app_checked_them() {
    let dir = temp("legacy");
    let cases: Vec<(&str, Vec<u8>, &str)> = vec![
        (
            "newer",
            legacy_manifest(2, LEGACY_FORMAT, "part"),
            "newer version",
        ),
        (
            "zero",
            legacy_manifest(0, LEGACY_FORMAT, "part"),
            "no schema version",
        ),
        (
            "format",
            legacy_manifest(1, "OTHER", "part"),
            "does not read",
        ),
        (
            "kind",
            legacy_manifest(1, LEGACY_FORMAT, "sheet"),
            "unknown document type",
        ),
    ];
    for (name, manifest_bytes, wants) in cases {
        let path = dir.join(format!("{name}.pdat"));
        make_zip(
            &path,
            &[("manifest.json", &manifest_bytes), ("geometry.json", b"{}")],
        );
        let err = legacy::read(&path).expect_err(name);
        assert!(err.to_string().contains(wants), "{name}: {err}");
    }
    let good = dir.join("good.pdat");
    make_zip(
        &good,
        &[
            ("manifest.json", &legacy_manifest(1, LEGACY_FORMAT, "part")),
            ("geometry.json", br#"{"parameters":[]}"#),
        ],
    );
    let file = legacy::read(&good).unwrap();
    assert_eq!(file.document.units, "in");
    assert_eq!(file.migrated_from, None);
}

#[test]
fn the_oldest_plain_json_layout_is_migrated_forward() {
    let dir = temp("oldest");
    let path = dir.join("old.forge");
    std::fs::write(
        &path,
        r#"{"format":"forge-part","version":1,"units":"mm","features":[{"type":"extrude"}]}"#,
    )
    .unwrap();
    let file = legacy::read(&path).unwrap();
    assert_eq!(file.migrated_from, Some(0));
    let m = &file.document.model;
    assert!(!m.contains_key("format") && !m.contains_key("version"));
    assert_eq!(m["parameters"], json!([]));
    assert_eq!(m["hidden_planes"], json!([]));
    assert_eq!(m["origin_autohidden"], json!(false));
    assert_eq!(file.document.features().len(), 1);

    let wrong = dir.join("wrong.forge");
    std::fs::write(&wrong, r#"{"format":"something-else"}"#).unwrap();
    assert!(legacy::read(&wrong).is_err());
}
