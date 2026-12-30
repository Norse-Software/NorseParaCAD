#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A print file beside the model, through the real server: the choice is off at first, kept in
//! the file and undoable; each save writes STL, 3MF or STEP beside the document; an export that
//! fails is a warning and the save succeeds. The expected volume is the box's own, 10 x 20 x 30.

mod common;

use std::path::Path;

use common::{Client, scratch};
use serde_json::json;

/// A server with `dir` as its project and its notes of print files in a folder of the test's own.
fn start(dir: &Path) -> Client {
    let state = dir.join("state");
    Client::start_env(
        &["--project", dir.to_str().unwrap()],
        &[("XDG_STATE_HOME", state.to_str().unwrap())],
    )
}

/// The volume of a binary STL: the sum of the signed volumes of the tetrahedra from the origin
/// to each triangle.
fn stl_volume(path: &Path) -> f64 {
    let b = std::fs::read(path).unwrap();
    let n = u32::from_le_bytes(b[80..84].try_into().unwrap()) as usize;
    assert_eq!(b.len(), 84 + 50 * n, "a binary STL");
    let f = |at: usize| f64::from(f32::from_le_bytes(b[at..at + 4].try_into().unwrap()));
    (0..n)
        .map(|i| {
            let t = 84 + 50 * i + 12;
            let v: Vec<[f64; 3]> = (0..3)
                .map(|k| [0, 1, 2].map(|c| f(t + 12 * k + 4 * c)))
                .collect();
            let (a, b, c) = (v[0], v[1], v[2]);
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.0
        })
        .sum()
}

#[test]
fn a_save_writes_the_chosen_file_beside_the_part_and_a_failed_export_only_warns() {
    let dir = scratch("print-file");
    let mut c = start(&dir);
    let spec = c.ok("commands_list", json!({}));
    let set = spec["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "document.set_print_file")
        .expect("listed")
        .clone();
    assert_eq!(set["kind"], "write");
    let schema = set["input_schema"].to_string();
    for word in ["\"off\"", "\"stl\"", "\"3mf\"", "\"step\""] {
        assert!(schema.contains(word), "{schema}");
    }

    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 20, "c": 30}),
    );
    // off by default: a save writes the document alone
    assert_eq!(c.ok("document_get_print_file", json!({}))["format"], "off");
    let saved = c.ok("document_save", json!({"path": "My block"}));
    assert!(saved.get("print_file").is_none(), "{saved}");
    for ext in ["stl", "3mf", "step"] {
        assert!(!dir.join(format!("My block.{ext}")).exists(), "{ext}");
    }

    // STL, at the next save
    let got = c.ok("document_set_print_file", json!({"format": "stl"}));
    assert!(got["file"].as_str().unwrap().ends_with("My block.stl"));
    assert!(
        !dir.join("My block.stl").exists(),
        "choosing writes nothing"
    );
    let saved = c.ok("document_save", json!({}));
    assert!(
        saved["print_file"]
            .as_str()
            .unwrap()
            .ends_with("My block.stl")
    );
    assert!((stl_volume(&dir.join("My block.stl")) - 6000.0).abs() < 1e-3);
    // and again after a change, over the old one
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 10, "origin": [100, 0, 0]}),
    );
    c.ok("document_save", json!({}));
    assert!((stl_volume(&dir.join("My block.stl")) - 7000.0).abs() < 1e-3);

    // STEP and 3MF
    c.ok("document_set_print_file", json!({"format": "step"}));
    c.ok("document_save", json!({}));
    let step = std::fs::read_to_string(dir.join("My block.step")).unwrap();
    assert!(step.starts_with("ISO-10303-21;"));
    c.ok("document_set_print_file", json!({"format": "3mf"}));
    c.ok("document_save", json!({}));
    assert_eq!(
        &std::fs::read(dir.join("My block.3mf")).unwrap()[..2],
        b"PK"
    );

    // the choice is in the file
    c.ok("document_close", json!({}));
    c.ok("document_open", json!({"path": "My block.sforge"}));
    assert_eq!(c.ok("document_get_print_file", json!({}))["format"], "3mf");
    // and it can be undone
    c.ok("document_set_print_file", json!({"format": "stl"}));
    c.ok("session_undo", json!({}));
    assert_eq!(c.ok("document_get_print_file", json!({}))["format"], "3mf");
    c.ok("session_redo", json!({}));
    assert_eq!(c.ok("document_get_print_file", json!({}))["format"], "stl");

    // an export that cannot write: a folder stands where the file should be
    std::fs::remove_file(dir.join("My block.stl")).unwrap();
    std::fs::create_dir(dir.join("My block.stl")).unwrap();
    let before = std::fs::metadata(dir.join("My block.sforge"))
        .unwrap()
        .modified()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    let r = c.call("document_save", json!({}));
    let text = r.to_string();
    assert!(!text.contains("\"isError\":true"), "{text}");
    assert!(text.contains("was not written"), "{text}");
    assert!(
        std::fs::metadata(dir.join("My block.sforge"))
            .unwrap()
            .modified()
            .unwrap()
            > before,
        "the document was saved"
    );

    // a link in its place is not followed out of the project folder
    let outside = scratch("print-file-outside").join("victim.txt");
    std::fs::write(&outside, "keep").unwrap();
    std::fs::remove_dir(dir.join("My block.stl")).unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("My block.stl")).unwrap();
    let r = c.call("document_save", json!({})).to_string();
    assert!(r.contains("a link in its place"), "{r}");
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "keep");

    // off again: the member leaves the file and nothing is written
    std::fs::remove_file(dir.join("My block.stl")).unwrap();
    c.ok("document_set_print_file", json!({"format": "off"}));
    c.ok("document_save", json!({}));
    assert!(!dir.join("My block.stl").exists());
    let zip = std::fs::read(dir.join("My block.sforge")).unwrap();
    assert!(!zip.windows(14).any(|w| w == b"printfile.json"));
    assert!(c.finish().success());
}

