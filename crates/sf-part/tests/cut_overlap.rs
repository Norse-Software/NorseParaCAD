#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The 3D section view on a shape of several solids that run into each other: each is cut as if it
//! were alone. A block 40 x 40 x 14 with a hole 5 across through its middle and a rod 6 across and
//! 20 long in it; the volumes are worked out here.

use std::f64::consts::PI;

use serde_json::json;
use sf_kernel::{BoolOp, Shape, boolean, box_shape, compound, cylinder};
use sf_part::commands::{CutCombine, CutPlane, cut_open, cut_with};

fn both() -> Shape {
    sf_kernel::init();
    let block = box_shape(40.0, 40.0, 14.0, [0.0; 3], false).unwrap();
    let hole = cylinder(2.5, 20.0, [20.0, 20.0, -3.0], [0.0, 0.0, 1.0]).unwrap();
    let block = boolean(&block, &hole, BoolOp::Cut).unwrap();
    let rod = cylinder(3.0, 20.0, [20.0, 20.0, -2.0], [0.0, 0.0, 1.0]).unwrap();
    compound(&[&block, &rod])
}

fn whole() -> f64 {
    (1600.0 - PI * 6.25) * 14.0 + PI * 9.0 * 20.0
}

fn volume(s: Option<Shape>) -> f64 {
    s.map_or(0.0, |s| s.properties().unwrap().volume)
}

#[test]
fn one_plane_takes_half_of_each_solid() {
    for keep in ["below", "above"] {
        let s = serde_json::from_value(json!({"axis": "x", "position": 20, "keep": keep})).unwrap();
        let left = volume(cut_open(&both(), &s).unwrap());
        assert!((left - whole() / 2.0).abs() < 1e-3, "{keep}: {left}");
    }
    // past everything: nothing is left, and that is no error
    let s = serde_json::from_value(json!({"axis": "x", "position": -5, "keep": "below"})).unwrap();
    assert!(cut_open(&both(), &s).unwrap().is_none());
}

#[test]
fn two_planes_that_take_a_quarter_take_it_from_each_solid() {
    let planes: Vec<CutPlane> = serde_json::from_value(json!([
        {"axis": "x", "position": 20, "keep": "below"},
        {"axis": "y", "position": 20, "keep": "below"}
    ]))
    .unwrap();
    let left = volume(cut_with(&both(), &planes, CutCombine::All).unwrap());
    assert!((left - whole() * 0.75).abs() < 1e-3, "{left}");
    let left = volume(cut_with(&both(), &planes, CutCombine::Any).unwrap());
    assert!((left - whole() * 0.25).abs() < 1e-3, "{left}");
}
