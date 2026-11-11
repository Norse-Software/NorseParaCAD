#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What the files the program writes carry about the machine they were made on. A file that is
//! sent to someone must not hold the login name, the home folder or the host name of its maker, nor
//! the folder it was saved in: STEP, 3MF (both writers), a saved document with a packed folder,
//! a drawing as PDF, SVG and DXF, and G-code are written from one session whose environment is
//! set to made-up names (so the test means the same on every machine), and every byte of every
//! file (zip members are opened) is searched for those names, for the real ones of this machine
//! and for the project folder's path.

mod common;

use std::io::Read;
use std::path::{Path, PathBuf};

use common::{Client, oracle, scratch};
use serde_json::json;

const CANARY_USER: &str = "canaryuser7";
const CANARY_HOME: &str = "/home/canaryhome7";
const CANARY_HOST: &str = "canaryhost7";

/// Every file under `dir`, with zip files (.sforge, .3mf) taken apart: `(name, bytes)`.
fn contents(dir: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(dir, &mut files);
    files.sort();
    let mut out = Vec::new();
    for f in files {
        let shown = f.strip_prefix(dir).unwrap().display().to_string();
        let bytes = std::fs::read(&f).unwrap();
        if bytes.starts_with(b"PK\x03\x04") {
            let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
            for i in 0..zip.len() {
                let mut m = zip.by_index(i).unwrap();
                let mut inner = Vec::new();
                m.read_to_end(&mut inner).unwrap();
                out.push((
                    format!("{shown}!{}", String::from_utf8_lossy(m.name_raw())),
                    inner,
                ));
            }
        } else {
            out.push((shown, bytes));
        }
    }
    out
}

fn found(hay: &[u8], needle: &str) -> bool {
    let n = needle.to_lowercase().into_bytes();
    let h: Vec<u8> = hay.to_ascii_lowercase();
    !n.is_empty() && h.windows(n.len()).any(|w| w == n.as_slice())
}

/// The names to look for: the made-up ones, the real ones of this machine, and the folder.
fn needles(project: &Path) -> Vec<String> {
    let mut v = vec![
        CANARY_USER.to_owned(),
        CANARY_HOME.to_owned(),
        CANARY_HOST.to_owned(),
        project.display().to_string(),
        "/home/".to_owned(),
    ];
    for key in ["USER", "LOGNAME", "USERNAME"] {
        if let Ok(u) = std::env::var(key) {
            v.push(u);
        }
    }
    if let Ok(h) = std::env::var("HOME") {
        v.push(h);
    }
    for f in ["/proc/sys/kernel/hostname", "/etc/hostname"] {
        if let Ok(h) = std::fs::read_to_string(f) {
            v.push(h.trim().to_owned());
        }
    }
    // a short or common name would match by accident ("user" is the default name in a history)
    v.retain(|n| n.len() >= 4 && n != "user" && n != "root" && n != "localhost");
    v.sort();
    v.dedup();
    v
}