#[test]
fn an_assembly_gets_its_print_file_and_an_empty_one_only_a_warning() {
    let dir = scratch("print-file-asm");
    let mut c = start(&dir);
    c.ok("part_new", json!({}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 10, "b": 20, "c": 30}),
    );
    c.ok("document_save", json!({"path": "block"}));
    c.ok("assembly_new", json!({}));
    c.ok("document_set_print_file", json!({"format": "stl"}));
    let r = c.call("document_save", json!({"path": "pair"})).to_string();
    assert!(r.contains("was not written"), "{r}");
    assert!(dir.join("pair.sforge").is_file());
    c.ok("assembly_place", json!({"path": "block.sforge"}));
    c.ok("document_save", json!({}));
    assert!((stl_volume(&dir.join("pair.stl")) - 6000.0).abs() < 1e-3);
    c.ok("document_set_print_file", json!({"format": "step"}));
    c.ok("document_save", json!({}));
    assert!(dir.join("pair.step").is_file());
    assert!(c.finish().success());
}

/// No temporary folder of an export is left, and the file holds no trace of it.
fn no_staging(dir: &Path) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        assert!(!name.starts_with(".paracad-print"), "{name} was left");
        if e.path().is_file() && !name.ends_with(".sforge") {
            let bytes = std::fs::read(e.path()).unwrap();
            assert!(!bytes.windows(14).any(|w| w == b".paracad-print"), "{name}");
        }
    }
}

#[test]
fn a_file_the_program_did_not_write_stays_byte_for_byte() {
    for assembly in [false, true] {
        let dir = scratch(&format!("print-file-foreign-{assembly}"));
        let mut c = start(&dir);
        c.ok("part_new", json!({}));
        let feature = c.ok(
            "feature_add_primitive",
            json!({"kind": "box", "a": 10, "b": 20, "c": 30}),
        );
        c.ok("document_save", json!({"path": "block"}));
        let name = if assembly {
            c.ok("assembly_new", json!({}));
            c.ok("assembly_place", json!({"path": "block.sforge"}));
            c.ok("document_save", json!({"path": "Bracket"}));
            "Bracket"
        } else {
            "block"
        };
        let supplier = b"ISO-10303-21; the supplier's own \x00\xff";
        for ext in ["stl", "3mf", "step"] {
            let file = dir.join(format!("{name}.{ext}"));
            std::fs::write(&file, supplier).unwrap();
            c.ok("document_set_print_file", json!({"format": ext}));
            let got = c.ok("document_get_print_file", json!({}));
            assert!(
                got["in_the_way"]
                    .to_string()
                    .contains(&format!("{name}.{ext}")),
                "{got}"
            );
            let r = c.call("document_save", json!({})).to_string();
            assert!(r.contains("is left as it is") && r.contains(ext), "{r}");
            assert!(!r.contains("\"isError\":true"), "{r}");
            assert_eq!(std::fs::read(&file).unwrap(), supplier, "{ext}");
        }
        // no argument of the command allows it
        let r = c
            .call(
                "document_set_print_file",
                json!({"format": "step", "replace_existing": true}),
            )
            .to_string();
        assert!(r.contains("replace_existing") && r.contains("error"), "{r}");
        no_staging(&dir);

        // ours, once the name is free: written, and written again at the next save
        let stl = dir.join(format!("{name}.stl"));
        std::fs::remove_file(&stl).unwrap();
        c.ok("document_set_print_file", json!({"format": "stl"}));
        c.ok("document_save", json!({}));
        assert!((stl_volume(&stl) - 6000.0).abs() < 1e-3);
        std::fs::write(dir.join("first.bin"), std::fs::read(&stl).unwrap()).unwrap();
        c.ok("document_save", json!({}));
        assert!(
            c.ok("document_get_print_file", json!({}))["in_the_way"]
                .as_array()
                .unwrap()
                .iter()
                .all(|f| f["format"] != "stl")
        );

        // ours, edited by someone else: left alone
        let mut edited = std::fs::read(&stl).unwrap();
        edited[0] ^= 1;
        std::fs::write(&stl, &edited).unwrap();
        let r = c.call("document_save", json!({})).to_string();
        assert!(r.contains("is left as it is"), "{r}");
        assert_eq!(std::fs::read(&stl).unwrap(), edited);

        // an export that fails leaves the old file whole
        std::fs::remove_file(&stl).unwrap();
        c.ok("document_save", json!({}));
        let whole = std::fs::read(&stl).unwrap();
        if assembly {
            let parts = c.ok("assembly_info", json!({}));
            let id = parts["occurrences"][0]["name"].clone();
            c.ok("assembly_remove", json!({"occurrence": id}));
        } else {
            c.ok("feature_remove", json!({"feature": feature["feature"]}));
        }
        let r = c.call("document_save", json!({})).to_string();
        assert!(r.contains("was not written"), "{r}");
        assert_eq!(std::fs::read(&stl).unwrap(), whole);
        no_staging(&dir);
        assert!(c.finish().success());
    }
}
