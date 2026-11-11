#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Independent checks (F9, step 5): the file format from its rules, not from the old program.

use sf_dxf::{DxfDocument, write_edge};
use sf_kernel::{arc_edge_angles, circle_edge, line_edge, spline_edge};
use sf_sketch::Plane;

/// The (code, value) pairs of a file.
fn pairs(text: &str) -> Vec<(i32, String)> {
    let lines: Vec<&str> = text.lines().collect();
    lines
        .chunks(2)
        .map(|c| (c[0].trim().parse().unwrap(), c[1].to_owned()))
        .collect()
}

#[test]
fn a_line_is_a_complete_r12_file() {
    let mut d = DxfDocument::new();
    d.line([1.0, 2.0], [4.5, -2.0], "0");
    let want = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n9\n$INSUNITS\n70\n4\n\
9\n$EXTMIN\n10\n1.000000\n20\n-2.000000\n30\n0.0\n9\n$EXTMAX\n10\n4.500000\n20\n2.000000\n30\n0.0\n0\nENDSEC\n\
0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n1\n0\nLAYER\n2\n0\n70\n0\n62\n7\n6\nCONTINUOUS\n0\nENDTAB\n0\nENDSEC\n\
0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n1.000000\n20\n2.000000\n30\n0.0\n11\n4.500000\n21\n-2.000000\n31\n0.0\n0\nENDSEC\n0\nEOF\n";
    assert_eq!(d.render(), want);
    assert_eq!(d.file_text(), want.replace('\n', "\r\n"));
}

#[test]
fn every_layer_used_is_declared_once_with_a_colour() {
    let mut d = DxfDocument::new();
    for l in ["A", "B", "A", "C", "D", "E", "F", "G", "H"] {
        d.line([0.0, 0.0], [1.0, 1.0], l);
    }
    assert_eq!(d.layers(), ["0", "A", "B", "C", "D", "E", "F", "G", "H"]);
    let p = pairs(&d.render());
    let colours: Vec<&str> = p
        .iter()
        .filter(|(c, _)| *c == 62)
        .map(|(_, v)| v.as_str())
        .collect();
    assert_eq!(colours, ["7", "1", "3", "5", "2", "4", "6", "7", "1"]);
    assert!(p.contains(&(70, "9".to_owned())));
}

#[test]
fn the_extent_is_the_extent_of_what_was_drawn_and_zero_for_nothing() {
    let mut d = DxfDocument::new();
    assert!(d.render().contains("$EXTMIN\n10\n0.000000\n20\n0.000000"));
    d.circle([10.0, 5.0], 2.0, "0");
    let t = d.render();
    assert!(t.contains("$EXTMIN\n10\n8.000000\n20\n3.000000"), "{t}");
    assert!(t.contains("$EXTMAX\n10\n12.000000\n20\n7.000000"));
}

#[test]
fn numbers_have_six_decimals_and_no_negative_zero() {
    let mut d = DxfDocument::new();
    d.line([-1e-9, 0.1234565], [1.0 / 3.0, -2.0], "0");
    let t = d.render();
    assert!(
        t.contains("10\n0.000000\n20\n0.123456\n") || t.contains("10\n0.000000\n20\n0.123457\n")
    );
    assert!(t.contains("11\n0.333333\n"));
    assert!(!t.contains("-0.000000"));
}

#[test]
fn an_arc_wraps_into_one_turn_and_a_whole_turn_is_zero() {
    let mut d = DxfDocument::new();
    d.arc([0.0, 0.0], 5.0, -90.0, 450.0, "0");
    d.arc([0.0, 0.0], 5.0, 720.0, -1e-13, "0");
    let p = pairs(&d.render());
    let angles: Vec<&str> = p
        .iter()
        .filter(|(c, _)| *c == 50 || *c == 51)
        .map(|(_, v)| v.as_str())
        .collect();
    assert_eq!(angles, ["270.000000", "90.000000", "0.000000", "0.000000"]);
}

#[test]
fn text_goes_one_entity_per_line_with_its_alignment() {
    let mut d = DxfDocument::new();
    d.text([0.0, 10.0], 2.0, "one\r\ntwo\n\nthree", "NOTES", "right");
    let p = pairs(&d.render());
    let texts: Vec<&str> = p
        .iter()
        .filter(|(c, _)| *c == 1 && !["AC1009"].contains(&p[0].1.as_str()))
        .map(|(_, v)| v.as_str())
        .collect();
    assert!(texts.contains(&"one") && texts.contains(&"two") && texts.contains(&"three"));
    // each line 1.6 heights below the last; the empty line takes its place but is not written
    let ys: Vec<&str> = p
        .windows(2)
        .filter(|w| w[0].0 == 20 && w[1].0 == 30)
        .map(|w| w[0].1.as_str())
        .collect();
    assert_eq!(&ys[ys.len() - 3..], ["10.000000", "6.800000", "0.400000"]);
    assert_eq!(p.iter().filter(|(c, v)| *c == 72 && v == "2").count(), 3);
    let mut e = DxfDocument::new();
    e.text([0.0, 0.0], 2.0, "", "0", "left");
    e.text([0.0, 0.0], 2.0, "\n\r\n", "0", "left");
    assert!(e.is_empty());
}

