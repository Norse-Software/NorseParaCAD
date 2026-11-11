#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Pack and Go, references, read-only documents, the log of changes in the file and numbered
//! revisions: the file mechanics, on documents made by the test (the real geometry, with volumes
//! and parts lists, is in sf-assembly's `file_management` test).

mod common;

use std::path::{Path, PathBuf};

use common::temp;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandKind, CommandRegistry, Output, register_core};
use sf_core::model::{DocKind, Document};
use sf_core::session::Session;
use sf_io::refs;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetInput {
    key: String,
    value: Value,
}

fn registry() -> CommandRegistry {
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    r.add(
        "test",
        "test.set",
        CommandKind::Write,
        "Set a key in the model.",
        |s: &mut Session, i: SetInput| {
            s.document_mut(None)?.model.insert(i.key, i.value);
            Ok(Output::new(json!({})))
        },
    );
    r
}

fn setup(dir: &Path) -> (CommandRegistry, Session) {
    let r = registry();
    let mut s = Session::new();
    s.project_dir = Some(dir.to_path_buf());
    (r, s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn code(v: &Value) -> &str {
    assert_eq!(v["ok"], json!(false), "{v}");
    v["error"]["code"].as_str().unwrap()
}

fn write_doc(path: &Path, doc: &Document) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    sf_io::sforge::write(path, doc).unwrap();
}

fn part(path: &Path, marker: i64) {
    let mut d = Document::new(DocKind::Part);
    d.model.insert("features".into(), json!([]));
    d.model.insert("marker".into(), json!(marker));
    write_doc(path, &d);
}

/// A part that imports a body and reads a parameter file.
fn importing_part(path: &Path, body: &str, params: &str) {
    let mut d = Document::new(DocKind::Part);
    d.model.insert(
        "features".into(),
        json!([{"id": 1, "type": "import", "name": "Imported", "path": body}]),
    );
    d.model.insert(
        "parameters".into(),
        json!([{"name": "t", "expression": "2", "unit": "mm", "comment": "",
                "link": {"file": params, "name": "t", "kind": "file"}}]),
    );
    write_doc(path, &d);
}

fn assembly(path: &Path, parts: &[&str]) {
    let mut d = Document::new(DocKind::Assembly);
    let occ: Vec<Value> = parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            json!({"id": i + 1, "name": format!("p:{}", i + 1),
                   "ref": {"path": p, "name": Path::new(p).file_name().unwrap().to_str().unwrap()}})
        })
        .collect();
    d.model.insert("occurrences".into(), json!(occ));
    d.references = occ
        .iter()
        .map(|o| json!({"path": o["ref"]["path"], "name": o["ref"]["name"]}))
        .collect();
    write_doc(path, &d);
}

fn drawing(path: &Path, model: &str) {
    let mut d = Document::new(DocKind::Drawing);
    d.model.insert(
        "sheets".into(),
        json!([{"name": "S1", "views": [{"kind": "base", "ref": {"path": model, "name": "x"}}]}]),
    );
    write_doc(path, &d);
}

fn read(path: &Path) -> Document {
    sf_io::sforge::read(path, None).unwrap()
}

/// Every file a document names, resolved from where the document is, with whether it is there.
fn resolved(path: &Path) -> Vec<(PathBuf, bool)> {
    let doc = read(path);
    let base = path.parent().unwrap();
    refs::slots(&doc)
        .iter()
        .map(|s| {
            let p = refs::resolve(base, &s.path);
            let e = p.is_file();
            (p, e)
        })
        .collect()
}

