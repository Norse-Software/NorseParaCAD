#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Projects: the file, the search for the project of a document, opening a document inside a
//! project folder, the recent list, and the commands. Expected values are written out by hand.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::temp;
use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::model::{DocKind, Document};
use sf_core::session::Session;
use sf_io::project::{self, ProjectFile};

fn setup(dir: &Path) -> (CommandRegistry, Session) {
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    let mut s = Session::new();
    project::set_recent_store(&mut s, dir.join("config").join("recent.json"));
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

fn part(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut d = Document::new(DocKind::Part);
    d.model.insert("features".into(), json!([]));
    sf_io::sforge::write(path, &d).unwrap();
}

#[test]
fn a_project_file_is_written_as_the_format_says() {
    let dir = temp("project-file");
    let (r, mut s) = setup(&dir);
    let v = run(
        &r,
        &mut s,
        "project.new",
        json!({"folder": dir.join("p1").to_str().unwrap(), "name": "Bracket line",
               "libraries": ["lib/parts", "../shared"], "catalogues": ["cat"],
               "default_material": "Aluminium 6061", "templates": ["tpl"]}),
    );
    let res = ok(&v);
    assert_eq!(res["name"], "Bracket line");
    // the file as a person would write it by hand
    let text = fs::read_to_string(dir.join("p1/Bracket line.npcproject")).unwrap();
    let on_disk: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        on_disk,
        json!({"format": "npcproject", "version": 1, "name": "Bracket line",
               "libraries": ["lib/parts", "../shared"], "catalogues": ["cat"],
               "default_material": "Aluminium 6061", "templates": ["tpl"]})
    );
    // a folder with `..` is resolved from the project folder: p1/../shared is dir/shared
    assert_eq!(
        res["libraries"][1]["path"],
        dir.join("shared").display().to_string()
    );
    assert_eq!(res["libraries"][1]["exists"], false);
    // a second project of the same name in the same folder is refused
    let again = run(
        &r,
        &mut s,
        "project.new",
        json!({"folder": dir.join("p1").to_str().unwrap(), "name": "Bracket line"}),
    );
    assert_eq!(code(&again), "file_exists");
    let bad = run(
        &r,
        &mut s,
        "project.new",
        json!({"folder": "x", "name": "a/b"}),
    );
    assert_eq!(code(&bad), "invalid_name");
}

#[test]
fn the_project_of_a_file_is_found_in_its_folder_and_above_but_not_too_far() {
    let dir = temp("project-find");
    let root = dir.join("job");
    fs::create_dir_all(&root).unwrap();
    ProjectFile::new("Job")
        .write(&root.join("job.npcproject"))
        .unwrap();
    // two project files in one folder: the first by name wins
    ProjectFile::new("Zed")
        .write(&root.join("zed.npcproject"))
        .unwrap();
    // 3 levels below: found
    let deep = root.join("a/b/c/part.sforge");
    part(&deep);
    assert_eq!(project::find_for(&deep), Some(root.join("job.npcproject")));
    assert_eq!(project::find_for(&root), Some(root.join("job.npcproject")));
    // 9 levels below (the search looks 8 levels up from the folder of the file): not found
    let far = root.join("1/2/3/4/5/6/7/8/9/part.sforge");
    part(&far);
    assert_eq!(project::find_for(&far), None);
    // exactly 8 levels up from the folder of the file is still found: root/1/../8 is 8 deep
    let edge = root.join("1/2/3/4/5/6/7/8/part.sforge");
    part(&edge);
    assert_eq!(project::find_for(&edge), Some(root.join("job.npcproject")));
    // a file next to no project
    let lone = dir.join("lone/part.sforge");
    part(&lone);
    assert_eq!(project::find_for(&lone), None);
}

