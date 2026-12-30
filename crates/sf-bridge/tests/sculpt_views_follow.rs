#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The views of the sculpts after a brush stroke are followed from the view of the version
//! before (only the touched points are worked out again, perf track C): the same view as one made
//! in full, to the bit, after strokes, masks, undo and redo, a layer switched off, on a sphere and
//! on a skin on a body. (A debug build also checks this inside `views` on every call.)

use serde_json::{Value, json};
use sf_bridge::sculpt::{SculptView, followed, views, views_full};
use sf_core::command::CommandRegistry;
use sf_core::session::Session;
use sf_sculpt::commands::store::{Entry, Store};
use sf_sculpt::frame::{FrameSpec, SphereFrame};

fn registry() -> CommandRegistry {
    sf_kernel::init();
    sf_mcp::build_registry()
}

fn ok(reg: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    let r = reg.call(s, name, args).0;
    assert_eq!(r["ok"], json!(true), "{name} failed: {r}");
    r["result"].clone()
}

/// The views, checked against views made in full (all but the revision, which only has to
/// change when the mesh does).
fn check(s: &mut Session, what: &str, last: &mut Vec<SculptView>) {
    let doc = s.resolve(None).unwrap();
    let got = views(s, &doc);
    let mut want = views_full(s, &doc);
    assert_eq!(got.len(), want.len(), "{what}");
    for (g, w) in got.iter().zip(&mut want) {
        w.revision = g.revision;
        assert!(
            g == w,
            "{what}: the view of `{}` is not the view made in full",
            g.name
        );
        assert_eq!(g.volume.to_bits(), w.volume.to_bits(), "{what}");
    }
    for (g, l) in got.iter().zip(last.iter()) {
        let same = g.positions == l.positions && g.heat == l.heat && g.masks == l.masks;
        if !same {
            assert_ne!(
                g.revision, l.revision,
                "{what}: a changed mesh kept its revision"
            );
        }
    }
    *last = got;
}

fn strokes(reg: &CommandRegistry, s: &mut Session, layer: &str, at: impl Fn(usize) -> Value) {
    let mut last = Vec::new();
    check(s, "start", &mut last);
    let before = followed(s);
    for k in 0..4 {
        let mut a = at(k);
        a["layer"] = json!(layer);
        ok(reg, s, "sculpt.stroke", a);
        check(s, &format!("stroke {k}"), &mut last);
    }
    for kind in ["inflate", "smooth", "grab", "flatten"] {
        let mut a = at(7);
        a["layer"] = json!(layer);
        a["brush"]["kind"] = json!(kind);
        if kind == "grab" {
            a["drag"] = json!([1.0, 0.5, 0.0]);
        }
        ok(reg, s, "sculpt.stroke", a);
        check(s, kind, &mut last);
    }
    // a mask, then strokes held back by it
    let mut m = at(2);
    m["layer"] = json!(layer);
    m["action"] = json!("set");
    m["value"] = json!(0.0);
    m["radius"] = json!(3.0);
    m.as_object_mut().unwrap().remove("brush");
    m.as_object_mut().unwrap().remove("depth");
    ok(reg, s, "sculpt.mask_set", m);
    check(s, "mask", &mut last);
    let mut a = at(2);
    a["layer"] = json!(layer);
    ok(reg, s, "sculpt.stroke", a);
    check(s, "masked stroke", &mut last);
    // undo and redo, also past the mask
    for k in 0..3 {
        s.undo().unwrap();
        check(s, &format!("undo {k}"), &mut last);
    }
    for k in 0..2 {
        s.redo().unwrap();
        check(s, &format!("redo {k}"), &mut last);
    }
    // a stroke after the undo (another branch of the steps)
    let mut a = at(3);
    a["layer"] = json!(layer);
    ok(reg, s, "sculpt.stroke", a);
    check(s, "new branch", &mut last);
    s.undo().unwrap();
    s.undo().unwrap();
    check(s, "back over the branch", &mut last);
    assert!(
        followed(s) - before >= 12,
        "the views were made in full, not followed ({})",
        followed(s) - before
    );
    // a command that is not a stroke: the view is made in full again, and right
    ok(
        reg,
        s,
        "sculpt.layer_set_visible",
        json!({"layer": layer, "visible": false}),
    );
    check(s, "hidden layer", &mut last);
    ok(
        reg,
        s,
        "sculpt.layer_set_visible",
        json!({"layer": layer, "visible": true}),
    );
    check(s, "shown layer", &mut last);
    let mut a = at(1);
    a["layer"] = json!(layer);
    ok(reg, s, "sculpt.stroke", a);
    check(s, "stroke after", &mut last);
}

