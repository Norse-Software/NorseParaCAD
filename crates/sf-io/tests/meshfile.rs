//! Reading mesh files (`sf_io::meshfile`): known shapes written here by hand, what the exporters
//! write, and files that are damaged or made to do harm.

#![allow(clippy::unwrap_used)]

use std::io::{Cursor, Write};
use std::path::PathBuf;

use sf_io::exportfmt::{ThreeMfUnit, three_mf};
use sf_io::meshfile::{MAX_TRIANGLES, MeshFile, MeshFileError, MeshKind, check, read, read_bytes};
use zip::write::SimpleFileOptions;

/// The corners of a box from the origin and its twelve triangles, wound outwards.
fn cuboid(a: f64, b: f64, c: f64) -> (Vec<[f64; 3]>, Vec<[u32; 3]>) {
    let p = (0..8)
        .map(|i| {
            [
                if i & 1 == 0 { 0.0 } else { a },
                if i & 2 == 0 { 0.0 } else { b },
                if i & 4 == 0 { 0.0 } else { c },
            ]
        })
        .collect();
    let t = vec![
        [0, 2, 3],
        [0, 3, 1], // z = 0
        [4, 5, 7],
        [4, 7, 6], // z = c
        [0, 1, 5],
        [0, 5, 4], // y = 0
        [2, 6, 7],
        [2, 7, 3], // y = b
        [0, 4, 6],
        [0, 6, 2], // x = 0
        [1, 3, 7],
        [1, 7, 5], // x = a
    ];
    (p, t)
}

fn stl_text(name: &str, p: &[[f64; 3]], t: &[[u32; 3]]) -> String {
    let mut s = format!("solid {name}\n");
    for t in t {
        s += "  facet normal 0 0 0\n    outer loop\n";
        for i in t {
            let [x, y, z] = p[*i as usize];
            s += &format!("      vertex {x} {y} {z}\n");
        }
        s += "    endloop\n  endfacet\n";
    }
    s + &format!("endsolid {name}\n")
}

fn stl_binary(head: &[u8], p: &[[f64; 3]], t: &[[u32; 3]]) -> Vec<u8> {
    let mut out = vec![b' '; 80];
    out[..head.len()].copy_from_slice(head);
    out.extend((t.len() as u32).to_le_bytes());
    for t in t {
        out.extend([0u8; 12]);
        for i in t {
            for c in p[*i as usize] {
                out.extend((c as f32).to_le_bytes());
            }
        }
        out.extend([0u8; 2]);
    }
    out
}

fn obj_text(p: &[[f64; 3]], t: &[[u32; 3]]) -> String {
    let mut s = String::from("# a box\nmtllib none.mtl\no Block\n");
    for [x, y, z] in p {
        s += &format!("v {x} {y} {z}\n");
    }
    for [a, b, c] in t {
        s += &format!("f {}/1/1 {}//1 {}\n", a + 1, b + 1, c + 1);
    }
    s
}

const NS: &str = "xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\"";

/// A 3MF with these members, besides the relations that name `3D/3dmodel.model`.
fn package(members: &[(&str, &str)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut add = |name: &str, body: &str| {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    };
    add(
        "_rels/.rels",
        "<?xml version=\"1.0\"?><Relationships><Relationship Id='r' Target='/3D/3dmodel.model' Type='http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel'/></Relationships>",
    );
    for (n, b) in members {
        add(n, b);
    }
    zip.finish().unwrap().into_inner()
}

fn mesh_xml(p: &[[f64; 3]], t: &[[u32; 3]]) -> String {
    let mut s = String::from("<mesh><vertices>");
    for [x, y, z] in p {
        s += &format!("<vertex x=\"{x}\" y=\"{y}\" z=\"{z}\"/>");
    }
    s += "</vertices><triangles>";
    for [a, b, c] in t {
        s += &format!("<triangle v1=\"{a}\" v2=\"{b}\" v3=\"{c}\" />");
    }
    s + "</triangles></mesh>"
}

fn model(attrs: &str, resources: &str, build: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- made by a test --><model {attrs} {NS}><resources>{resources}</resources><build>{build}</build></model>"
    )
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * b.abs().max(1.0)
}

