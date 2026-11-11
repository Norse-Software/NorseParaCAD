#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Differential test (F9, step 5): the toolpath as the DXF file the old program wrote.
//!
//! The 68 cases of the toolpath test, and the 38 sheets of the layout test exported as they are
//! and with `force`: the bytes of every file, and the words of every refusal.

mod common;

use std::collections::HashMap;

use common::{flats_of, report_of, root};
use serde_json::Value;
use sf_assembly::{Library, scope_of};
use sf_cam::{Cam, Rebuild, auto_arrange, export_document, move_part, rebuild, set_cut_face};
use sf_dxf::DxfDocument;
use sf_kernel::Shape;

fn read(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(root().join("oracle").join(name)).unwrap())
        .unwrap()
}

/// The two files hold the same header and the same entities, but not in the same order. Holes of
/// the same size were cut in the order of the last digit of their areas by the old program, which
/// nobody can keep; here they go in the order of their keys.
fn same_cuts_in_another_order(a: &str, b: &str) -> bool {
    let split = |t: &str| {
        let at = t.find("0\r\nSECTION\r\n2\r\nENTITIES\r\n").unwrap();
        let rest = &t[at..];
        let mut parts: Vec<String> = rest.split("0\r\n").skip(1).map(str::to_owned).collect();
        parts.sort();
        (t[..at].to_owned(), parts)
    };
    split(a) == split(b)
}

/// Whether the middle of an arc, run anticlockwise from `a0` to `a1`, is on one of the edges.
fn mid_on(edges: &[Shape], c: [f64; 2], r: f64, a0: f64, a1: f64) -> bool {
    let mid = (a0 + (a1 - a0).rem_euclid(360.0) / 2.0).to_radians();
    let at = [c[0] + r * mid.cos(), c[1] + r * mid.sin(), 0.0];
    edges.iter().any(|e| e.distance_to(at).unwrap() < 1e-4)
}

/// The old file with every arc it ran the long way round turned the right way: an arc whose
/// middle is off the cut, and whose ends the other way round are on it. How many were turned.
fn turn_long_arcs(text: &str, edges: &[Shape]) -> (String, usize) {
    let mut lines: Vec<String> = text.split("\r\n").map(str::to_owned).collect();
    let mut turned = 0;
    let mut i = 0;
    while i + 1 < lines.len() {
        if lines[i] == "0" && lines[i + 1] == "ARC" {
            let value = |lines: &Vec<String>, code: &str| {
                let at = (i..lines.len().min(i + 20))
                    .step_by(2)
                    .find(|&k| lines[k] == code)
                    .unwrap();
                (at + 1, lines[at + 1].parse::<f64>().unwrap())
            };
            let (c, r) = (
                [value(&lines, "10").1, value(&lines, "20").1],
                value(&lines, "40").1,
            );
            let ((ia, a0), (ib, a1)) = (value(&lines, "50"), value(&lines, "51"));
            if !mid_on(edges, c, r, a0, a1) && mid_on(edges, c, r, a1, a0) {
                lines.swap(ia, ib);
                turned += 1;
            }
        }
        i += 1;
    }
    (lines.join("\r\n"), turned)
}

struct Seen {
    wrong: Vec<String>,
    reordered: usize,
    turned: usize,
}

fn edges_of(report: &sf_cam::ToolpathReport) -> Vec<Shape> {
    report.cuts().iter().flat_map(|c| c.edges()).collect()
}

fn check(
    got: Result<DxfDocument, String>,
    want: &Value,
    at: &str,
    seen: &mut Seen,
    edges: &[Shape],
) -> bool {
    let wrong = &mut seen.wrong;
    match (got, want.get("text"), want.get("error")) {
        (Ok(d), Some(t), _) => {
            // the old program wrote a negative zero where noise had a minus sign; this one does not
            let t = t
                .as_str()
                .unwrap()
                .replace("-0.000000\r\n", "0.000000\r\n")
                .replace("\r\n50\r\n360.000000\r\n", "\r\n50\r\n0.000000\r\n")
                .replace("\r\n51\r\n360.000000\r\n", "\r\n51\r\n0.000000\r\n");
            let text = d.file_text();
            let (t, turned) = turn_long_arcs(&t, edges);
            seen.turned += turned;
            let (wrong, reordered) = (&mut seen.wrong, &mut seen.reordered);
            if text != t && same_cuts_in_another_order(&text, &t) {
                *reordered += 1;
            } else if text != t {
                let i = text
                    .bytes()
                    .zip(t.bytes())
                    .position(|(a, b)| a != b)
                    .unwrap_or(text.len().min(t.len()));
                wrong.push(format!(
                    "{at}: differs from byte {i} ({} against {} bytes): {:?} vs {:?}",
                    text.len(),
                    t.len(),
                    &text[i.saturating_sub(30)..(i + 30).min(text.len())],
                    &t[i.saturating_sub(30)..(i + 30).min(t.len())]
                ));
            }
            true
        }
        (Err(e), _, Some(w)) => {
            if e != w.as_str().unwrap() {
                wrong.push(format!("{at}: error {e:?} vs {w}"));
            }
            false
        }
        (Ok(_), _, _) => {
            wrong.push(format!("{at}: should have failed"));
            false
        }
        (Err(e), _, None) => {
            wrong.push(format!("{at}: failed with {e}"));
            false
        }
    }
}