#[test]
fn a_sphere_sculpt_followed_through_strokes_masks_undo_and_redo_is_the_sculpt_made_in_full() {
    let reg = registry();
    let mut s = Session::new();
    ok(&reg, &mut s, "part.new", json!({"title": "Ball"}));
    let sc = sf_sculpt::Document::new(FrameSpec::Sphere(SphereFrame::new(30.0)), 24);
    Store {
        version: 1,
        sculpts: vec![Entry {
            name: "ball".to_owned(),
            sculpt: sc,
        }],
    }
    .write(s.document_mut(None).unwrap())
    .unwrap();
    ok(&reg, &mut s, "sculpt.layer_add", json!({"name": "a"}));
    strokes(&reg, &mut s, "a", |k| {
        json!({"centre": [0.2 + 0.05 * k as f64, 0.5, 1.0], "radius": 6.0, "depth": 0.8,
               "brush": {"kind": "draw", "collide": false}})
    });
}

#[test]
fn a_body_skin_followed_through_strokes_masks_undo_and_redo_is_the_skin_made_in_full() {
    let reg = registry();
    let mut s = Session::new();
    ok(&reg, &mut s, "part.new", json!({"title": "Block"}));
    ok(
        &reg,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    ok(
        &reg,
        &mut s,
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body"}, "resolution": 16}),
    );
    ok(&reg, &mut s, "sculpt.layer_add", json!({"name": "a"}));
    strokes(&reg, &mut s, "a", |k| {
        json!({"point": [10.0 + 3.0 * k as f64, 15.0, 20.0], "radius": 4.0, "depth": 0.6,
               "brush": {"kind": "draw", "collide": false}})
    });
}

/// Milliseconds for the views after one stroke, in a release build, at about 131k and 500k
/// triangles (they took 15 and 64 ms when every view was made in full).
const VIEWS_131K_MS: f64 = 2.0;
const VIEWS_500K_MS: f64 = 6.0;

#[test]
#[ignore = "time budget: run with --release -- --ignored"]
fn the_views_after_a_stroke_on_a_dense_sculpt_are_quick() {
    let reg = registry();
    for (n, budget) in [(91u32, VIEWS_131K_MS), (177, VIEWS_500K_MS)] {
        let mut s = Session::new();
        ok(&reg, &mut s, "part.new", json!({"title": "Ball"}));
        let sc = sf_sculpt::Document::new(FrameSpec::Sphere(SphereFrame::new(50.0)), n);
        Store {
            version: 1,
            sculpts: vec![Entry {
                name: "ball".to_owned(),
                sculpt: sc,
            }],
        }
        .write(s.document_mut(None).unwrap())
        .unwrap();
        ok(&reg, &mut s, "sculpt.layer_add", json!({"name": "a"}));
        let doc = s.resolve(None).unwrap();
        let tris = views(&mut s, &doc)[0].triangles.len();
        let mut ms = Vec::new();
        for k in 0..12 {
            ok(
                &reg,
                &mut s,
                "sculpt.stroke",
                json!({"layer": "a", "centre": [0.2 + 0.01 * k as f64, 0.5, 1.0], "radius": 8.0,
                       "depth": 0.3, "brush": {"kind": "draw", "collide": false}}),
            );
            let t = std::time::Instant::now();
            let v = views(&mut s, &doc);
            ms.push(t.elapsed().as_secs_f64() * 1000.0);
            assert_eq!(v.len(), 1);
        }
        ms.sort_by(|a, b| a.total_cmp(b));
        let median = ms[ms.len() / 2];
        println!("{tris} triangles: views after a stroke {median:.3} ms (median of 12)");
        if !cfg!(debug_assertions) {
            assert!(
                median <= budget,
                "{tris} triangles: {median:.3} ms > {budget} ms"
            );
        }
    }
}
