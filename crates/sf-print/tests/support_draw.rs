#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What the window draws of the supports (`print.support_list` with `meshes` and `overhang`):
//! each made support's triangles in its body's coordinates as modelled, and the overhang of
//! every body on the plate. Expected numbers are worked out here: the mesh's volume is the
//! support's volume, its highest point the support's top, and it stays where it is as modelled
//! when the body is turned on the plate (the support goes with the body); the overhang of the
//! T is the wings' undersides, 2 x 15 x 10, level at z = 20.

mod common;

use common::{Rig, f};
use serde_json::{Value, json};

/// A T: a column 10 x 10 x 20 and a shelf 40 x 10 x 4 on it from x = -15, placed with the
/// middle of its footprint at (100, 100): the model is moved by (95, 95, 0).
fn t_part(rig: &mut Rig) {
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 20}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 10, "c": 4, "origin": [-15, 0, 20]}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
}

fn corners(m: &Value) -> Vec<[f64; 3]> {
    let p: Vec<f64> = m["positions"].as_array().unwrap().iter().map(f).collect();
    p.as_chunks::<3>().0.to_vec()
}

fn triangles(m: &Value) -> Vec<[usize; 3]> {
    let i: Vec<usize> = m["indices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap() as usize)
        .collect();
    i.as_chunks::<3>().0.to_vec()
}

/// The signed volume of a closed mesh (divergence theorem), worked out here.
fn volume(m: &Value) -> f64 {
    let p = corners(m);
    triangles(m)
        .iter()
        .map(|t| {
            let (a, b, c) = (p[t[0]], p[t[1]], p[t[2]]);
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.0
        })
        .sum()
}

fn area(m: &Value) -> f64 {
    let p = corners(m);
    triangles(m)
        .iter()
        .map(|t| {
            let (a, b, c) = (p[t[0]], p[t[1]], p[t[2]]);
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            0.5 * (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt()
        })
        .sum()
}

#[test]
fn the_meshes_are_the_supports_as_modelled_and_go_with_the_body() {
    let mut rig = Rig::new("sup-draw");
    t_part(&mut rig);
    rig.ok(
        "print.support_add",
        json!({"type": "thumbtack", "at": [85, 100]}),
    );
    // without the option there is no mesh
    let plain = rig.ok("print.support_list", json!({}));
    assert!(plain["supports"][0].get("mesh").is_none());
    assert!(plain.get("overhang").is_none());
    let l = rig.ok("print.support_list", json!({"meshes": true}));
    let s = &l["supports"][0];
    let m = &s["mesh"];
    assert_eq!(triangles(m).len() as u64, s["triangles"].as_u64().unwrap());
    assert!(
        (volume(m) - f(&s["volume_mm3"])).abs() < 1e-2,
        "{} vs {}",
        volume(m),
        s["volume_mm3"]
    );
    // as modelled: the tip at 19.8 over (85 - 95, 100 - 95) = (-10, 5); the foot round it, radius 5
    let p = corners(m);
    let top = p.iter().map(|c| c[2]).fold(f64::MIN, f64::max);
    let low = p.iter().map(|c| c[2]).fold(f64::MAX, f64::min);
    assert!((top - 19.8).abs() < 1e-4 && low.abs() < 1e-4, "{top} {low}");
    let xs = p.iter().map(|c| c[0]);
    let (x0, x1) = xs
        .clone()
        .fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
    assert!(
        (x0 + 15.0).abs() < 1e-3 && (x1 + 5.0).abs() < 1e-3,
        "{x0} {x1}"
    );
    // the body turned a quarter on the plate and moved: the support goes with it, so as
    // modelled it is where it was
    rig.ok("print.orient", json!({"rotate": [0, 0, 90]}));
    rig.ok("print.place", json!({"at": [60, 70]}));
    let t = rig.ok("print.support_list", json!({"meshes": true}));
    // (made again on the plate, so its corners come in another order: the same box and volume)
    let m2 = &t["supports"][0]["mesh"];
    let q = corners(m2);
    let bbox = |p: &[[f64; 3]]| {
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for c in p {
            for k in 0..3 {
                lo[k] = lo[k].min(c[k]);
                hi[k] = hi[k].max(c[k]);
            }
        }
        (lo, hi)
    };
    let (a, b) = (bbox(&p), bbox(&q));
    for k in 0..3 {
        assert!(
            (a.0[k] - b.0[k]).abs() < 1e-3 && (a.1[k] - b.1[k]).abs() < 1e-3,
            "{a:?} {b:?}"
        );
    }
    assert!((volume(m) - volume(m2)).abs() < 1e-3);
    // on the plate it stands turned and moved: (x, y) goes to (-y, x), the turned footprint
    // x -10..0, y -15..25 has its middle (-5, 5) put at (60, 70), so (-10, 5) is at (60, 55)
    let at = &t["supports"][0]["at"];
    assert!(
        (f(&at[0]) - 60.0).abs() < 1e-3 && (f(&at[1]) - 55.0).abs() < 1e-3,
        "{at}"
    );
}

#[test]
fn the_overhang_is_the_wings_undersides() {
    let mut rig = Rig::new("sup-draw-over");
    t_part(&mut rig);
    let l = rig.ok("print.support_list", json!({"overhang": true}));
    let o = l["overhang"].as_array().unwrap();
    assert_eq!(o.len(), 1);
    assert_eq!(o[0]["body"], json!("Solid1"));
    assert!((area(&o[0]) - 300.0).abs() < 1e-6, "{}", area(&o[0]));
    assert!((f(&o[0]["area_mm2"]) - 300.0).abs() < 1e-3);
    for c in corners(&o[0]) {
        assert!((c[2] - 20.0).abs() < 1e-9, "{c:?}");
        // not over the column
        assert!(c[0] <= 0.0 + 1e-9 || c[0] >= 10.0 - 1e-9, "{c:?}");
    }
    // turned upside down (180 degrees about X) the shelf's top rests on the plate and every
    // other face looks up or sideways: nothing overhangs
    rig.ok("print.orient", json!({"set": [180, 0, 0]}));
    let l = rig.ok("print.support_list", json!({"overhang": true}));
    assert!(area(&l["overhang"][0]) < 1e-9, "{}", l["overhang"][0]);
    // a steeper rule than the faces: still the level undersides; out of range is refused
    rig.ok("print.orient", json!({"reset": true}));
    let l = rig.ok(
        "print.support_list",
        json!({"overhang": true, "max_overhang_angle": 80}),
    );
    assert!((area(&l["overhang"][0]) - 300.0).abs() < 1e-6);
    let (code, _) = rig.err(
        "print.support_list",
        json!({"overhang": true, "max_overhang_angle": 95}),
    );
    assert_eq!(code, "invalid_input");
}