#[test]
fn opening_a_document_in_a_project_folder_picks_the_project_up() {
    let dir = temp("project-pickup");
    let (r, mut s) = setup(&dir);
    let root = dir.join("job");
    fs::create_dir_all(&root).unwrap();
    let mut p = ProjectFile::new("Job");
    p.libraries = vec!["lib".into()];
    p.write(&root.join("Job.npcproject")).unwrap();
    part(&root.join("sub/wheel.sforge"));
    part(&root.join("lib/bolt.sforge"));
    part(&root.join("lib/nut.sforge"));
    fs::write(root.join("lib/readme.txt"), "x").unwrap();
    part(&dir.join("elsewhere/other.sforge"));

    assert_eq!(
        ok(&run(&r, &mut s, "project.info", json!({})))["open"],
        false
    );
    let v = run(
        &r,
        &mut s,
        "document.open",
        json!({"path": root.join("sub/wheel.sforge").to_str().unwrap()}),
    );
    assert_eq!(
        ok(&v)["project"],
        root.join("Job.npcproject").display().to_string()
    );
    let info = run(&r, &mut s, "project.info", json!({}));
    let info = ok(&info);
    assert_eq!(info["name"], "Job");
    // the library holds two parts; the text file is not one
    assert_eq!(
        info["libraries"][0]["files"],
        json!(["bolt.sforge", "nut.sforge"])
    );
    // a second document in the same project does not announce it again
    let v = run(
        &r,
        &mut s,
        "document.open",
        json!({"path": root.join("lib/bolt.sforge").to_str().unwrap()}),
    );
    assert!(ok(&v).get("project").is_none(), "{v}");
    // a document outside any project leaves the open one alone
    let v = run(
        &r,
        &mut s,
        "document.open",
        json!({"path": dir.join("elsewhere/other.sforge").to_str().unwrap()}),
    );
    assert!(ok(&v).get("project").is_none());
    assert_eq!(
        ok(&run(&r, &mut s, "project.info", json!({})))["name"],
        "Job"
    );
}

#[test]
fn recent_projects_keep_the_newest_first_once_each_and_ten_at_most() {
    let dir = temp("project-recent");
    let (r, mut s) = setup(&dir);
    let mut files: Vec<PathBuf> = Vec::new();
    for n in 0..12 {
        let f = dir.join(format!("p{n}"));
        run(
            &r,
            &mut s,
            "project.new",
            json!({"folder": f.to_str().unwrap(), "name": format!("P{n}")}),
        );
        files.push(f.join(format!("P{n}.npcproject")));
    }
    let v = run(&r, &mut s, "project.recent", json!({}));
    let list = ok(&v)["recent"].as_array().unwrap().clone();
    // P11 first, P2 last: 12 made, 10 kept
    assert_eq!(list.len(), 10);
    assert_eq!(list[0]["name"], "P11");
    assert_eq!(list[9]["name"], "P2");
    // opening P5 again moves it to the front without a second entry
    ok(&run(
        &r,
        &mut s,
        "project.open",
        json!({"path": files[5].to_str().unwrap()}),
    ));
    let v = run(&r, &mut s, "project.recent", json!({}));
    let names: Vec<&str> = ok(&v)["recent"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        ["P5", "P11", "P10", "P9", "P8", "P7", "P6", "P4", "P3", "P2"]
    );
    // a project whose file is gone is listed as missing
    fs::remove_file(&files[11]).unwrap();
    let v = run(&r, &mut s, "project.recent", json!({}));
    let e = &ok(&v)["recent"][1];
    assert_eq!(
        (e["name"].as_str().unwrap(), e["exists"].as_bool().unwrap()),
        ("P11", false)
    );
    // forget takes it off
    let v = run(
        &r,
        &mut s,
        "project.recent",
        json!({"forget": files[11].display().to_string()}),
    );
    assert_eq!(ok(&v)["recent"].as_array().unwrap().len(), 9);
}

#[test]
fn set_and_close_change_the_file_and_the_session() {
    let dir = temp("project-set");
    let (r, mut s) = setup(&dir);
    assert_eq!(
        code(&run(&r, &mut s, "project.set", json!({"name": "X"}))),
        "no_project"
    );
    let f = dir.join("p");
    ok(&run(
        &r,
        &mut s,
        "project.new",
        json!({"folder": f.to_str().unwrap(), "name": "One", "default_material": "Steel"}),
    ));
    let v = run(
        &r,
        &mut s,
        "project.set",
        json!({"catalogues": ["c1", "c2", "c1"], "default_material": ""}),
    );
    let res = ok(&v);
    // the repeated folder is kept once, an empty material clears it
    assert_eq!(res["catalogues"].as_array().unwrap().len(), 2);
    assert!(res["default_material"].is_null());
    let on_disk = ProjectFile::read(&f.join("One.npcproject")).unwrap();
    assert_eq!(on_disk.catalogues, ["c1", "c2"]);
    assert_eq!(on_disk.default_material, None);
    let v = run(&r, &mut s, "project.close", json!({}));
    assert_eq!(ok(&v)["closed"], true);
    assert_eq!(
        ok(&run(&r, &mut s, "project.info", json!({})))["open"],
        false
    );
    // a file that is not a project is refused
    fs::write(f.join("junk.npcproject"), "{\"hello\": 1}").unwrap();
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "project.open",
            json!({"path": f.join("junk.npcproject").to_str().unwrap()})
        )),
        "unreadable_file"
    );
}