/// Volume, area and box as expected, and closed.
#[track_caller]
fn is_box(m: &MeshFile, volume: f64, area: f64, lo: [f64; 3], hi: [f64; 3]) {
    let c = check(&m.points, &m.triangles);
    assert!(c.closed(), "{c:?}");
    assert!(!c.inside_out(), "{c:?}");
    assert!(close(c.volume().unwrap(), volume), "{c:?}, wanted {volume}");
    assert!(close(c.area, area), "{c:?}, wanted {area}");
    for k in 0..3 {
        assert!(close(c.min[k], lo[k]) && close(c.max[k], hi[k]), "{c:?}");
    }
}

#[track_caller]
fn refused(r: Result<MeshFile, MeshFileError>, words: &str) -> MeshFileError {
    let e = match r {
        Err(e) => e,
        Ok(m) => panic!(
            "{} triangles were read, wanted `{words}`",
            m.triangles.len()
        ),
    };
    assert!(e.text().contains(words), "`{e}` does not say `{words}`");
    e
}

#[test]
fn a_box_reads_the_same_from_every_format() {
    // 10 x 20 x 30: volume 6000, area 2 (200 + 300 + 600) = 2200
    let (p, t) = cuboid(10.0, 20.0, 30.0);
    let files = [
        (MeshKind::Stl, stl_text("my box", &p, &t).into_bytes()),
        (MeshKind::Stl, stl_binary(b"made by a test", &p, &t)),
        // a binary file that starts as a text one does
        (MeshKind::Stl, stl_binary(b"solid facet", &p, &t)),
        (MeshKind::Obj, obj_text(&p, &t).into_bytes()),
        (
            MeshKind::ThreeMf,
            package(&[(
                "3D/3dmodel.model",
                &model(
                    "unit=\"millimeter\"",
                    &format!(
                        "<object id=\"1\" type=\"model\">{}</object>",
                        mesh_xml(&p, &t)
                    ),
                    "<item objectid=\"1\"/>",
                ),
            )]),
        ),
    ];
    for (kind, bytes) in files {
        let m = read_bytes(&bytes, kind).unwrap_or_else(|e| panic!("{kind:?}: {e}"));
        assert_eq!(m.triangles.len(), 12, "{kind:?}");
        assert_eq!(
            m.points.len(),
            8,
            "{kind:?}: corners at one place are one point"
        );
        assert_eq!(m.groups.len(), 1);
        assert_eq!((m.groups[0].first, m.groups[0].count), (0, 12));
        assert!(m.warnings.is_empty(), "{:?}", m.warnings);
        is_box(&m, 6000.0, 2200.0, [0.0; 3], [10.0, 20.0, 30.0]);
        let unit = (kind == MeshKind::ThreeMf).then_some(ThreeMfUnit::Millimeter);
        assert_eq!(m.unit, unit);
    }
}

#[test]
fn names_of_solids_and_objects_are_kept() {
    let (p, t) = cuboid(1.0, 1.0, 1.0);
    let far: Vec<[f64; 3]> = p.iter().map(|q| [q[0] + 5.0, q[1], q[2]]).collect();
    let two = stl_text("left", &p, &t) + &stl_text("", &far, &t);
    let m = read_bytes(two.as_bytes(), MeshKind::Stl).unwrap();
    let names: Vec<&str> = m.groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["left", "Object 2"]);
    assert_eq!((m.groups[1].first, m.groups[1].count), (12, 12));
    is_box(&m, 2.0, 12.0, [0.0; 3], [6.0, 1.0, 1.0]);
}

#[test]
fn what_the_exporter_writes_in_any_unit_comes_back_the_same_size() {
    let (p, t) = cuboid(25.4, 50.8, 304.8);
    for unit in ThreeMfUnit::ALL {
        let bytes = three_mf(&p, &t, unit, Some("#c0392b"), "Block").unwrap();
        let m = read_bytes(&bytes, MeshKind::ThreeMf).unwrap();
        assert_eq!(m.unit, Some(unit));
        assert_eq!(m.groups[0].name, "Block");
        let c = check(&m.points, &m.triangles);
        let mm3 = c.volume().unwrap() * unit.mm().powi(3);
        assert!(
            (mm3 - 25.4 * 50.8 * 304.8).abs() < 1e-6 * mm3,
            "{unit:?}: {mm3}"
        );
        assert!((c.max[2] * unit.mm() - 304.8).abs() < 1e-9);
    }
}