#[test]
fn a_polyline_needs_two_points_and_says_if_it_is_closed() {
    let mut d = DxfDocument::new();
    d.polyline(&[[0.0, 0.0]], true, "0");
    assert!(d.is_empty());
    d.polyline(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]], true, "0");
    let p = pairs(&d.render());
    assert!(p.contains(&(90, "3".to_owned())) && p.contains(&(70, "1".to_owned())));
}

#[test]
fn only_what_is_not_ascii_changes_and_dxf_is_added_to_the_name() {
    let mut d = DxfDocument::new();
    d.text([0.0, 0.0], 2.0, "Sørlandet", "0", "left");
    assert!(d.file_text().contains("S?rlandet"));
    let dir = std::env::temp_dir().join(format!("sf-dxf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let written = d.save(&dir.join("plate")).unwrap();
    assert_eq!(written, dir.join("plate.dxf"));
    let again = d.save(&dir.join("PLATE.DXF")).unwrap();
    assert_eq!(again, dir.join("PLATE.DXF"));
    assert_eq!(std::fs::read(&written).unwrap(), d.file_text().into_bytes());
    std::fs::remove_dir_all(dir).unwrap();
}

fn entity_of(edge: &sf_kernel::Shape, plane: &Plane) -> Vec<(i32, String)> {
    let mut d = DxfDocument::new();
    write_edge(&mut d, edge, plane, "0");
    let p = pairs(&d.render());
    let at = p
        .iter()
        .position(|(c, v)| *c == 2 && v == "ENTITIES")
        .unwrap();
    p[at + 1..p.len() - 2].to_vec()
}

#[test]
fn edges_stay_what_they_are() {
    sf_kernel::init();
    let xy = Plane::xy();
    let line = entity_of(&line_edge([0.0, 0.0, 5.0], [3.0, 4.0, 5.0]).unwrap(), &xy);
    assert_eq!(line[0].1, "LINE");
    assert!(line.contains(&(11, "3.000000".into())) && line.contains(&(21, "4.000000".into())));
    let circle = entity_of(
        &circle_edge([1.0, 2.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], 3.0).unwrap(),
        &xy,
    );
    assert_eq!(circle[0].1, "CIRCLE");
    assert!(circle.contains(&(40, "3.000000".into())));
    let arc = arc_edge_angles(
        [0.0; 3],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0],
        2.0,
        0.0,
        std::f64::consts::FRAC_PI_2,
    )
    .unwrap();
    let a = entity_of(&arc, &xy);
    assert_eq!(a[0].1, "ARC");
    assert!(a.contains(&(50, "0.000000".into())) && a.contains(&(51, "90.000000".into())));
    // the same edge seen from the other side of the plane is a circle in the plane still, and its
    // angles turn with the view: seen from below the arc runs 0 to -90, which is 270 to 0
    let below = Plane::new([0.0; 3], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0], "below").unwrap();
    let b = entity_of(&arc, &below);
    assert_eq!(b[0].1, "ARC");
    assert!(
        b.contains(&(50, "270.000000".into())) && b.contains(&(51, "0.000000".into())),
        "{b:?}"
    );
}

#[test]
fn a_circle_that_leans_out_of_the_plane_and_a_spline_become_polylines() {
    sf_kernel::init();
    let xy = Plane::xy();
    let leaning = circle_edge([0.0; 3], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], 5.0).unwrap();
    let e = entity_of(&leaning, &xy);
    assert_eq!(e[0].1, "LWPOLYLINE");
    let spline = spline_edge(&[
        [0.0, 0.0, 0.0],
        [10.0, 5.0, 0.0],
        [20.0, 0.0, 0.0],
        [30.0, 5.0, 0.0],
    ])
    .unwrap();
    let s = entity_of(&spline, &xy);
    assert_eq!(s[0].1, "LWPOLYLINE");
    let points = s
        .iter()
        .find(|(c, _)| *c == 90)
        .unwrap()
        .1
        .parse::<usize>()
        .unwrap();
    // two points would be a straight chord of a curve that bows 5 mm; to 0.01 mm it takes dozens
    assert!(points > 20, "{points} points");
    // and every point it gives is on the curve
    let xs: Vec<f64> = s
        .iter()
        .filter(|(c, _)| *c == 10)
        .map(|(_, v)| v.parse().unwrap())
        .collect();
    let ys: Vec<f64> = s
        .iter()
        .filter(|(c, _)| *c == 20)
        .map(|(_, v)| v.parse().unwrap())
        .collect();
    for (x, y) in xs.iter().zip(&ys) {
        let d = spline.distance_to([*x, *y, 0.0]).unwrap();
        assert!(d < 1e-5, "({x}, {y}) is {d} from the spline");
    }
}
