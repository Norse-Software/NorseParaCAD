#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Differential test (F2): CAD files against the Python reference.
//!
//! The old app wrote each of 13 shapes as STEP, IGES, BREP and STL. Here the
//! files it wrote are read and must give what it read back from them, and the
//! same shapes written by this kernel must give the same text (apart from the
//! header that holds a time stamp). Reading what another program wrote is the
//! point of the format; writing the same text shows the settings are the same.

mod common;

use std::path::Path;

use common::{build, close, fixture, root, temp, v3};
use serde_json::Value;
use sf_kernel::{Shape, io};
use sha2::{Digest, Sha256};

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// STEP text without what changes from run to run: the header statement that
/// holds a time stamp, the number OpenCASCADE puts in every product name
/// ("translator 7.9 3"), which counts the STEP files the process has written,
/// and the instance numbers of a compound's parts.
fn step_body(text: &str) -> String {
    let start = text.find("FILE_NAME(").expect("FILE_NAME");
    let end = start + text[start..].find(");").expect("end of FILE_NAME") + 2;
    let text = format!("{}FILE_NAME();{}", &text[..start], &text[end..]);
    let marker = "STEP translator ";
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find(marker) {
        let after = at + marker.len();
        out.push_str(&rest[..after]);
        let version_end = rest[after..].find(' ').expect("version") + 1;
        out.push_str(&rest[after..after + version_end]);
        let digits = rest[after + version_end..]
            .bytes()
            .take_while(u8::is_ascii_digit)
            .count();
        out.push('N');
        rest = &rest[after + version_end + digits..];
    }
    out.push_str(rest);
    // likewise the number of a placed instance in a file with several bodies
    let marker = "NEXT_ASSEMBLY_USAGE_OCCURRENCE('";
    let mut result = String::new();
    let mut rest = out.as_str();
    while let Some(at) = rest.find(marker) {
        let after = at + marker.len();
        result.push_str(&rest[..after]);
        result.push('N');
        let digits = rest[after..].bytes().take_while(u8::is_ascii_digit).count();
        rest = &rest[after + digits..];
    }
    result.push_str(rest);
    result
}

/// IGES directory and parameter lines; start, global and terminate hold the
/// file name, a time stamp and counts.
fn iges_body(text: &str) -> String {
    text.split_inclusive('\n')
        .filter(|l| l.len() > 72 && matches!(l.as_bytes()[72], b'D' | b'P'))
        .collect()
}

fn latin1(path: &Path) -> String {
    std::fs::read(path)
        .unwrap()
        .iter()
        .map(|&b| b as char)
        .collect()
}

fn compare_props(what: &str, shape: &Shape, want: &Value, wrong: &mut Vec<String>) {
    let p = shape.properties().unwrap();
    let num = |k: &str| want[k].as_f64().unwrap();
    let b = p.bbox.unwrap();
    let (cw, lo, hi) = (
        v3(&want["centre"]),
        v3(&want["bbox_min"]),
        v3(&want["bbox_max"]),
    );
    let ok = close(p.volume, num("volume"))
        && close(p.area, num("area"))
        && (0..3)
            .all(|i| close(p.centre[i], cw[i]) && close(b.min[i], lo[i]) && close(b.max[i], hi[i]))
        && p.faces as u64 == want["faces"].as_u64().unwrap()
        && p.edges as u64 == want["edges"].as_u64().unwrap()
        && p.vertices as u64 == want["vertices"].as_u64().unwrap()
        && p.solids as u64 == want["solids"].as_u64().unwrap();
    if !ok {
        wrong.push(format!("{what}: {p:?} vs {want}"));
    }
}