#[test]
fn a_3mf_places_its_objects_and_their_components() {
    let (p, t) = cuboid(2.0, 3.0, 4.0);
    // a box on its own, moved; and an object of two components, turned a quarter round Z as a
    // whole: (x, y, z) goes to (-y, x, z)
    let resources = format!(
        "<object id=\"1\" name=\"Box &amp; Co\">{}</object><object id=\"2\" name=\"Pair\"><components><component objectid=\"1\"/><component objectid=\"1\" transform=\"1 0 0 0 1 0 0 0 1 10 0 0\"/></components></object><object id=\"3\" type=\"support\">{}</object>",
        mesh_xml(&p, &t),
        mesh_xml(&p, &t)
    );
    let build = "<item objectid=\"1\" transform=\"1 0 0 0 1 0 0 0 1 100 200 300\"/><item objectid=\"2\" transform=\"0 1 0 -1 0 0 0 0 1 0 0 0\"/><item objectid=\"3\"/>";
    let m = read_bytes(
        &package(&[("3D/3dmodel.model", &model("", &resources, build))]),
        MeshKind::ThreeMf,
    )
    .unwrap();
    assert_eq!(
        m.unit,
        Some(ThreeMfUnit::Millimeter),
        "the format's own unit"
    );
    let names: Vec<&str> = m.groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["Box & Co", "Pair"]);
    assert_eq!(m.triangles.len(), 36);
    assert!(
        m.warnings.iter().any(|w| w.contains("1 support")),
        "{:?}",
        m.warnings
    );
    let of = |g: usize| {
        let g = &m.groups[g];
        check(
            &m.points,
            &m.triangles[g.first as usize..(g.first + g.count) as usize],
        )
    };
    let first = of(0);
    assert_eq!(
        (first.min, first.max),
        ([100.0, 200.0, 300.0], [102.0, 203.0, 304.0])
    );
    let pair = of(1);
    // x from 0 to 12 becomes y; y from 0 to 3 becomes x from -3 to 0
    assert_eq!((pair.min, pair.max), ([-3.0, 0.0, 0.0], [0.0, 12.0, 4.0]));
    assert!(close(pair.signed_volume, 48.0), "{pair:?}");
}

#[test]
fn a_mirrored_object_is_not_inside_out() {
    let (p, t) = cuboid(2.0, 3.0, 4.0);
    let m = read_bytes(
        &package(&[(
            "3D/3dmodel.model",
            &model(
                "",
                &format!("<object id=\"1\">{}</object>", mesh_xml(&p, &t)),
                "<item objectid=\"1\" transform=\"-1 0 0 0 1 0 0 0 1 0 0 0\"/>",
            ),
        )]),
        MeshKind::ThreeMf,
    )
    .unwrap();
    is_box(&m, 24.0, 52.0, [-2.0, 0.0, 0.0], [0.0, 3.0, 4.0]);
}

#[test]
fn objects_in_other_model_files_of_the_package_are_found() {
    let (p, t) = cuboid(2.0, 3.0, 4.0);
    let part = model(
        "",
        &format!("<object id=\"7\">{}</object>", mesh_xml(&p, &t)),
        "",
    );
    let root = model(
        "xmlns:p=\"http://schemas.microsoft.com/3dmanufacturing/production/2015/06\" requiredextensions=\"p\"",
        "<object id=\"1\"><components><component p:path=\"/3D/Objects/a.model\" objectid=\"7\" transform=\"1 0 0 0 1 0 0 0 1 0 0 5\"/></components></object>",
        "<item objectid=\"1\"/>",
    );
    let m = read_bytes(
        &package(&[("3D/3dmodel.model", &root), ("3D/Objects/a.model", &part)]),
        MeshKind::ThreeMf,
    )
    .unwrap();
    assert!(m.warnings.is_empty(), "{:?}", m.warnings);
    is_box(&m, 24.0, 52.0, [0.0, 0.0, 5.0], [2.0, 3.0, 9.0]);
    // the same with the other file gone
    refused(
        read_bytes(&package(&[("3D/3dmodel.model", &root)]), MeshKind::ThreeMf),
        "`3D/Objects/a.model` is missing",
    );
}