#[test]
fn every_toolpath_is_cut_out_as_the_python_app_wrote_it() {
    sf_kernel::init();
    let fx = read("dxf.json");
    let flats = flats_of(&read("toolpaths.json"));
    let cases = read("toolpaths.json");
    let want = fx["toolpaths"].as_object().unwrap();
    assert_eq!(
        want.len(),
        68,
        "the fixture changed size: read why before changing this"
    );
    let (mut seen, mut files) = (
        Seen {
            wrong: vec![],
            reordered: 0,
            turned: 0,
        },
        0,
    );
    for (name, case) in cases["cases"].as_object().unwrap() {
        let report = report_of(&case["input"], &flats);
        files += usize::from(check(
            sf_cam::toolpath_document(&report),
            &want[name],
            name,
            &mut seen,
            &edges_of(&report),
        ));
    }
    let Seen {
        wrong,
        reordered,
        turned,
    } = seen;
    println!("{reordered} of {files} toolpath files reordered, {turned} arcs turned");
    assert!(turned >= 10, "{turned} arcs turned");
    assert!(files >= 55, "{files} files written");
    assert!(
        reordered <= 4,
        "{reordered} files cut their equal holes in another order"
    );
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

fn built(sc: &Value) -> Rebuild {
    let base = root().join("oracle/examples/plywood-tote");
    let model = sc["input"].as_object().unwrap().clone();
    let mut cam = Cam::from_model(&model);
    let scope = scope_of(&model);
    let mut library = Library::new();
    let mut now = rebuild(&mut cam, &scope, &base, &mut library);
    for op in sc["ops"].as_array().unwrap() {
        let op = op.as_array().unwrap();
        match op[0].as_str().unwrap() {
            "arrange" => {
                let profiles: HashMap<i64, _> = now
                    .parts
                    .iter()
                    .filter_map(|s| s.profile.clone().map(|p| (s.id, p)))
                    .collect();
                auto_arrange(&mut cam, &profiles, &scope, op[1].as_bool().unwrap());
            }
            "move" => {
                let position = op[2]
                    .as_array()
                    .map(|a| [a[0].as_f64().unwrap(), a[1].as_f64().unwrap()]);
                move_part(
                    &mut cam,
                    op[1].as_i64().unwrap(),
                    position,
                    op[3].as_f64(),
                    op[4].as_bool(),
                );
            }
            "rebuild" => now = rebuild(&mut cam, &scope, &base, &mut library),
            "set_cut_face" => {
                let id = op[1].as_i64().unwrap();
                let body = now.state(id).unwrap().shape.clone().unwrap();
                let face = body
                    .faces()
                    .unwrap()
                    .remove(op[2].as_u64().unwrap() as usize);
                set_cut_face(&mut cam, id, &body, &face);
            }
            other => panic!("{other}"),
        }
    }
    rebuild(&mut cam, &scope, &base, &mut library)
}

#[test]
fn every_sheet_is_exported_or_refused_as_the_python_app_did() {
    sf_kernel::init();
    let fx = read("dxf.json");
    let nests = read("nests.json");
    let want = fx["nests"].as_object().unwrap();
    assert_eq!(
        want.len(),
        38,
        "the fixture changed size: read why before changing this"
    );
    let (mut seen, mut files, mut refused) = (
        Seen {
            wrong: vec![],
            reordered: 0,
            turned: 0,
        },
        0,
        0,
    );
    for (name, sc) in nests.as_object().unwrap() {
        let toolpath = built(sc).report.toolpath;
        for (mode, force) in [("plain", false), ("forced", true)] {
            let ok = check(
                export_document(&toolpath, force),
                &want[name][mode],
                &format!("{name}.{mode}"),
                &mut seen,
                &edges_of(&toolpath),
            );
            files += usize::from(ok);
            refused += usize::from(!ok);
        }
    }
    let Seen {
        wrong,
        reordered,
        turned,
    } = seen;
    println!("{reordered} of {files} nest files reordered, {turned} arcs turned");
    assert!(turned >= 100, "{turned} arcs turned");
    assert!(
        files >= 60 && refused >= 8,
        "{files} files, {refused} refused"
    );
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
