#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The file commands: open, convert, save, and the rules about where a file may
//! be written.

mod common;

use common::{make_zip, root, temp};
use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn setup(project: &std::path::Path) -> (CommandRegistry, Session) {
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    let mut s = Session::new();
    s.project_dir = Some(project.to_path_buf());
    (r, s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn copy_example(to: &std::path::Path, name: &str) -> String {
    let from = root().join("oracle/examples").join(name);
    let file = std::path::Path::new(name).file_name().unwrap().to_owned();
    std::fs::copy(&from, to.join(&file)).unwrap();
    file.to_string_lossy().into_owned()
}

#[test]
fn an_old_document_opens_converted_and_counts_as_unsaved() {
    let dir = temp("open-old");
    let file = copy_example(&dir, "excavator/Boom.pdat");
    let (r, mut s) = setup(&dir);
    let opened = run(&r, &mut s, "document.open", json!({"path": file}));
    assert_eq!(opened["ok"], json!(true), "{opened}");
    assert_eq!(opened["result"]["doc"], "doc1");
    assert_eq!(opened["result"]["kind"], "part");
    assert_eq!(opened["result"]["converted_from_old_format"], json!(true));
    assert_eq!(opened["result"]["features"], 15);

    let info = run(&r, &mut s, "document.info", json!({}))["result"].clone();
    assert_eq!(
        info["dirty"],
        json!(true),
        "it has no Norse ParaCAD file yet"
    );
    assert_eq!(info["path"], Value::Null);
    assert_eq!(info["features"].as_array().unwrap().len(), 15);
    assert_eq!(info["features"][0]["type"], "sketch");
    let none = run(&r, &mut s, "document.save", json!({}));
    assert_eq!(none["error"]["code"], "no_path");
}

#[test]
fn a_saved_document_reads_back_the_same_and_is_clean() {
    let dir = temp("save");
    let file = copy_example(&dir, "excavator/Boom.pdat");
    let (r, mut s) = setup(&dir);
    run(&r, &mut s, "document.open", json!({"path": file}));
    let saved = run(&r, &mut s, "document.save", json!({"path": "boom"}));
    assert_eq!(saved["ok"], json!(true), "{saved}");
    let path = dir.join("boom.sforge");
    assert!(path.exists(), "the extension was added");
    assert_eq!(saved["result"]["path"], path.display().to_string());
    let info = run(&r, &mut s, "document.info", json!({}))["result"].clone();
    assert_eq!(info["dirty"], json!(false));
    assert_eq!(info["path"], path.display().to_string());

    // opened again it is the same document, and not converted
    let again = run(&r, &mut s, "document.open", json!({"path": "boom.sforge"}));
    assert_eq!(again["result"]["converted_from_old_format"], json!(false));
    assert_eq!(again["result"]["doc"], "doc2");
    let a = s.entry(Some("doc1")).unwrap().1.doc.clone();
    let b = s.entry(Some("doc2")).unwrap().1.doc.clone();
    assert_eq!(a.model, b.model);
    assert_eq!((a.units, a.kind), (b.units, b.kind));
    // saving again to the same file needs no `overwrite`
    assert_eq!(
        run(&r, &mut s, "document.save", json!({"doc": "doc2"}))["ok"],
        json!(true)
    );
}

#[test]
fn saving_never_replaces_another_file_by_accident() {
    let dir = temp("overwrite");
    let file = copy_example(&dir, "excavator/Boom.pdat");
    std::fs::write(dir.join("taken.sforge"), b"precious").unwrap();
    let (r, mut s) = setup(&dir);
    run(&r, &mut s, "document.open", json!({"path": file}));
    let refused = run(&r, &mut s, "document.save", json!({"path": "taken.sforge"}));
    assert_eq!(refused["error"]["code"], "file_exists");
    assert_eq!(
        std::fs::read(dir.join("taken.sforge")).unwrap(),
        b"precious"
    );
    let allowed = run(
        &r,
        &mut s,
        "document.save",
        json!({"path": "taken.sforge", "overwrite": true}),
    );
    assert_eq!(allowed["ok"], json!(true));
    assert_ne!(
        std::fs::read(dir.join("taken.sforge")).unwrap(),
        b"precious"
    );
}

#[test]
fn files_are_not_written_outside_the_project_folder() {
    let dir = temp("outside");
    let file = copy_example(&dir, "excavator/Boom.pdat");
    let (r, mut s) = setup(&dir);
    run(&r, &mut s, "document.open", json!({"path": file}));
    for path in ["../escape", "/tmp/escape-from-sf", "sub/../../escape"] {
        let e = run(&r, &mut s, "document.save", json!({"path": path}));
        assert_eq!(e["error"]["code"], "outside_project", "{path}: {e}");
    }
    assert!(!dir.parent().unwrap().join("escape.sforge").exists());
    // a document that came from a file outside cannot be saved back there either
    let elsewhere = temp("elsewhere");
    let mut s2 = Session::new();
    s2.project_dir = Some(dir.clone());
    let doc = sf_io::legacy::read(&root().join("oracle/examples/excavator/Boom.pdat"))
        .unwrap()
        .document;
    let out = elsewhere.join("away.sforge");
    sf_io::sforge::write(&out, &doc).unwrap();
    run(
        &r,
        &mut s2,
        "document.open",
        json!({"path": out.display().to_string()}),
    );
    let back = run(&r, &mut s2, "document.save", json!({}));
    assert_eq!(back["error"]["code"], "outside_project", "{back}");
}

#[test]
fn files_that_cannot_be_opened_say_why() {
    let dir = temp("bad-open");
    std::fs::write(dir.join("notes.txt"), b"hello").unwrap();
    std::fs::write(dir.join("junk.sforge"), b"not a zip").unwrap();
    make_zip(&dir.join("empty.sforge"), &[("readme.txt", b"x")]);
    let (r, mut s) = setup(&dir);
    let code = |path: &str, s: &mut Session| {
        run(&r, s, "document.open", json!({"path": path}))["error"]["code"].clone()
    };
    assert_eq!(code("missing.sforge", &mut s), "file_not_found");
    assert_eq!(code("notes.txt", &mut s), "unsupported_format");
    assert_eq!(code("junk.sforge", &mut s), "unreadable_file");
    assert_eq!(code("empty.sforge", &mut s), "unreadable_file");
    assert_eq!(code("", &mut s), "invalid_input");
    assert!(s.ids().is_empty(), "nothing was left open");
}

#[test]
fn a_document_outside_the_project_can_be_read() {
    let dir = temp("read-anywhere");
    let (r, mut s) = setup(&dir);
    let example = root().join("oracle/examples/excavator/Boom.pdat");
    let opened = run(
        &r,
        &mut s,
        "document.open",
        json!({"path": example.display().to_string()}),
    );
    assert_eq!(opened["ok"], json!(true), "{opened}");
}

#[test]
fn a_file_that_cannot_be_written_is_a_file_error_and_leaves_the_document_unsaved() {
    let dir = temp("no-folder");
    let file = copy_example(&dir, "excavator/Boom.pdat");
    let (r, mut s) = setup(&dir);
    run(&r, &mut s, "document.open", json!({"path": file}));
    let e = run(
        &r,
        &mut s,
        "document.save",
        json!({"path": "no/such/folder/x"}),
    );
    assert_eq!(e["error"]["code"], "file_error", "{e}");
    let info = run(&r, &mut s, "document.info", json!({}))["result"].clone();
    assert_eq!(info["dirty"], json!(true));
    assert_eq!(info["path"], Value::Null);
}

#[test]
fn a_file_from_a_newer_version_says_to_update() {
    let dir = temp("newer");
    let manifest = format!(
        r#"{{"format": "{}", "schema": 999, "type": "part", "units": "mm"}}"#,
        sf_io::sforge::FORMAT
    );
    make_zip(
        &dir.join("future.sforge"),
        &[
            ("manifest.json", manifest.as_bytes()),
            ("model/document.json", b"{}"),
        ],
    );
    let (r, mut s) = setup(&dir);
    let e = run(
        &r,
        &mut s,
        "document.open",
        json!({"path": "future.sforge"}),
    );
    assert_eq!(e["error"]["code"], "newer_file", "{e}");
    assert!(e["error"]["message"].as_str().unwrap().contains("Update"));
}

#[test]
fn an_old_assembly_opened_from_a_folder_still_finds_its_parts_from_the_project_folder() {
    use sf_core::command::{CommandRegistry, register_core};
    use sf_core::session::Session;
    let project = std::env::temp_dir().join(format!("sf-io-legacy-asm-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    let from = project.join("old/excavator");
    std::fs::create_dir_all(&from).unwrap();
    let examples =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../oracle/examples/plywood-tote");
    for f in std::fs::read_dir(&examples).unwrap() {
        let f = f.unwrap();
        std::fs::copy(f.path(), from.join(f.file_name())).unwrap();
    }
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    let mut s = Session::new();
    s.project_dir = Some(project.clone());
    let v = r
        .call(
            &mut s,
            "document.open",
            serde_json::json!({"path": "old/excavator/Tote.adat"}),
        )
        .0;
    assert_eq!(v["ok"], true, "{v}");
    let entry = s.entry(None).unwrap().1;
    let first = &entry.doc.model["occurrences"][0]["ref"]["path"];
    assert_eq!(
        first, "old/excavator/Base.pdat",
        "found from the project folder, as it was from its own"
    );
    assert_eq!(entry.doc.references[0]["path"], "old/excavator/Base.pdat");
    let _ = std::fs::remove_dir_all(&project);
}