#[test]
fn tags_of_an_extension_are_not_taken_for_the_mesh() {
    let (p, t) = cuboid(2.0, 3.0, 4.0);
    let inner = mesh_xml(&p, &t).replace("<mesh>", "<mesh><s:vertex x=\"900\" y=\"0\" z=\"0\"/>");
    let m = read_bytes(
        &package(&[(
            "3D/3dmodel.model",
            &model(
                "xmlns:s=\"http://example.org/slice\" requiredextensions=\"s\"",
                &format!("<object id=\"1\">{inner}</object>"),
                "<item objectid=\"1\"/>",
            ),
        )]),
        MeshKind::ThreeMf,
    )
    .unwrap();
    is_box(&m, 24.0, 52.0, [0.0; 3], [2.0, 3.0, 4.0]);
    assert!(
        m.warnings[0].contains("example.org/slice"),
        "{:?}",
        m.warnings
    );
}

#[test]
fn an_obj_with_large_faces_and_numbers_from_the_end() {
    // a prism on an L of six corners, area 3 (a 2 x 2 square less a corner of 1), height 5
    let l = [[0, 0], [2, 0], [2, 1], [1, 1], [1, 2], [0, 2]];
    let mut s = String::from("o L\r\n");
    for z in [0, 5] {
        for [x, y] in l {
            s += &format!("v {x} {y} {z}\r\n");
        }
    }
    s += "f 6 5 4 3 2 1\n";
    s += "f -6 -5 -4 \\\n -3 -2 -1\n";
    for k in 0..6 {
        let n = (k + 1) % 6;
        s += &format!("f {} {} {} {}\n", k + 1, n + 1, n + 7, k + 7);
    }
    let m = read_bytes(s.as_bytes(), MeshKind::Obj).unwrap();
    let c = check(&m.points, &m.triangles);
    assert!(c.closed());
    assert!(close(c.signed_volume, 15.0), "{c:?}");
}

#[test]
fn a_hole_and_a_turned_face_are_seen() {
    let (p, t) = cuboid(1.0, 1.0, 1.0);
    let c = check(&p, &t[1..]);
    // one triangle gone: its three edges have one neighbour left
    assert_eq!((c.open_edges, c.bad_edges, c.volume()), (3, 0, None));
    let mut turned = t.clone();
    turned[0].swap(0, 1);
    let c = check(&p, &turned);
    assert_eq!((c.open_edges, c.bad_edges, c.volume()), (0, 3, None));
    let inside_out: Vec<[u32; 3]> = t.iter().map(|t| [t[0], t[2], t[1]]).collect();
    let c = check(&p, &inside_out);
    assert!(c.closed() && c.inside_out());
    assert!(close(c.volume().unwrap(), 1.0));
}

#[test]
fn a_mesh_far_from_the_origin_keeps_its_volume() {
    let (p, t) = cuboid(1.0, 1.0, 1.0);
    let far: Vec<[f64; 3]> = p.iter().map(|q| q.map(|c| c + 4_000_000.0)).collect();
    let c = check(&far, &t);
    assert!((c.volume().unwrap() - 1.0).abs() < 1e-9, "{c:?}");
}

#[test]
fn a_triangle_that_is_only_a_line_is_left_out() {
    let (p, mut t) = cuboid(1.0, 1.0, 1.0);
    t.push([0, 1, 1]);
    let m = read_bytes(stl_text("x", &p, &t).as_bytes(), MeshKind::Stl).unwrap();
    assert_eq!(m.triangles.len(), 12);
    assert!(
        m.warnings[0].starts_with("1 triangle(s)"),
        "{:?}",
        m.warnings
    );
}

// ------------------------------------------------------------------ files that are damaged