/// A project with the pieces in different folders:
/// `top` (assembly, in `a/`) places `sub` (assembly, in `b/`) and `loose` (a part, in `c/`);
/// `sub` places `bolt` twice and `bracket` (in `c/`); `bracket` imports a STEP body and links
/// a parameter file, both in `d/`.
fn project(name: &str) -> (PathBuf, CommandRegistry, Session) {
    let dir = temp(name);
    part(&dir.join("c/loose.sforge"), 1);
    part(&dir.join("c/bolt.sforge"), 2);
    importing_part(
        &dir.join("c/bracket.sforge"),
        "../d/body.step",
        "../d/shared.sfparams",
    );
    std::fs::create_dir_all(dir.join("d")).unwrap();
    std::fs::write(dir.join("d/body.step"), b"ISO-10303-21; fake body").unwrap();
    std::fs::write(dir.join("d/shared.sfparams"), br#"{"parameters": []}"#).unwrap();
    assembly(
        &dir.join("b/sub.sforge"),
        &[
            "../c/bolt.sforge",
            "../c/bolt.sforge",
            "../c/bracket.sforge",
        ],
    );
    assembly(
        &dir.join("a/top.sforge"),
        &["../b/sub.sforge", "../c/loose.sforge"],
    );
    let (r, s) = setup(&dir);
    (dir, r, s)
}

fn open(r: &CommandRegistry, s: &mut Session, path: &str) -> String {
    ok(&run(r, s, "document.open", json!({"path": path})))["doc"]
        .as_str()
        .unwrap()
        .to_owned()
}

// ------------------------------------------------------------------ references

#[test]
fn the_references_are_listed_once_each_with_whether_they_are_there() {
    let (dir, r, mut s) = project("refs-list");
    assembly(
        &dir.join("a/mixed.sforge"),
        &["../c/bolt.sforge", "../c/bolt.sforge", "../c/gone.sforge"],
    );
    open(&r, &mut s, "a/mixed.sforge");
    let list = run(&r, &mut s, "document.references", json!({}));
    let refs = ok(&list)["references"].as_array().unwrap();
    assert_eq!(refs.len(), 2, "{list}");
    assert_eq!(refs[0]["path"], "../c/bolt.sforge");
    assert_eq!(refs[0]["uses"], 2);
    assert_eq!(refs[0]["exists"], true);
    let bytes = std::fs::metadata(dir.join("c/bolt.sforge")).unwrap().len();
    assert_eq!(refs[0]["bytes"], bytes);
    assert_eq!(
        refs[0]["resolved"],
        dir.join("c/bolt.sforge").display().to_string()
    );
    assert_eq!(refs[0]["kinds"], json!(["part"]));
    let modified = refs[0]["modified"].as_str().unwrap();
    assert!(
        modified.starts_with("20") && modified.ends_with("+00:00"),
        "{modified}"
    );
    assert_eq!(refs[1]["exists"], false);
    assert_eq!(refs[1]["modified"], Value::Null);
    assert_eq!(
        (ok(&list)["missing"].as_i64(), ok(&list)["changed"].as_i64()),
        (Some(1), Some(0))
    );
}

#[test]
fn every_kind_of_document_names_its_files() {
    let (dir, r, mut s) = project("refs-kinds");
    open(&r, &mut s, "c/bracket.sforge");
    let list = run(&r, &mut s, "document.references", json!({}));
    let kinds: Vec<_> = ok(&list)["references"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| {
            (
                x["path"].as_str().unwrap().to_owned(),
                x["kinds"][0].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(
        kinds,
        [
            ("../d/body.step".to_owned(), "import".to_owned()),
            (
                "../d/shared.sfparams".to_owned(),
                "parameter file".to_owned()
            )
        ]
    );
    drawing(&dir.join("a/sheet.sforge"), "../c/loose.sforge");
    open(&r, &mut s, "a/sheet.sforge");
    let list = run(&r, &mut s, "document.references", json!({}));
    assert_eq!(
        ok(&list)["references"][0]["kinds"],
        json!(["drawing model"])
    );
    assert_eq!(ok(&list)["references"][0]["exists"], true);
}

#[test]
fn a_file_changed_on_the_disk_is_noticed_and_update_reads_it_again() {
    let (dir, r, mut s) = project("refs-update");
    let id = open(&r, &mut s, "b/sub.sforge");
    assert_eq!(
        ok(&run(&r, &mut s, "document.references", json!({})))["changed"],
        0
    );
    let generation = s.entry(Some(&id)).unwrap().1.generation;
    std::thread::sleep(std::time::Duration::from_millis(20));
    part(&dir.join("c/bolt.sforge"), 99);
    let list = run(&r, &mut s, "document.references", json!({}));
    assert_eq!(ok(&list)["changed"], 1, "{list}");
    let changed: Vec<_> = ok(&list)["references"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|x| x["changed"] == true)
        .map(|x| x["path"].as_str().unwrap())
        .collect();
    assert_eq!(changed, ["../c/bolt.sforge"]);
    let updated = run(&r, &mut s, "document.update_references", json!({}));
    assert_eq!(ok(&updated)["updated"], 1, "{updated}");
    assert_eq!(ok(&updated)["changed"][0]["path"], "../c/bolt.sforge");
    // the document rebuilds against the new file (a new generation) but is not called changed
    let e = s.entry(Some(&id)).unwrap().1;
    assert!(e.generation != generation && !e.dirty());
    // and now nothing is new
    assert_eq!(
        ok(&run(&r, &mut s, "document.references", json!({})))["changed"],
        0
    );
    assert_eq!(
        ok(&run(&r, &mut s, "document.update_references", json!({})))["updated"],
        0
    );
}

#[test]
fn a_reference_can_be_swapped_for_another_file_in_one_undo_step() {
    let (dir, r, mut s) = project("refs-replace");
    part(&dir.join("c/bolt2.sforge"), 3);
    let id = open(&r, &mut s, "b/sub.sforge");
    let done = run(
        &r,
        &mut s,
        "document.replace_reference",
        json!({"old": "../c/bolt.sforge", "new": "c/bolt2.sforge"}),
    );
    assert_eq!(ok(&done)["replaced"], 2, "{done}");
    assert_eq!(ok(&done)["new"], "../c/bolt2.sforge");
    let model = &s.entry(Some(&id)).unwrap().1.doc;
    assert_eq!(
        model.model["occurrences"][0]["ref"]["path"],
        "../c/bolt2.sforge"
    );
    assert_eq!(model.model["occurrences"][0]["ref"]["name"], "bolt2.sforge");
    assert_eq!(
        model.model["occurrences"][2]["ref"]["path"], "../c/bracket.sforge",
        "others are left alone"
    );
    assert_eq!(model.references[1]["name"], "bolt2.sforge");
    assert_eq!(
        ok(&run(&r, &mut s, "document.history", json!({})))["entries"][0]["c"],
        "document.replace_reference"
    );
    // saved and read back, the new file is the one it finds
    ok(&run(&r, &mut s, "document.save", json!({})));
    assert!(
        resolved(&dir.join("b/sub.sforge"))
            .iter()
            .all(|(_, there)| *there)
    );
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert_eq!(
        s.entry(Some(&id)).unwrap().1.doc.model["occurrences"][0]["ref"]["path"],
        "../c/bolt.sforge"
    );
}

#[test]
fn a_swap_that_makes_no_sense_is_refused_and_says_why() {
    let (dir, r, mut s) = project("refs-replace-bad");
    open(&r, &mut s, "b/sub.sforge");
    let nothing = run(
        &r,
        &mut s,
        "document.replace_reference",
        json!({"old": "../c/nowhere.sforge", "new": "c/loose.sforge"}),
    );
    assert_eq!(code(&nothing), "no_such_reference");
    assert!(
        nothing["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("../c/bracket.sforge")
    );
    let missing = run(
        &r,
        &mut s,
        "document.replace_reference",
        json!({"old": "../c/bolt.sforge", "new": "c/absent.sforge"}),
    );
    assert_eq!(code(&missing), "file_not_found");
    let wrong = run(
        &r,
        &mut s,
        "document.replace_reference",
        json!({"old": "../c/bolt.sforge", "new": "d/body.step"}),
    );
    assert_eq!(code(&wrong), "different_kind");
    drawing(&dir.join("c/drawn.sforge"), "loose.sforge");
    let drawn = run(
        &r,
        &mut s,
        "document.replace_reference",
        json!({"old": "../c/bolt.sforge", "new": "c/drawn.sforge"}),
    );
    assert_eq!(code(&drawn), "different_kind");
    // a read-only document keeps its references
    ok(&run(
        &r,
        &mut s,
        "document.set_read_only",
        json!({"read_only": true}),
    ));
    let locked = run(
        &r,
        &mut s,
        "document.replace_reference",
        json!({"old": "../c/bolt.sforge", "new": "c/loose.sforge"}),
    );
    assert_eq!(code(&locked), "read_only");
}

// --------------------------------------------------------------------- pack

fn packed_bytes(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    fn walk(base: &Path, at: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        for e in std::fs::read_dir(at).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                out.push((
                    p.strip_prefix(base).unwrap().display().to_string(),
                    std::fs::read(&p).unwrap(),
                ));
            }
        }
    }
    walk(dir, dir, &mut out);
    out.sort();
    out
}

#[test]
fn pack_brings_everything_the_document_needs_and_the_folder_opens_elsewhere() {
    let (dir, r, mut s) = project("pack");
    let before = packed_bytes(&dir);
    open(&r, &mut s, "a/top.sforge");
    let packed = run(&r, &mut s, "document.pack", json!({"to_folder": "out"}));
    let res = ok(&packed);
    // top, sub, loose, bolt, bracket, body.step, shared.sfparams
    assert_eq!(res["count"], 7, "{packed}");
    assert_eq!(
        res["document"],
        dir.join("out/a/top.sforge").display().to_string()
    );
    // the originals were not touched
    let after: Vec<_> = packed_bytes(&dir)
        .into_iter()
        .filter(|(n, _)| !n.starts_with("out/"))
        .collect();
    assert_eq!(before, after);
    // the structure was kept below the common folder
    for f in [
        "a/top.sforge",
        "b/sub.sforge",
        "c/loose.sforge",
        "c/bolt.sforge",
        "c/bracket.sforge",
        "d/body.step",
        "d/shared.sfparams",
    ] {
        assert!(
            dir.join("out").join(f).is_file(),
            "{f} is not in the folder"
        );
    }
    // raw files are copied as they are
    assert_eq!(
        std::fs::read(dir.join("out/d/body.step")).unwrap(),
        b"ISO-10303-21; fake body"
    );
    // every reference of every packed document is found from the packed folder
    for f in ["a/top.sforge", "b/sub.sforge", "c/bracket.sforge"] {
        let found = resolved(&dir.join("out").join(f));
        assert!(
            !found.is_empty()
                && found
                    .iter()
                    .all(|(p, there)| *there && p.starts_with(dir.join("out"))),
            "{f}: {found:?}"
        );
    }
    // the whole folder moved somewhere else still opens, with the same references
    let elsewhere = temp("pack-elsewhere");
    let moved = elsewhere.join("delivered");
    copy_dir(&dir.join("out"), &moved);
    std::fs::remove_dir_all(&dir).unwrap();
    for f in ["a/top.sforge", "b/sub.sforge", "c/bracket.sforge"] {
        assert!(
            resolved(&moved.join(f))
                .iter()
                .all(|(p, there)| *there && p.starts_with(&moved)),
            "{f}"
        );
    }
    let doc = read(&moved.join("a/top.sforge"));
    assert_eq!(doc.references[0]["path"], "../b/sub.sforge");
    assert_eq!(doc.references[1]["name"], "loose.sforge");
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        if e.path().is_dir() {
            copy_dir(&e.path(), &to.join(e.file_name()));
        } else {
            std::fs::copy(e.path(), to.join(e.file_name())).unwrap();
        }
    }
}

#[test]
fn flat_packing_puts_every_file_in_one_folder_and_numbers_clashing_names() {
    let (dir, r, mut s) = project("pack-flat");
    // two different parts called the same, in different folders
    part(&dir.join("e/bolt.sforge"), 77);
    assembly(
        &dir.join("a/two.sforge"),
        &["../c/bolt.sforge", "../e/bolt.sforge"],
    );
    open(&r, &mut s, "a/two.sforge");
    let packed = run(
        &r,
        &mut s,
        "document.pack",
        json!({"to_folder": "flat", "flat": true}),
    );
    assert_eq!(ok(&packed)["count"], 3, "{packed}");
    let mut names: Vec<_> = std::fs::read_dir(dir.join("flat"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["bolt.sforge", "bolt_2.sforge", "two.sforge"]);
    let found = resolved(&dir.join("flat/two.sforge"));
    assert!(
        found
            .iter()
            .all(|(p, there)| *there && p.parent() == Some(&dir.join("flat")))
    );
    // each reference got its own file: the markers tell which is which
    let markers: Vec<i64> = found
        .iter()
        .map(|(p, _)| read(p).model["marker"].as_i64().unwrap())
        .collect();
    assert_eq!(markers, [2, 77]);
}

#[test]
fn a_document_that_was_never_saved_is_packed_with_the_name_it_is_given() {
    let (dir, r, mut s) = project("pack-unsaved");
    let mut d = Document::new(DocKind::Assembly);
    d.model.insert("occurrences".into(), json!([{"id": 1, "name": "p:1", "ref": {"path": "c/loose.sforge", "name": "loose.sforge"}}]));
    s.add_document(d, None);
    let packed = run(
        &r,
        &mut s,
        "document.pack",
        json!({"to_folder": "fresh", "name": "design"}),
    );
    assert_eq!(
        ok(&packed)["document"],
        dir.join("fresh/design.sforge").display().to_string(),
        "{packed}"
    );
    assert!(
        resolved(&dir.join("fresh/design.sforge"))
            .iter()
            .all(|(_, there)| *there)
    );
}

#[test]
fn pack_refuses_what_would_do_harm_and_says_what_to_do() {
    let (dir, r, mut s) = project("pack-refuse");
    assembly(
        &dir.join("a/broken.sforge"),
        &["../c/bolt.sforge", "../c/gone.sforge"],
    );
    open(&r, &mut s, "a/broken.sforge");
    let missing = run(&r, &mut s, "document.pack", json!({"to_folder": "p1"}));
    assert_eq!(code(&missing), "missing_references");
    assert!(
        missing["error"]["message"]
            .as_str()
            .unwrap()
            .contains("gone.sforge")
    );
    assert!(
        !dir.join("p1").exists(),
        "nothing is written when it is refused"
    );
    // allowed: the missing one keeps pointing where it did
    let lenient = run(
        &r,
        &mut s,
        "document.pack",
        json!({"to_folder": "p2", "allow_missing": true}),
    );
    assert_eq!(ok(&lenient)["missing"].as_array().unwrap().len(), 1);
    assert!(
        lenient["warnings"][0]
            .as_str()
            .unwrap()
            .contains("not found")
    );
    let doc = read(&dir.join("p2/a/broken.sforge"));
    assert_eq!(
        doc.model["occurrences"][1]["ref"]["path"],
        dir.join("c/gone.sforge").display().to_string()
    );
    // a folder that has things in it
    let busy = run(
        &r,
        &mut s,
        "document.pack",
        json!({"to_folder": "p2", "allow_missing": true}),
    );
    assert_eq!(code(&busy), "folder_not_empty");
    ok(&run(
        &r,
        &mut s,
        "document.pack",
        json!({"to_folder": "p2", "allow_missing": true, "overwrite": true}),
    ));
    // on top of the originals
    open(&r, &mut s, "a/top.sforge");
    let same = run(
        &r,
        &mut s,
        "document.pack",
        json!({"to_folder": "a", "flat": true, "overwrite": true}),
    );
    assert_eq!(code(&same), "same_folder");
    // outside the project
    let outside = run(
        &r,
        &mut s,
        "document.pack",
        json!({"to_folder": "../../elsewhere"}),
    );
    assert_eq!(code(&outside), "outside_project");
}

#[test]
fn only_the_kinds_asked_for_are_brought_along() {
    let (dir, r, mut s) = project("pack-include");
    open(&r, &mut s, "c/bracket.sforge");
    let packed = run(
        &r,
        &mut s,
        "document.pack",
        json!({"to_folder": "some", "include": ["import"]}),
    );
    assert_eq!(ok(&packed)["count"], 2, "{packed}");
    assert!(dir.join("some/d/body.step").is_file() && !dir.join("some/d/shared.sfparams").exists());
    let doc = read(&dir.join("some/c/bracket.sforge"));
    assert_eq!(doc.model["features"][0]["path"], "../d/body.step");
    // the one left out still points at the original
    assert_eq!(
        doc.model["parameters"][0]["link"]["file"],
        dir.join("d/shared.sfparams").display().to_string()
    );
}

// -------------------------------------------------------------- read-only

#[test]
fn a_read_only_document_is_not_saved_but_a_copy_can_be() {
    let (dir, r, mut s) = project("readonly-save");
    let id = open(&r, &mut s, "c/loose.sforge");
    ok(&run(
        &r,
        &mut s,
        "test.set",
        json!({"key": "marker", "value": 5}),
    ));
    // set while it has unsaved changes: those cannot be saved any more
    ok(&run(
        &r,
        &mut s,
        "document.set_read_only",
        json!({"read_only": true}),
    ));
    let refused = run(&r, &mut s, "document.save", json!({}));
    assert_eq!(code(&refused), "read_only");
    assert!(
        refused["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("Save a copy")
    );
    assert_eq!(read(&dir.join("c/loose.sforge")).model["marker"], 1);
    let other_name = run(&r, &mut s, "document.save", json!({"path": "c/other"}));
    assert_eq!(code(&other_name), "read_only");
    let copy = run(&r, &mut s, "document.save_copy", json!({"path": "c/copy"}));
    assert_eq!(
        ok(&copy)["copy"],
        dir.join("c/copy.sforge").display().to_string(),
        "{copy}"
    );
    let copied = read(&dir.join("c/copy.sforge"));
    assert_eq!(copied.model["marker"], 5);
    assert!(!copied.is_read_only(), "the copy can be edited");
    // the document is still the original file
    assert_eq!(
        s.entry(Some(&id)).unwrap().1.path.as_deref(),
        Some(dir.join("c/loose.sforge").as_path())
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "document.save_copy",
            json!({"path": "c/loose"})
        )),
        "same_file"
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "document.save_copy",
            json!({"path": "c/copy"})
        )),
        "file_exists"
    );
}

