#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Paths in documents, and an assembly carried to another folder.

use std::path::Path;

use serde_json::{Map, Value, json};
use sf_io::paths::{normalise, rebase_assembly, relative_path};

#[test]
fn paths_are_tidied_without_looking_at_the_disk() {
    assert_eq!(normalise(Path::new("a/./b/../c")), Path::new("a/c"));
    assert_eq!(normalise(Path::new("/a/b/../../c")), Path::new("/c"));
    assert_eq!(normalise(Path::new("../x")), Path::new("../x"));
    assert_eq!(normalise(Path::new("a/..")), Path::new("."));
}

#[test]
fn the_way_from_one_folder_to_a_file() {
    let r = |t: &str, b: &str| relative_path(Path::new(t), Path::new(b));
    assert_eq!(r("/p/plate.sforge", "/p"), "plate.sforge");
    assert_eq!(r("/p/parts/plate.sforge", "/p"), "parts/plate.sforge");
    assert_eq!(r("/p/plate.sforge", "/p/a/b"), "../../plate.sforge");
    assert_eq!(r("/p/x/plate.sforge", "/p/y"), "../x/plate.sforge");
    assert_eq!(r("/p/./x/../plate.sforge", "/p"), "plate.sforge");
}

fn model(paths: &[&str]) -> Map<String, Value> {
    let occ: Vec<Value> = paths
        .iter()
        .map(|p| json!({"id": 1, "ref": {"path": p, "name": Path::new(p).file_name().unwrap().to_str().unwrap()}, "colour": "red"}))
        .collect();
    let comps: Vec<Value> = occ.iter().map(|o| o["ref"].clone()).collect();
    json!({"occurrences": occ, "components": comps, "parameters": []})
        .as_object()
        .unwrap()
        .clone()
}

#[test]
fn an_assembly_saved_elsewhere_finds_its_parts_by_the_same_way() {
    let mut m = model(&[
        "plate.sforge",
        "parts/block.sforge",
        "../other/pin.sforge",
        "/abs/lone.sforge",
    ]);
    let refs = rebase_assembly(&mut m, Path::new("/p"), Path::new("/p/out/deep"));
    let paths: Vec<&str> = m["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["ref"]["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        paths,
        [
            "../../plate.sforge",
            "../../parts/block.sforge",
            "../../../other/pin.sforge",
            "../../../abs/lone.sforge"
        ]
    );
    // the mirror list follows, and what else is in an occurrence stays
    assert_eq!(m["components"][0]["path"], "../../plate.sforge");
    assert_eq!(m["occurrences"][0]["colour"], "red");
    // the manifest's list of what the file needs
    assert_eq!(
        refs[1],
        json!({"path": "../../parts/block.sforge", "name": "block.sforge"})
    );
    assert_eq!(refs.len(), 4);
}

#[test]
fn a_component_with_no_path_is_left_without_one() {
    let mut m = model(&["plate.sforge"]);
    m["occurrences"][0]["ref"]["path"] = json!("");
    rebase_assembly(&mut m, Path::new("/p"), Path::new("/p/elsewhere"));
    assert_eq!(m["occurrences"][0]["ref"]["path"], "");
}

#[test]
fn saved_in_the_same_folder_nothing_changes_but_the_list_of_references() {
    let mut m = model(&["plate.sforge", "/p/lone.sforge"]);
    let before = m.clone();
    let refs = rebase_assembly(&mut m, Path::new("/p"), Path::new("/p"));
    assert_eq!(
        m, before,
        "an absolute path is left alone when nothing moves"
    );
    assert_eq!(refs[0]["path"], "plate.sforge");
}