#[test]
fn a_binary_stl_with_a_wrong_header_or_a_missing_end() {
    let (p, t) = cuboid(1.0, 2.0, 3.0);
    let good = stl_binary(b"x", &p, &t);
    let e = refused(
        read_bytes(&good[..good.len() - 30], MeshKind::Stl),
        "the header says 12 triangles, and there are bytes for 11",
    );
    assert_eq!(e.code(), "mesh_damaged");
    // a count of four thousand million: nothing is set aside for it
    let mut huge = good.clone();
    huge[80..84].copy_from_slice(&u32::MAX.to_le_bytes());
    refused(
        read_bytes(&huge, MeshKind::Stl),
        "the header says 4294967295",
    );
    let mut few = good.clone();
    few[80..84].copy_from_slice(&3u32.to_le_bytes());
    refused(read_bytes(&few, MeshKind::Stl), "it says 3 triangles");
    // a few bytes too many are only noted
    let mut tail = good.clone();
    tail.extend(b"more");
    let m = read_bytes(&tail, MeshKind::Stl).unwrap();
    assert!(m.warnings[0].starts_with("4 byte(s)"), "{:?}", m.warnings);
    // no triangles, no bytes, something else altogether
    let e = refused(
        read_bytes(&stl_binary(b"x", &p, &[]), MeshKind::Stl),
        "no triangles",
    );
    assert_eq!(e.code(), "mesh_empty");
    refused(read_bytes(b"", MeshKind::Stl), "empty");
    refused(read_bytes(b"hello", MeshKind::Stl), "not an STL");
}

#[test]
fn numbers_that_are_not_numbers_are_refused() {
    let (p, t) = cuboid(1.0, 2.0, 3.0);
    for (bad, words) in [(f32::NAN, "NaN"), (f32::INFINITY, "inf")] {
        let mut b = stl_binary(b"x", &p, &t);
        b[84 + 50 + 12 + 4..84 + 50 + 12 + 8].copy_from_slice(&bad.to_le_bytes());
        let e = refused(read_bytes(&b, MeshKind::Stl), "triangle 2");
        assert!(e.text().contains(words), "{e}");
    }
    for bad in ["nan", "inf", "1e999", "1,5", "--2"] {
        let s = stl_text("x", &p, &t).replacen("vertex 0 0 0", &format!("vertex 0 {bad} 0"), 1);
        refused(read_bytes(s.as_bytes(), MeshKind::Stl), "line 4");
        let o = obj_text(&p, &t).replacen("v 0 0 0", &format!("v 0 {bad} 0"), 1);
        refused(read_bytes(o.as_bytes(), MeshKind::Obj), "line 4");
        let x = mesh_xml(&p, &t).replacen("y=\"0\"", &format!("y=\"{bad}\""), 1);
        let x = model(
            "",
            &format!("<object id=\"1\">{x}</object>"),
            "<item objectid=\"1\"/>",
        );
        assert!(read_bytes(&package(&[("3D/3dmodel.model", &x)]), MeshKind::ThreeMf).is_err());
    }
    // a number, and far too large to be a length
    let o = obj_text(&p, &t).replacen("v 0 0 0", "v 0 0 1e30", 1);
    refused(
        read_bytes(o.as_bytes(), MeshKind::Obj),
        "a coordinate must be",
    );
}

#[test]
fn a_file_cut_short_anywhere_is_never_taken_for_whole() {
    let (p, t) = cuboid(1.0, 2.0, 3.0);
    let text = stl_text("x", &p, &t);
    let last = text.rfind("endsolid").unwrap() + "endsolid".len();
    for n in 0..last {
        assert!(
            read_bytes(&text.as_bytes()[..n], MeshKind::Stl).is_err(),
            "the first {n} bytes of the text STL were read"
        );
    }
    let binary = stl_binary(b"x", &p, &t);
    for n in 0..binary.len() {
        assert!(
            read_bytes(&binary[..n], MeshKind::Stl).is_err(),
            "{n} bytes"
        );
    }
    let whole = three_mf(&p, &t, ThreeMfUnit::Millimeter, None, "x").unwrap();
    for n in 0..whole.len() {
        assert!(
            read_bytes(&whole[..n], MeshKind::ThreeMf).is_err(),
            "{n} bytes"
        );
    }
    // the model file itself cut short, in an archive that is in order
    let x = model(
        "",
        &format!("<object id=\"1\">{}</object>", mesh_xml(&p, &t)),
        "<item objectid=\"1\"/>",
    );
    for n in 0..x.len() {
        let cut = package(&[("3D/3dmodel.model", &x[..n])]);
        assert!(
            read_bytes(&cut, MeshKind::ThreeMf).is_err(),
            "{n} bytes of XML"
        );
    }
    // an OBJ has no end mark; what a cut can be seen by is a face without its points
    let o = "f 1 2 3\nv 0 0 0\nv 1 0 0\n";
    refused(
        read_bytes(o.as_bytes(), MeshKind::Obj),
        "uses point 3, and the file has 2",
    );
}