#[test]
fn no_file_the_program_writes_carries_the_login_name_the_home_folder_or_the_host() {
    let dir = scratch("export-privacy");
    let inputs = [
        "Base.pdat",
        "End Panel.pdat",
        "Side Panel.pdat",
        "Tote.adat",
    ];
    for f in inputs {
        std::fs::copy(oracle("examples/plywood-tote").join(f), dir.join(f)).unwrap();
    }
    let env = [
        ("USER", CANARY_USER),
        ("LOGNAME", CANARY_USER),
        ("USERNAME", CANARY_USER),
        ("SF_USER", CANARY_USER),
        ("HOME", CANARY_HOME),
        ("HOSTNAME", CANARY_HOST),
    ];
    let mut c = Client::start_env(&["--project", dir.to_str().unwrap()], &env);

    // a part with a block in it: saved, written as STEP
    c.ok("part_new", json!({"title": "Block"}));
    c.ok(
        "feature_add_primitive",
        json!({"kind": "box", "a": 60, "b": 50, "c": 10, "origin": [0, 0, -10]}),
    );
    c.ok("document_save", json!({"path": "block"}));
    c.ok("part_export_step", json!({"path": "block"}));
    // the print plate, with a slicer's project files and as the plain writer
    c.ok(
        "print_create",
        json!({"plate": {"width": 220, "depth": 220}}),
    );
    c.ok("print_export", json!({"path": "plate-project.3mf"}));
    c.ok("print_set_options", json!({"writer": "norse_paracad"}));
    c.ok("print_export", json!({"path": "plate-plain.3mf"}));
    // a milling program
    let sk = c.ok("sketch_new", json!({"plane": "XY"}))["sketch"].clone();
    c.ok(
        "sketch_add_rectangle",
        json!({"sketch": sk, "corner1": [10, 10], "corner2": [50, 40]}),
    );
    c.ok(
        "cam_setup",
        json!({"origin": "plane:XY", "stock_top": 0, "wcs": 54}),
    );
    c.ok(
        "cam_add_tool",
        json!({"from_library": "6 mm flat end mill", "number": 1}),
    );
    c.ok(
        "cam_add_operation",
        json!({"kind": "pocket", "sketch": sk, "tool": 1, "depth": 5, "stepover": 0.5, "finish": false}),
    );
    c.ok("cam_export_gcode", json!({"path": "block.ngc"}));
    // the document again, with all of that in its history
    c.ok("document_save", json!({"path": "block-final"}));

    // an assembly that places the block by its absolute path, saved and packed
    c.ok("assembly_new", json!({}));
    let absolute = dir.join("block.sforge");
    c.ok(
        "assembly_place",
        json!({"path": absolute.display().to_string()}),
    );
    c.ok("document_save", json!({"path": "frame"}));
    c.ok("document_pack", json!({"to_folder": "packed"}));

    // a drawing of the side panel: PDF, SVG, DXF
    let made = c.ok("drawing_new", json!({"title": "Side panel", "size": "A3"}));
    let doc = made["doc"].as_str().unwrap().to_owned();
    c.ok(
        "drawing_add_standard_views",
        json!({"doc": doc, "file": "Side Panel.pdat"}),
    );
    for tool in [
        "drawing_export_pdf",
        "drawing_export_svg",
        "drawing_export_dxf",
    ] {
        c.ok(tool, json!({"doc": doc, "path": "panel"}));
    }
    c.ok("document_save", json!({"path": "panel-drawing"}));
    // and the tote, with a parts list and balloons: they keep the parts' keys
    let made = c.ok("drawing_new", json!({"title": "Tote", "size": "A3"}));
    let tote = made["doc"].as_str().unwrap().to_owned();
    let view = c.ok(
        "drawing_add_view",
        json!({"doc": tote, "kind": "base", "file": "Tote.adat", "orientation": "iso", "scale": 0.5, "at": [200, 170]}),
    )["view"]
        .clone();
    c.ok(
        "drawing_add_parts_list",
        json!({"doc": tote, "view": view, "corner": "bottom-right"}),
    );
    c.ok(
        "drawing_add_balloon",
        json!({"doc": tote, "view": view, "component": "Base.pdat"}),
    );
    c.ok("drawing_export_pdf", json!({"doc": tote, "path": "tote"}));
    c.ok(
        "document_save",
        json!({"doc": tote, "path": "tote-drawing"}),
    );
    // saved again and opened again: still no absolute path, and the balloon still finds its part
    c.ok("document_open", json!({"path": "tote-drawing.sforge"}));
    let info = c.ok("drawing_info", json!({}));
    assert_eq!(info["report"]["ok"], true, "{info}");
    let rows = info["sheets"][0]["parts_lists"][0]["rows"]
        .as_array()
        .unwrap();
    assert_eq!(rows.len(), 3, "{info}");
    // the keys come back as the full paths in memory (the balloon's `component` matches a row's)
    let balloon = &info["sheets"][0]["annotations"][0];
    assert!(
        rows.iter().any(|r| r["key"] == balloon["component"])
            && Path::new(balloon["component"].as_str().unwrap()).is_absolute(),
        "{info}"
    );
    c.ok(
        "document_save",
        json!({"path": "tote-drawing", "overwrite": true}),
    );
    c.finish();

    // what was written, by kind
    let all = contents(&dir);
    for ext in [".step", ".3mf", ".ngc", ".pdf", ".svg", ".dxf", ".sforge"] {
        assert!(
            all.iter()
                .any(|(n, _)| n.split('!').next().unwrap().ends_with(ext)),
            "no {ext} file was written: {:?}",
            all.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>()
        );
    }
    let mut leaks = Vec::new();
    for (name, bytes) in &all {
        // the inputs that were copied in are not the program's output
        if inputs.contains(&name.as_str()) {
            continue;
        }
        for n in needles(&dir) {
            if found(bytes, &n) {
                leaks.push(format!("{name}: holds {n:?}"));
            }
        }
    }
    assert!(
        leaks.is_empty(),
        "files carry private names:\n{}",
        leaks.join("\n")
    );
}

/// The searcher must find a name where it is: a made-up leak in a zip member is seen.
#[test]
fn the_search_sees_a_name_inside_a_zip_member() {
    use std::io::Write;
    let dir = scratch("export-privacy-search");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(dir.join("a.3mf")).unwrap());
    zip.start_file("Metadata/x.xml", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(format!("<a path=\"{CANARY_HOME}/work\"/>").as_bytes())
        .unwrap();
    zip.finish().unwrap();
    std::fs::write(dir.join("clean.step"), b"ISO-10303-21; nothing here").unwrap();
    let all = contents(&dir);
    let hits: Vec<&str> = all
        .iter()
        .filter(|(_, b)| needles(&dir).iter().any(|n| found(b, n)))
        .map(|(n, _)| n.as_str())
        .collect();
    assert_eq!(hits, ["a.3mf!Metadata/x.xml"]);
}