#[test]
fn files_written_by_the_python_app_read_the_same() {
    sf_kernel::init();
    let fx = fixture("io.json")["shapes"].clone();
    let dir = root().join("oracle/io");
    let mut wrong = Vec::new();
    for (name, entry) in fx.as_object().unwrap() {
        for ext in ["step", "iges", "brep"] {
            let path = dir.join(format!("{name}.{ext}"));
            match io::read_shape(&path) {
                Ok(shape) => compare_props(
                    &format!("{name}.{ext}"),
                    &shape,
                    &entry[ext]["read_back"],
                    &mut wrong,
                ),
                Err(e) => wrong.push(format!("{name}.{ext}: {e}")),
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn the_text_written_matches_what_the_python_app_wrote() {
    sf_kernel::init();
    let fx = fixture("io.json")["shapes"].clone();
    let dir = temp("write");
    let mut wrong = Vec::new();
    for (name, entry) in fx.as_object().unwrap() {
        let check = |ext: &str, text: String, wrong: &mut Vec<String>| {
            if sha(text.as_bytes()) != entry[ext]["body_sha256"].as_str().unwrap() {
                wrong.push(format!(
                    "{name}.{ext}: the written text differs from the reference"
                ));
            }
        };
        let step = dir.join(format!("{name}.step"));
        io::write_step(&build(name), &step).unwrap();
        check("step", step_body(&latin1(&step)), &mut wrong);
        let iges = dir.join(format!("{name}.iges"));
        io::write_iges(&build(name), &iges).unwrap();
        check("iges", iges_body(&latin1(&iges)), &mut wrong);
        let brep = dir.join(format!("{name}.brep"));
        io::write_brep(&build(name), &brep).unwrap();
        check("brep", latin1(&brep), &mut wrong);
    }
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn stl_matches_the_python_app_in_size_triangles_and_bytes() {
    sf_kernel::init();
    let fx = fixture("io.json")["shapes"].clone();
    let dir = temp("stl");
    let mut wrong = Vec::new();
    for (name, entry) in fx.as_object().unwrap() {
        let path = dir.join(format!("{name}.stl"));
        io::write_stl(&build(name), &path, io::StlOptions::default()).unwrap();
        let data = std::fs::read(&path).unwrap();
        let triangles = u32::from_le_bytes(data[80..84].try_into().unwrap());
        let want = &entry["stl"];
        if data.len() as u64 != want["bytes"].as_u64().unwrap()
            || u64::from(triangles) != want["triangles"].as_u64().unwrap()
        {
            wrong.push(format!(
                "{name}: {} bytes {triangles} triangles, want {} / {}",
                data.len(),
                want["bytes"],
                want["triangles"]
            ));
        }
        if data.len() != 84 + 50 * triangles as usize {
            wrong.push(format!(
                "{name}: the binary STL size does not fit its own triangle count"
            ));
        }
        if sha(&data) != want["sha256"].as_str().unwrap() {
            wrong.push(format!("{name}: binary STL bytes differ"));
        }
        let text_path = dir.join(format!("{name}-ascii.stl"));
        io::write_stl(
            &build(name),
            &text_path,
            io::StlOptions {
                ascii: true,
                ..Default::default()
            },
        )
        .unwrap();
        let text = std::fs::read_to_string(&text_path).unwrap();
        let facets = text.matches("facet normal").count() as u64;
        if facets != entry["stl_ascii"]["facets"].as_u64().unwrap()
            || facets != u64::from(triangles)
        {
            wrong.push(format!(
                "{name}: {facets} ASCII facets, want {}",
                entry["stl_ascii"]["facets"]
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn what_this_kernel_writes_it_reads_back_as_the_python_app_reads_its_own() {
    // IGES cannot carry a solid, so it comes back as surfaces (no solids); the
    // reference shows the same. Each format is held to what the reference got.
    sf_kernel::init();
    let fx = fixture("io.json")["shapes"].clone();
    let dir = temp("roundtrip");
    let mut wrong = Vec::new();
    for name in [
        "box",
        "cut_hole",
        "fillet_top_edges",
        "torus",
        "compound_two_boxes",
    ] {
        for ext in ["step", "iges", "brep"] {
            let path = dir.join(format!("{name}.{ext}"));
            io::write_shape(&build(name), &path).unwrap();
            let back = io::read_shape(&path).unwrap();
            compare_props(
                &format!("{name}.{ext}"),
                &back,
                &fx[name][ext]["read_back"],
                &mut wrong,
            );
        }
    }
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn bad_files_and_paths_give_the_python_apps_errors_not_crashes() {
    sf_kernel::init();
    let errors = fixture("io.json")["errors"].clone();
    let want = |label: &str| {
        errors[label]
            .as_str()
            .unwrap_or_else(|| panic!("the reference had no error for {label}"))
            .to_owned()
    };
    let dir = temp("errors");
    let shape = build("box");
    let err = |r: Result<Shape, sf_kernel::KernelError>| r.expect_err("must fail").0;

    for ext in ["step", "iges", "brep"] {
        let junk = dir.join(format!("junk.{ext}"));
        std::fs::write(&junk, "this is not a CAD file").unwrap();
        assert_eq!(
            err(io::read_shape(&junk)),
            want(&format!("read junk.{ext}")),
            "junk.{ext}"
        );
        let empty = dir.join(format!("empty.{ext}"));
        std::fs::write(&empty, "").unwrap();
        assert_eq!(
            err(io::read_shape(&empty)),
            want(&format!("read empty.{ext}")),
            "empty.{ext}"
        );
    }
    std::fs::write(dir.join("a.dxf"), "x").unwrap();
    assert_eq!(err(io::read_shape(&dir.join("a.dxf"))), want("read a.dxf"));
    let missing = err(io::read_shape(&dir.join("nothing.step")));
    assert!(
        missing.starts_with("file not found: ")
            && want("read missing").starts_with("file not found: "),
        "{missing}"
    );
    std::fs::write(dir.join("noext"), "x").unwrap();
    assert_eq!(
        err(io::read_shape(&dir.join("noext"))),
        "unsupported import format: "
    );

    let gone = dir.join("no-such-folder");
    for ext in ["step", "iges", "stl", "brep"] {
        let e = io::write_shape(&shape, &gone.join(format!("x.{ext}")))
            .unwrap_err()
            .0;
        assert_eq!(e, want(&format!("write {ext}")), "write {ext}");
    }
    assert_eq!(
        io::write_shape(&shape, &dir.join("x.dxf")).unwrap_err().0,
        want("write dxf")
    );
    assert!(
        io::write_stl(
            &shape,
            &dir.join("x.stl"),
            io::StlOptions {
                deflection: 0.0,
                ..Default::default()
            }
        )
        .is_err()
    );
}

#[test]
fn an_extension_in_capitals_is_still_the_same_format() {
    sf_kernel::init();
    let dir = temp("caps");
    let shape = build("box");
    for ext in ["STEP", "Stp", "IGES", "BREP"] {
        let path = dir.join(format!("x.{ext}"));
        io::write_shape(&shape, &path).unwrap();
        assert!(
            close(
                io::read_shape(&path).unwrap().properties().unwrap().volume,
                6000.0
            ),
            "{ext}"
        );
    }
}

#[test]
fn many_threads_can_read_and_write_cad_files_at_once() {
    // OpenCASCADE's STEP and IGES translators keep settings in global state, so
    // the kernel takes turns on them; this is what that must hold up against
    sf_kernel::init();
    let dir = temp("threads");
    let handles: Vec<_> = (0..8)
        .map(|t| {
            let dir = dir.clone();
            std::thread::spawn(move || {
                for round in 0..6 {
                    let shape = sf_kernel::box_shape(
                        10.0 + f64::from(t),
                        20.0,
                        30.0 + f64::from(round),
                        [0.0; 3],
                        false,
                    )
                    .unwrap();
                    let want = (10.0 + f64::from(t)) * 20.0 * (30.0 + f64::from(round));
                    for ext in ["step", "iges"] {
                        let path = dir.join(format!("t{t}-r{round}.{ext}"));
                        io::write_shape(&shape, &path).unwrap();
                        let back = io::read_shape(&path).unwrap().properties().unwrap();
                        assert!(
                            close(back.volume, want),
                            "thread {t} round {round} {ext}: {} vs {want}",
                            back.volume
                        );
                    }
                }
            })
        })
        .collect();
    for h in handles {
        h.join().expect("a thread failed");
    }
}