#[test]
fn damaged_objs() {
    for (text, words) in [
        ("v 0 0\nf 1 1 1\n", "line 1: a point needs three numbers"),
        ("v 0 0 0\nf 0 1 1\n", "line 2: `0` does not name a point"),
        ("v 0 0 0\nf -2 1 1\n", "line 2: `-2` does not name a point"),
        (
            "v 0 0 0\nf 99999999999999999999 1 1\n",
            "does not name a point",
        ),
        ("v 0 0 0\nf 1 1\n", "line 2: a face needs three points"),
        ("hello\n", "not an OBJ"),
        ("v 0 0 0\n", "no triangles"),
        ("v 0 0 0\nf 1 1 1\n", "only a line or a point"),
        ("v 0 0 0\nf 1 1 1 \\", "cut short"),
        ("\0\0\0\0", "this file is not"),
    ] {
        refused(read_bytes(text.as_bytes(), MeshKind::Obj), words);
    }
}

#[test]
fn damaged_3mfs() {
    let (p, t) = cuboid(1.0, 2.0, 3.0);
    let mesh = format!("<object id=\"1\">{}</object>", mesh_xml(&p, &t));
    let item = "<item objectid=\"1\"/>";
    let read_model = |m: &str| read_bytes(&package(&[("3D/3dmodel.model", m)]), MeshKind::ThreeMf);
    refused(read_bytes(b"solid x", MeshKind::ThreeMf), "not a 3MF");
    refused(
        read_bytes(b"PK\x03\x04nothing", MeshKind::ThreeMf),
        "damaged or cut short",
    );
    refused(
        read_bytes(&package(&[]), MeshKind::ThreeMf),
        "`3D/3dmodel.model` is missing",
    );
    refused(
        read_model(&model("", &mesh.replacen("v1=\"0\"", "v1=\"8\"", 1), item)),
        "uses a point that is not there (the object has 8)",
    );
    refused(
        read_model(&model("", &mesh.replacen("v1=\"0\"", "v1=\"-1\"", 1), item)),
        "does not name three points",
    );
    refused(
        read_model(&model("", &mesh, "<item objectid=\"5\"/>")),
        "object 5 is placed",
    );
    refused(
        read_model(&model(
            "",
            &mesh,
            "<item objectid=\"1\" transform=\"1 0 0\"/>",
        )),
        "not a transform of 12 numbers",
    );
    refused(
        read_model(&model("unit=\"parsec\"", &mesh, item)),
        "`parsec` is not a unit",
    );
    refused(read_model("<html><body/></html>"), "starts with `html`");
    refused(
        read_model("<!DOCTYPE x [<!ENTITY a \"aaaa\">]><model/>"),
        "document type",
    );
    refused(read_model(&model("", "", "")), "no triangles");
    // without a build every object is read, and that is said
    let m = read_model(&model("", &mesh, "")).unwrap();
    assert_eq!(m.triangles.len(), 12);
    assert!(
        m.warnings[0].contains("does not say what is made"),
        "{:?}",
        m.warnings
    );
}

#[test]
fn components_that_never_end_or_multiply_are_stopped() {
    let read_model = |m: &str| read_bytes(&package(&[("3D/3dmodel.model", m)]), MeshKind::ThreeMf);
    let own = "<object id=\"1\"><components><component objectid=\"1\"/></components></object>";
    refused(
        read_model(&model("", own, "<item objectid=\"1\"/>")),
        "component of itself",
    );
    // thirty levels, each twice the one below: a thousand million boxes from a few lines
    let (p, t) = cuboid(1.0, 1.0, 1.0);
    for bottom in [mesh_xml(&p, &t), "<components/>".to_owned()] {
        let mut r = format!("<object id=\"1\">{bottom}</object>");
        for id in 2..=30 {
            let c = format!("<component objectid=\"{}\"/>", id - 1);
            r += &format!("<object id=\"{id}\"><components>{c}{c}</components></object>");
        }
        let e = read_model(&model("", &r, "<item objectid=\"30\"/>")).unwrap_err();
        assert_eq!(e.code(), "mesh_too_large", "{e}");
    }
}

