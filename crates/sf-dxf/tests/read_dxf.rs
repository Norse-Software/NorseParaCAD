#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Reading a DXF file into a sketch: the shapes, the unit, the bulges, what is left out, and the
//! writer's own files read back. Expectations are worked out here from the geometry.

use std::f64::consts::PI;

use sf_dxf::read::{Shape, bulge_arc, import, read};
use sf_sketch::{Plane, Sketch};

fn pairs(items: &[(i64, &str)]) -> String {
    items.iter().map(|(c, v)| format!("{c}\n{v}\n")).collect()
}

fn file(header: &[(i64, &str)], entities: &[(i64, &str)]) -> String {
    let mut s = String::new();
    s += &pairs(&[(0, "SECTION"), (2, "HEADER")]);
    s += &pairs(header);
    s += &pairs(&[(0, "ENDSEC"), (0, "SECTION"), (2, "ENTITIES")]);
    s += &pairs(entities);
    s += &pairs(&[(0, "ENDSEC"), (0, "EOF")]);
    s
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn a_rectangle_of_four_lines_in_inches_becomes_a_closed_profile_in_millimetres() {
    let text = file(
        &[(9, "$INSUNITS"), (70, "1")],
        &[
            (0, "LINE"),
            (8, "0"),
            (10, "0"),
            (20, "0"),
            (11, "2"),
            (21, "0"),
            (0, "LINE"),
            (8, "0"),
            (10, "2"),
            (20, "0"),
            (11, "2"),
            (21, "1"),
            (0, "LINE"),
            (8, "0"),
            (10, "2"),
            (20, "1"),
            (11, "0"),
            (21, "1"),
            (0, "LINE"),
            (8, "0"),
            (10, "0"),
            (20, "1"),
            (11, "0"),
            (21, "0"),
        ],
    );
    let r = read(&text).unwrap();
    assert_eq!(r.mm_per_unit, Some(25.4));
    assert_eq!(r.shapes.len(), 4);
    let mut s = Sketch::new(Plane::xy(), "S");
    let made = import(&mut s, &r, r.mm_per_unit.unwrap(), [0.0, 0.0], &[]);
    assert_eq!(made.lines, 4);
    // four corners, joined: one closed loop of 2 x 1 inches = 50.8 x 25.4 mm
    let (loops, open) = s.chains();
    assert_eq!((loops.len(), open.len()), (1, 0));
    assert_eq!(s.points.len(), 4);
    let b = s.bounds();
    assert!(near(b[0], 0.0) && near(b[1], 0.0), "{b:?}");
    assert!(near(b[2], 50.8) && near(b[3], 25.4), "{b:?}");
}

#[test]
fn circles_arcs_and_the_offset_land_where_the_numbers_say() {
    let text = file(
        &[],
        &[
            (0, "CIRCLE"),
            (8, "holes"),
            (10, "10"),
            (20, "5"),
            (40, "2.5"),
            (0, "ARC"),
            (8, "0"),
            (10, "0"),
            (20, "0"),
            (40, "4"),
            (50, "270"),
            (51, "90"),
        ],
    );
    let r = read(&text).unwrap();
    assert_eq!(
        r.mm_per_unit, None,
        "no unit in the file: the caller chooses"
    );
    let mut s = Sketch::new(Plane::xy(), "S");
    import(&mut s, &r, 2.0, [100.0, -50.0], &[]);
    let circle = s.entities.values().find(|e| e.kind == "circle").unwrap();
    let c = &s.points[&circle.points[0]];
    assert!(near(c.x, 120.0) && near(c.y, -40.0) && near(circle.radius, 5.0));
    // the arc runs from 270 degrees counter-clockwise to 90: the right half, 180 degrees
    let arc = s.entities.values().find(|e| e.kind == "arc").unwrap();
    let (a0, a1) = s.arc_angles(arc.id).unwrap();
    assert!(near((a1 - a0).to_degrees(), 180.0));
    assert!(near(arc.radius, 8.0));
    // only the holes layer
    let mut t = Sketch::new(Plane::xy(), "T");
    let made = import(&mut t, &r, 1.0, [0.0, 0.0], &["holes".to_owned()]);
    assert_eq!((made.circles, made.arcs), (1, 0));
}

#[test]
fn a_polyline_with_a_bulge_has_an_arc_where_the_bulge_is() {
    // a semicircle below the chord from (0, 0) to (2, 0) (bulge 1), closed by a straight line back
    let text = file(
        &[],
        &[
            (0, "LWPOLYLINE"),
            (8, "0"),
            (90, "2"),
            (70, "1"),
            (10, "0"),
            (20, "0"),
            (42, "1"),
            (10, "2"),
            (20, "0"),
        ],
    );
    let r = read(&text).unwrap();
    assert_eq!(r.shapes.len(), 2);
    match &r.shapes[0].1 {
        Shape::Arc(c, radius, a0, a1) => {
            assert!(near(c[0], 1.0) && near(c[1], 0.0) && near(*radius, 1.0));
            assert!(near(*a0, 180.0) && near(*a1, 0.0), "{a0} {a1}");
        }
        other => panic!("an arc, not {other:?}"),
    }
    assert!(matches!(r.shapes[1].1, Shape::Line(..)));
    // a half disc: area pi / 2
    let mut s = Sketch::new(Plane::xy(), "S");
    import(&mut s, &r, 1.0, [0.0, 0.0], &[]);
    let (loops, _) = s.chains();
    assert_eq!(loops.len(), 1);
    let mut pts: Vec<[f64; 2]> = Vec::new();
    for id in &loops[0] {
        let mut p = s.entity_polyline(*id, 720);
        if let (Some(last), Some(first)) = (pts.last(), p.first())
            && (last[0] - first[0]).abs() + (last[1] - first[1]).abs() > 1e-6
        {
            p.reverse();
        }
        pts.extend(p);
    }
    let area = sf_sketch::polygon_area(&pts).abs();
    assert!((area - PI / 2.0).abs() < 1e-3, "{area}");
    // and the bulge formula on a quarter circle: bulge tan(90 / 4) from (1, 0) to (0, 1)
    let q = bulge_arc([1.0, 0.0], [0.0, 1.0], (PI / 8.0).tan()).unwrap();
    match q {
        Shape::Arc(c, radius, a0, a1) => {
            assert!(near(c[0], 0.0) && near(c[1], 0.0) && near(radius, 1.0));
            assert!(near(a0, 0.0) && near(a1, 90.0), "{a0} {a1}");
        }
        other => panic!("{other:?}"),
    }
    // a negative bulge is the same curve the other way round
    match bulge_arc([0.0, 1.0], [1.0, 0.0], -(PI / 8.0).tan()).unwrap() {
        Shape::Arc(c, radius, a0, a1) => {
            assert!(near(c[0], 0.0) && near(radius, 1.0) && near(a0, 0.0) && near(a1, 90.0));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_old_polyline_with_vertex_entities_is_read_and_unknown_entities_are_counted() {
    let text = file(
        &[],
        &[
            (0, "POLYLINE"),
            (8, "0"),
            (66, "1"),
            (70, "0"),
            (0, "VERTEX"),
            (8, "0"),
            (10, "0"),
            (20, "0"),
            (0, "VERTEX"),
            (8, "0"),
            (10, "3"),
            (20, "0"),
            (0, "VERTEX"),
            (8, "0"),
            (10, "3"),
            (20, "4"),
            (0, "SEQEND"),
            (0, "SPLINE"),
            (8, "0"),
            (0, "SPLINE"),
            (8, "0"),
            (0, "TEXT"),
            (8, "0"),
        ],
    );
    let r = read(&text).unwrap();
    assert_eq!(r.shapes.len(), 2, "two segments of three vertices, open");
    assert_eq!(r.skipped.get("SPLINE"), Some(&2));
    assert_eq!(r.skipped.get("TEXT"), Some(&1));
    let mut s = Sketch::new(Plane::xy(), "S");
    import(&mut s, &r, 1.0, [0.0, 0.0], &[]);
    let (loops, open) = s.chains();
    assert_eq!((loops.len(), open.len()), (0, 1));
}

#[test]
fn files_that_are_not_ascii_dxf_are_refused() {
    assert!(read("").is_err());
    assert!(read("hello\nworld\n").is_err());
    assert!(
        read(&pairs(&[
            (0, "SECTION"),
            (2, "HEADER"),
            (0, "ENDSEC"),
            (0, "EOF")
        ]))
        .is_err()
    );
}

#[test]
fn what_the_writer_writes_the_reader_reads_back() {
    let mut s = Sketch::new(Plane::xy(), "S");
    s.add_rectangle([0.0, 0.0], [40.0, 25.0], false);
    s.add_circle([20.0, 12.0], 6.0, false);
    s.add_arc([60.0, 0.0], 10.0, 0.0, PI / 2.0, false);
    let text = sf_dxf::sketch_document(&s).unwrap().file_text();
    let r = read(&text).unwrap();
    let mut back = Sketch::new(Plane::xy(), "B");
    let made = import(&mut back, &r, 1.0, [0.0, 0.0], &[]);
    assert_eq!(
        (made.lines, made.circles, made.arcs),
        (4, 1, 1),
        "{:?}",
        r.shapes
    );
    let circle = back.entities.values().find(|e| e.kind == "circle").unwrap();
    let c = &back.points[&circle.points[0]];
    assert!(near(c.x, 20.0) && near(c.y, 12.0) && near(circle.radius, 6.0));
}