#[test]
fn the_read_only_flag_is_kept_in_the_file_and_a_reopened_document_refuses_edits() {
    let (dir, r, mut s) = project("readonly-file");
    open(&r, &mut s, "c/loose.sforge");
    // nothing unsaved: the flag is the only change, and saving it is allowed
    ok(&run(
        &r,
        &mut s,
        "document.set_read_only",
        json!({"read_only": true}),
    ));
    ok(&run(&r, &mut s, "document.save", json!({})));
    assert!(read(&dir.join("c/loose.sforge")).is_read_only());
    // and now it is as any read-only document
    assert_eq!(
        code(&run(&r, &mut s, "document.save", json!({}))),
        "read_only"
    );
    let (r2, mut s2) = setup(&dir);
    let id = open(&r2, &mut s2, "c/loose.sforge");
    assert_eq!(
        ok(&run(&r2, &mut s2, "document.info", json!({})))["read_only"],
        true
    );
    assert_eq!(
        code(&run(
            &r2,
            &mut s2,
            "test.set",
            json!({"key": "marker", "value": 9})
        )),
        "read_only"
    );
    assert_eq!(s2.entry(Some(&id)).unwrap().1.doc.model["marker"], 1);
    // turned off, saved, and it is editable again
    ok(&run(
        &r2,
        &mut s2,
        "document.set_read_only",
        json!({"read_only": false}),
    ));
    ok(&run(
        &r2,
        &mut s2,
        "test.set",
        json!({"key": "marker", "value": 9}),
    ));
    ok(&run(&r2, &mut s2, "document.save", json!({})));
    let back = read(&dir.join("c/loose.sforge"));
    assert!(!back.is_read_only());
    assert_eq!(back.model["marker"], 9);
}