#[test]
fn an_archive_that_unpacks_to_far_more_than_it_is_is_stopped() {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("3D/3dmodel.model", SimpleFileOptions::default())
        .unwrap();
    let blank = vec![b' '; 1 << 20];
    for _ in 0..300 {
        zip.write_all(&blank).unwrap();
    }
    let bytes = zip.finish().unwrap().into_inner();
    assert!(bytes.len() < 1 << 20, "{} bytes hold 300 MB", bytes.len());
    let e = refused(
        read_bytes(&bytes, MeshKind::ThreeMf),
        "unpacks to more than 256 MB",
    );
    assert_eq!(e.code(), "mesh_too_large");
}

#[test]
fn more_triangles_than_the_limit_are_refused() {
    // a fan with one corner too many, in a face of one line
    let mut s = String::from("v 0 0 0\nv 1 0 0\nv 0 1 0\nf");
    for _ in 0..MAX_TRIANGLES / 3 + 2 {
        s += " 1 2 3";
    }
    let e = refused(
        read_bytes(s.as_bytes(), MeshKind::Obj),
        "more than 2000000 triangles",
    );
    assert_eq!(e.code(), "mesh_too_large");
    // and a whole binary STL, one triangle past the limit: 80 bytes, the count, 50 for each
    let n = MAX_TRIANGLES + 1;
    let mut b = vec![0u8; 84 + 50 * n];
    b[80..84].copy_from_slice(&(n as u32).to_le_bytes());
    let e = refused(read_bytes(&b, MeshKind::Stl), "more than 2000000 triangles");
    assert_eq!(e.code(), "mesh_too_large");
}

#[test]
fn a_changed_byte_never_makes_the_reader_fall_over() {
    let (p, t) = cuboid(1.0, 2.0, 3.0);
    let xml = model(
        "unit=\"inch\"",
        &format!("<object id=\"1\" name=\"a\">{}</object>", mesh_xml(&p, &t)),
        "<item objectid=\"1\" transform=\"1 0 0 0 1 0 0 0 1 0 0 0\"/>",
    );
    let files = [
        (MeshKind::Stl, stl_text("x", &p, &t).into_bytes()),
        (MeshKind::Stl, stl_binary(b"x", &p, &t)),
        (MeshKind::Obj, obj_text(&p, &t).into_bytes()),
        (
            MeshKind::ThreeMf,
            three_mf(&p, &t, ThreeMfUnit::Inch, None, "x").unwrap(),
        ),
    ];
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed as usize
    };
    let mut read_well = 0;
    for _ in 0..1500 {
        for (kind, good) in &files {
            let mut b = good.clone();
            for _ in 0..1 + next() % 4 {
                let i = next() % b.len();
                b[i] = next() as u8;
            }
            if let Ok(m) = read_bytes(&b, *kind) {
                // what is let through can be measured: every number names a point
                let c = check(&m.points, &m.triangles);
                assert!(c.area.is_finite());
                read_well += 1;
            }
        }
        // the XML inside an archive that is in order
        let mut b = xml.clone().into_bytes();
        let i = next() % b.len();
        b[i] = 32 + (next() % 95) as u8;
        let b = String::from_utf8(b).unwrap();
        let _ = read_bytes(&package(&[("3D/3dmodel.model", &b)]), MeshKind::ThreeMf);
    }
    assert!(read_well > 0);
}

#[test]
fn files_that_are_not_there_or_not_meshes() {
    let dir = std::env::temp_dir().join(format!("sf-io-meshfile-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let at = |n: &str| -> PathBuf { dir.join(n) };
    let (p, t) = cuboid(1.0, 1.0, 1.0);
    std::fs::write(at("box.STL"), stl_binary(b"x", &p, &t)).unwrap();
    assert_eq!(read(&at("box.STL")).unwrap().triangles.len(), 12);
    refused(read(&at("none.stl")), "no such file");
    std::fs::create_dir_all(at("folder.stl")).unwrap();
    refused(read(&at("folder.stl")), "not an ordinary file");
    std::fs::write(at("a.step"), "x").unwrap();
    let e = refused(read(&at("a.step")), "not a mesh file");
    let shown = e.command_error(&at("a.step"));
    assert!(shown.message.starts_with("a.step: "), "{}", shown.message);
    // an STL that is really a 3MF, and the other way
    std::fs::write(
        at("a.stl"),
        three_mf(&p, &t, ThreeMfUnit::Inch, None, "x").unwrap(),
    )
    .unwrap();
    assert!(read(&at("a.stl")).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