#[test]
fn a_file_the_disk_keeps_read_only_opens_read_only() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, r, mut s) = project("readonly-disk");
    let file = dir.join("c/loose.sforge");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444)).unwrap();
    let id = open(&r, &mut s, "c/loose.sforge");
    assert!(s.is_read_only(&id) && s.is_locked_on_disk(&id));
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "test.set",
            json!({"key": "marker", "value": 2})
        )),
        "read_only"
    );
    let off = run(
        &r,
        &mut s,
        "document.set_read_only",
        json!({"read_only": false}),
    );
    assert_eq!(code(&off), "locked_on_disk");
    assert_eq!(
        code(&run(&r, &mut s, "document.save", json!({}))),
        "read_only"
    );
    ok(&run(
        &r,
        &mut s,
        "document.save_copy",
        json!({"path": "c/mine"}),
    ));
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
}

// ------------------------------------------------------- log in the file

#[test]
fn the_log_of_changes_is_written_with_the_file_and_comes_back_when_it_is_opened() {
    let (dir, r, mut s) = project("log-file");
    ok(&run(
        &r,
        &mut s,
        "document.set_user_name",
        json!({"name": "Sigrid"}),
    ));
    open(&r, &mut s, "c/loose.sforge");
    for n in 0..3 {
        ok(&run(
            &r,
            &mut s,
            "test.set",
            json!({"key": "marker", "value": n}),
        ));
    }
    ok(&run(&r, &mut s, "document.save", json!({})));
    // compact, in extra/history.json, in the zip
    let mut zip =
        zip::ZipArchive::new(std::fs::File::open(dir.join("c/loose.sforge")).unwrap()).unwrap();
    let member: Value =
        serde_json::from_reader(zip.by_name("extra/history.json").unwrap()).unwrap();
    let entries = member["entries"].as_array().unwrap();
    assert_eq!(
        entries
            .iter()
            .map(|e| e["c"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["test.set", "test.set", "test.set", "document.save"]
    );
    assert!(
        entries
            .iter()
            .all(|e| e["u"] == "Sigrid" && e["t"].as_str().unwrap().len() == 25)
    );
    // another session, another person
    let (r2, mut s2) = setup(&dir);
    ok(&run(
        &r2,
        &mut s2,
        "document.set_user_name",
        json!({"name": "Odd"}),
    ));
    open(&r2, &mut s2, "c/loose.sforge");
    ok(&run(
        &r2,
        &mut s2,
        "test.set",
        json!({"key": "marker", "value": 10}),
    ));
    let log = run(&r2, &mut s2, "document.history", json!({}));
    let who: Vec<_> = ok(&log)["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["u"].as_str().unwrap())
        .collect();
    assert_eq!(
        who,
        ["Sigrid", "Sigrid", "Sigrid", "Sigrid", "Odd"],
        "{log}"
    );
    // a save in a long life keeps the last 500
    for n in 0..510 {
        ok(&run(
            &r2,
            &mut s2,
            "test.set",
            json!({"key": "n", "value": n}),
        ));
    }
    ok(&run(&r2, &mut s2, "document.save", json!({})));
    let again = read(&dir.join("c/loose.sforge"));
    let kept = again.extra["history.json"]["entries"].as_array().unwrap();
    assert_eq!(kept.len(), 500);
    assert_eq!(kept[499]["c"], "document.save");
}

// --------------------------------------------------------------- revisions

#[test]
fn revisions_are_kept_numbered_with_notes_and_can_be_looked_at_and_restored() {
    let (dir, r, mut s) = project("revisions");
    let id = open(&r, &mut s, "c/loose.sforge");
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "document.revision_restore",
            json!({"revision": 1})
        )),
        "unknown_revision"
    );
    ok(&run(
        &r,
        &mut s,
        "test.set",
        json!({"key": "marker", "value": 10}),
    ));
    ok(&run(
        &r,
        &mut s,
        "document.set_state",
        json!({"state": "In review"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "document.set_user_name",
        json!({"name": "Freya"}),
    ));
    let first = run(
        &r,
        &mut s,
        "document.revision_save",
        json!({"note": "sent for review"}),
    );
    assert_eq!(ok(&first)["revision"], 1, "{first}");
    assert!(
        dir.join("c/loose.revisions/r0001.sforge").is_file()
            && dir.join("c/loose.revisions/index.json").is_file()
    );
    ok(&run(
        &r,
        &mut s,
        "test.set",
        json!({"key": "marker", "value": 20}),
    ));
    ok(&run(
        &r,
        &mut s,
        "document.set_state",
        json!({"state": "Released"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "document.revision_save",
        json!({"note": "released"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "test.set",
        json!({"key": "marker", "value": 30}),
    ));
    let list = run(&r, &mut s, "document.revision_list", json!({}));
    let revs = ok(&list)["revisions"].as_array().unwrap();
    assert_eq!(revs.len(), 2);
    assert_eq!(
        (
            revs[0]["revision"].as_i64(),
            revs[0]["note"].as_str(),
            revs[0]["who"].as_str(),
            revs[0]["state"].as_str()
        ),
        (
            Some(1),
            Some("sent for review"),
            Some("Freya"),
            Some("In review")
        )
    );
    assert_eq!(
        (revs[1]["revision"].as_i64(), revs[1]["state"].as_str()),
        (Some(2), Some("Released"))
    );
    // looking: a read-only document of its own, the current one untouched
    let looked = run(&r, &mut s, "document.revision_open", json!({"revision": 1}));
    let view = ok(&looked)["doc"].as_str().unwrap().to_owned();
    assert_eq!(s.entry(Some(&view)).unwrap().1.doc.model["marker"], 10);
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "test.set",
            json!({"key": "marker", "value": 1})
        )),
        "read_only",
        "the opened revision is read-only"
    );
    ok(&run(&r, &mut s, "document.activate", json!({"doc": id})));
    assert_eq!(s.entry(Some(&id)).unwrap().1.doc.model["marker"], 30);
    // restoring: equal to revision 1 (marker and state), as one undo step
    let steps = s.history().0.len();
    ok(&run(
        &r,
        &mut s,
        "document.revision_restore",
        json!({"revision": 1}),
    ));
    let doc = &s.entry(Some(&id)).unwrap().1.doc;
    assert_eq!(
        (doc.model["marker"].clone(), doc.lifecycle()),
        (json!(10), "In review".to_owned())
    );
    assert_eq!(s.history().0.len(), steps + 1);
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert_eq!(s.entry(Some(&id)).unwrap().1.doc.model["marker"], 30);
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert_eq!(s.entry(Some(&id)).unwrap().1.doc.model["marker"], 10);
    // the revisions are all still there, and the log has the restore
    assert_eq!(
        ok(&run(&r, &mut s, "document.revision_list", json!({})))["revisions"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let log = run(&r, &mut s, "document.history", json!({"last": 1}));
    assert_eq!(ok(&log)["entries"][0]["c"], "document.revision_restore");
    // saved and opened again it is revision 1
    ok(&run(&r, &mut s, "document.save", json!({})));
    assert_eq!(read(&dir.join("c/loose.sforge")).model["marker"], 10);
    // a number that is not there
    let bad = run(&r, &mut s, "document.revision_open", json!({"revision": 9}));
    assert_eq!(code(&bad), "unknown_revision");
    assert!(bad["error"]["hint"].as_str().unwrap().contains("1, 2"));
}

#[test]
fn a_document_without_a_file_has_nowhere_to_keep_revisions() {
    let (_, r, mut s) = project("revisions-nofile");
    s.add_document(Document::new(DocKind::Part), None);
    let e = run(&r, &mut s, "document.revision_save", json!({"note": "x"}));
    assert_eq!(code(&e), "no_path");
    assert!(
        e["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("document.save")
    );
    assert_eq!(
        ok(&run(&r, &mut s, "document.revision_list", json!({})))["revisions"],
        json!([])
    );
}

#[test]
fn restoring_a_revision_as_the_first_thing_done_keeps_the_documents_own_log() {
    let (dir, r, mut s) = project("revisions-log");
    open(&r, &mut s, "c/loose.sforge");
    ok(&run(
        &r,
        &mut s,
        "test.set",
        json!({"key": "marker", "value": 10}),
    ));
    ok(&run(&r, &mut s, "document.save", json!({})));
    ok(&run(
        &r,
        &mut s,
        "document.revision_save",
        json!({"note": "early"}),
    ));
    for n in 0..4 {
        ok(&run(
            &r,
            &mut s,
            "test.set",
            json!({"key": "marker", "value": n}),
        ));
    }
    ok(&run(&r, &mut s, "document.save", json!({})));
    let kept = read(&dir.join("c/loose.sforge")).extra["history.json"]["entries"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(kept, 8);
    // another session: the restore is the first change it makes
    let (r2, mut s2) = setup(&dir);
    open(&r2, &mut s2, "c/loose.sforge");
    ok(&run(
        &r2,
        &mut s2,
        "document.revision_restore",
        json!({"revision": 1}),
    ));
    let log = run(&r2, &mut s2, "document.history", json!({}));
    let entries = ok(&log)["entries"].as_array().unwrap();
    assert_eq!(entries.len(), kept + 1, "{log}");
    assert_eq!(entries.last().unwrap()["c"], "document.revision_restore");
}

// ------------------------------------------- what a saved file must not carry

#[test]
fn a_save_notes_the_file_name_only_and_the_user_is_the_default_one() {
    let (dir, r, mut s) = project("log-privacy");
    open(&r, &mut s, "c/loose.sforge");
    ok(&run(
        &r,
        &mut s,
        "test.set",
        json!({"key": "marker", "value": 1}),
    ));
    // saved by a path in a deep folder, a copy by another, and saved again by an absolute path
    std::fs::create_dir_all(dir.join("deep/er/still")).unwrap();
    std::fs::create_dir_all(dir.join("copies/one")).unwrap();
    let abs = dir.join("deep/er/still/kept.sforge");
    ok(&run(
        &r,
        &mut s,
        "document.save",
        json!({"path": "deep/er/still/kept.sforge"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "document.save_copy",
        json!({"path": "copies/one/copy.sforge"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "document.save",
        json!({"path": abs.display().to_string(), "overwrite": true}),
    ));
    let saved = read(&abs);
    let entries = saved.extra["history.json"]["entries"].as_array().unwrap();
    let saves: Vec<(&str, &str, &str)> = entries
        .iter()
        .filter(|e| e["c"].as_str().unwrap().starts_with("document.save"))
        .map(|e| {
            (
                e["c"].as_str().unwrap(),
                e["u"].as_str().unwrap(),
                e["a"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        saves,
        [
            ("document.save", "user", r#"{"path":"kept.sforge"}"#),
            ("document.save_copy", "user", r#"{"path":"copy.sforge"}"#),
            ("document.save", "user", r#"{"path":"kept.sforge"}"#),
        ],
        "{entries:?}"
    );
    // the zip member as a whole holds neither the folder nor the home folder
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&abs).unwrap()).unwrap();
    let mut raw = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("extra/history.json").unwrap(), &mut raw)
        .unwrap();
    assert!(
        !raw.contains(&dir.display().to_string()) && !raw.contains("/home/"),
        "{raw}"
    );
    // a revision is signed with the default user, too
    ok(&run(
        &r,
        &mut s,
        "document.revision_save",
        json!({"note": "first"}),
    ));
    let list = run(&r, &mut s, "document.revision_list", json!({}));
    assert_eq!(ok(&list)["revisions"][0]["who"], "user", "{list}");
}

#[test]
fn an_old_revision_index_without_a_name_still_opens() {
    // older indexes carried the login name in "who"; one with no "who" at all must still be read
    let dir = temp("old-index");
    let folder = dir.join("x.revisions");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("index.json"),
        r#"{"v":1,"revisions":[{"n":1,"file":"r0001.sforge","note":"n","when":"2026-10-01T10:00:00+00:00","state":"Draft"},
                              {"n":2,"file":"r0002.sforge","note":"m","who":"olduser","when":"2026-10-02T10:00:00+00:00","state":"Draft"}]}"#,
    )
    .unwrap();
    let list = sf_io::revisions::list(&folder).unwrap();
    assert_eq!(
        list.iter().map(|r| r.who.as_str()).collect::<Vec<_>>(),
        ["", "olduser"]
    );
}
