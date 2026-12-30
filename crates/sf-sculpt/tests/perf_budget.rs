#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Time budgets of the sculpt commands on a dense skin (perf track B): one command, its undo and
//! redo, and the memory of a long history, on a sphere of about 131,000 triangles; and of the
//! brushes, the collision guard and the remesh on skins of 131k and 500k triangles (perf track
//! A: they look only at what is under the brush). The budgets
//! are generous (several times what a release build takes on the machine they were set on), so
//! only a real regression trips them: a command that walks or copies the whole sculpt again.
//!
//! Run in a release build: `cargo test --release -p sf-sculpt --test perf_budget -- --ignored
//! --nocapture`. A debug build measures and prints, and checks no budget.

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::model::{DocKind, Document as CoreDoc};
use sf_core::session::Session;
use sf_sculpt::brush::{BrushKind, BrushSpec, Falloff, Symmetry, apply_with};
use sf_sculpt::commands::store::{Entry, Store};
use sf_sculpt::frame::{FrameSpec, SphereFrame};
use sf_sculpt::layer::{Layer, Reach, StretchMode};
use sf_sculpt::rig::Rig;
use std::time::Instant;

/// Milliseconds per step, in a release build.
const STROKE_MS: f64 = 10.0;
const UNDO_MS: f64 = 2.0;
const BATCH_MS_PER_STROKE: f64 = 2.0;
/// What 200 strokes may keep in the history (the documents as they were kept about 1.5 GB
/// here before the history kept only the changes).
const HISTORY_200_BYTES: usize = 64 << 20;

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

fn ok(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> f64 {
    let t = Instant::now();
    let v = r.call(s, name, args).0;
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(v["ok"], json!(true), "{name}: {v}");
    ms
}

/// A session with one sphere sculpt of about 131k triangles, a tenth of its points offset.
fn dense() -> (CommandRegistry, Session, usize) {
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_sculpt::commands::register(&mut r);
    let mut sc = sf_sculpt::Document::new(FrameSpec::Sphere(SphereFrame::new(50.0)), 91);
    let rig = Rig::analytic(&sc).unwrap();
    let tris = rig.skin.triangles.len();
    let reach = Reach::of(&rig.skin, &*rig.frame);
    let mut layers = vec![Layer::new("a", StretchMode::AbsoluteDepth)];
    let spec = BrushSpec {
        kind: BrushKind::Draw,
        radius: 25.0,
        depth: 2.0,
        strength: 1.0,
        falloff: Falloff::Smooth,
        drag: None,
        collide: false,
    };
    apply_with(
        &mut layers,
        0,
        &rig.skin,
        &*rig.frame,
        [0.25, 0.5, 1.0],
        &spec,
        &Symmetry::default(),
        Some(&reach),
        None,
    );
    sc.layers = layers;
    let mut doc = CoreDoc::new(DocKind::Part);
    Store {
        version: 1,
        sculpts: vec![Entry {
            name: "ball".to_owned(),
            sculpt: sc,
        }],
    }
    .put(&mut doc)
    .unwrap();
    let mut s = Session::new();
    s.add_document(doc, None);
    (r, s, tris)
}

fn stroke(k: usize) -> Value {
    json!({"layer": "a", "centre": [0.30 + 0.004 * (k % 100) as f64, 0.5, 1.0], "radius": 6,
           "depth": 0.3, "brush": {"collide": false}})
}

fn budget(what: &str, ms: f64, limit: f64) {
    println!("{what}: {ms:.3} ms (budget {limit} ms)");
    if !cfg!(debug_assertions) {
        assert!(
            ms <= limit,
            "{what} took {ms:.3} ms, over the budget of {limit} ms"
        );
    }
}

#[test]
#[ignore = "time budget: run with --release -- --ignored"]
fn a_stroke_its_undo_and_redo_on_131k_triangles() {
    let (r, mut s, tris) = dense();
    assert!(tris > 130_000, "{tris} triangles");
    ok(&r, &mut s, "sculpt.stroke", stroke(0));
    let (mut st, mut un, mut re) = (Vec::new(), Vec::new(), Vec::new());
    for k in 1..=20 {
        st.push(ok(&r, &mut s, "sculpt.stroke", stroke(k)));
        un.push(ok(&r, &mut s, "session.undo", json!({})));
        re.push(ok(&r, &mut s, "session.redo", json!({})));
    }
    budget("sculpt.stroke", median(st), STROKE_MS);
    budget("session.undo", median(un), UNDO_MS);
    budget("session.redo", median(re), UNDO_MS);
    let batch: Vec<Value> = (0..50).map(|k| stroke(100 + k)).collect();
    let ms = ok(&r, &mut s, "sculpt.strokes", json!({"strokes": batch}));
    budget(
        "sculpt.strokes, per stroke of 50",
        ms / 50.0,
        BATCH_MS_PER_STROKE,
    );
}

#[test]
#[ignore = "time budget: run with --release -- --ignored"]
fn a_history_of_200_strokes_on_131k_triangles_is_small() {
    let (r, mut s, _) = dense();
    let t = Instant::now();
    for k in 0..200 {
        ok(&r, &mut s, "sculpt.stroke", stroke(k));
    }
    let per = t.elapsed().as_secs_f64() * 1000.0 / 200.0;
    budget("200 strokes, each", per, STROKE_MS);
    let bytes = s.history_delta_bytes();
    println!("history of 200 strokes: {bytes} bytes of described changes");
    assert_eq!(s.history().0.len(), 200);
    assert!(bytes > 0 && bytes <= HISTORY_200_BYTES, "{bytes} bytes");
    let t = Instant::now();
    for _ in 0..200 {
        s.undo().unwrap();
    }
    budget(
        "undo of 200 strokes, each",
        t.elapsed().as_secs_f64() * 1000.0 / 200.0,
        UNDO_MS,
    );
}

// ---------------------------------------------------------------- perf track A: the brushes

/// Milliseconds per step of a brush of radius 8 on a sphere of radius 50 (perf track A, the
/// study's budgets scaled to the skin), in a release build: (131k triangles, 500k triangles).
const DRAW_MS: (f64, f64) = (0.5, 1.0);
const SHAPE_MS: (f64, f64) = (1.0, 2.0);

/// A sphere skin of resolution `n` with bumps on a layer.
fn bumpy(n: u32) -> (SphereFrame, sf_sculpt::Skin, Vec<Layer>, Reach) {
    let frame = SphereFrame::new(50.0);
    let skin = sf_sculpt::Skin::of_kind(sf_sculpt::FrameKind::Sphere, n);
    let reach = Reach::of(&skin, &frame);
    let mut layers = vec![Layer::new("a", StretchMode::AbsoluteDepth)];
    let bump = BrushSpec {
        kind: BrushKind::Draw,
        radius: 12.0,
        depth: 2.5,
        strength: 1.0,
        falloff: Falloff::Smooth,
        drag: None,
        collide: false,
    };
    for k in (0..50).step_by(5) {
        apply_with(
            &mut layers,
            0,
            &skin,
            &frame,
            path(k),
            &bump,
            &Symmetry::default(),
            Some(&reach),
            None,
        );
    }
    (frame, skin, layers, reach)
}

/// The centres of a run of 50 strokes over the sphere.
fn path(k: usize) -> [f64; 3] {
    let t = k as f64 / 50.0;
    [
        0.15 + 0.25 * t,
        0.5 + 0.12 * (t * std::f64::consts::TAU).sin(),
        1.0,
    ]
}

fn brushes_on(n: u32, (draw_ms, shape_ms): (f64, f64)) {
    let (frame, skin, start, reach) = bumpy(n);
    let tris = skin.triangles.len();
    for (kind, depth, drag) in [
        (BrushKind::Draw, 0.4, None),
        (BrushKind::Grab, 0.0, Some([0.5, 0.2, 0.1])),
        (BrushKind::Pinch, 0.0, None),
        (BrushKind::Inflate, 0.3, None),
        (BrushKind::Flatten, 0.0, None),
        (BrushKind::Smooth, 0.0, None),
    ] {
        let mut layers = start.clone();
        let spec = BrushSpec {
            kind,
            radius: 8.0,
            depth,
            strength: 0.6,
            falloff: Falloff::Smooth,
            drag,
            collide: false,
        };
        let mut times = Vec::new();
        for k in 0..50 {
            let t = Instant::now();
            apply_with(
                &mut layers,
                0,
                &skin,
                &frame,
                path(k),
                &spec,
                &Symmetry::default(),
                Some(&reach),
                None,
            );
            times.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        let limit = if kind.replayable() { draw_ms } else { shape_ms };
        budget(
            &format!("{} on {tris} triangles, per step", kind.name()),
            median(times),
            limit,
        );
    }
}

#[test]
#[ignore = "time budget: run with --release -- --ignored"]
fn brushes_on_131k_triangles_look_only_under_the_brush() {
    brushes_on(91, (DRAW_MS.0, SHAPE_MS.0));
}

#[test]
#[ignore = "time budget: run with --release -- --ignored"]
fn brushes_on_500k_triangles_look_only_under_the_brush() {
    brushes_on(177, (DRAW_MS.1, SHAPE_MS.1));
}

/// Milliseconds for a whole remesh of a skin onto one of the same resolution (perf track A: the
/// study's 150 ms for 100k triangles, scaled), in a release build: (131k, 500k triangles).
const REMESH_MS: (f64, f64) = (200.0, 800.0);

fn remesh_on(n: u32, limit: f64) {
    let (frame, skin, layers, _) = bumpy(n);
    let t = Instant::now();
    let (new, out) = sf_sculpt::remesh(&skin, &frame, &layers, n);
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(out.len(), 1);
    assert!(!out[0].is_empty());
    budget(
        &format!("remesh of {} triangles", new.triangles.len()),
        ms,
        limit,
    );
    let edge = 2.0 * std::f64::consts::PI * 50.0 / f64::from(4 * n);
    let reach = sf_sculpt::CarryReach {
        near: 0.35 * edge,
        far: 2.35 * edge,
    };
    let t = Instant::now();
    let out = sf_sculpt::carry_between(&skin, &frame, &layers, &new, &frame, reach);
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    assert!(!out[0].is_empty());
    budget(
        &format!("carry of {} triangles", new.triangles.len()),
        ms,
        limit,
    );
}

#[test]
#[ignore = "time budget: run with --release -- --ignored"]
fn a_remesh_of_131k_triangles_takes_a_moment() {
    remesh_on(91, REMESH_MS.0);
}

#[test]
#[ignore = "time budget: run with --release -- --ignored"]
fn a_remesh_of_500k_triangles_takes_a_moment() {
    remesh_on(177, REMESH_MS.1);
}

/// Milliseconds per step of a draw that stops at surfaces, with one guard for the run (perf
/// track A, the study's budgets), in a release build: (131k, 500k triangles).
const COLLIDE_MS: (f64, f64) = (2.0, 4.0);
/// One `sculpt.stroke` that stops at surfaces on 131k triangles (the session keeps the guard),
/// and one right after an undo (the guard goes back over the undone step).
const COLLIDE_STROKE_MS: f64 = 5.0;
const COLLIDE_AFTER_UNDO_MS: f64 = 15.0;

fn collide_on(n: u32, limit: f64) {
    let (frame, skin, mut layers, reach) = bumpy(n);
    let mut guard = sf_sculpt::collide::Guard::new(&skin, &frame, &layers);
    let spec = BrushSpec {
        kind: BrushKind::Draw,
        radius: 8.0,
        depth: 0.4,
        strength: 0.6,
        falloff: Falloff::Smooth,
        drag: None,
        collide: true,
    };
    let mut times = Vec::new();
    for k in 0..50 {
        let t = Instant::now();
        apply_with(
            &mut layers,
            0,
            &skin,
            &frame,
            path(k),
            &spec,
            &Symmetry::default(),
            Some(&reach),
            Some(&mut guard),
        );
        times.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    budget(
        &format!(
            "draw with collide on {} triangles, per step",
            skin.triangles.len()
        ),
        median(times),
        limit,
    );
}

#[test]
#[ignore = "time budget: run with --release -- --ignored"]
fn strokes_that_stop_at_surfaces_on_131k_triangles() {
    collide_on(91, COLLIDE_MS.0);
    let (r, mut s, _) = dense();
    let with_collide = |k: usize| {
        let mut a = stroke(k);
        a["brush"]["collide"] = json!(true);
        a
    };
    ok(&r, &mut s, "sculpt.stroke", with_collide(0));
    let (mut st, mut after) = (Vec::new(), Vec::new());
    for k in 1..=10 {
        st.push(ok(&r, &mut s, "sculpt.stroke", with_collide(k)));
        ok(&r, &mut s, "session.undo", json!({}));
        after.push(ok(&r, &mut s, "sculpt.stroke", with_collide(50 + k)));
    }
    budget("sculpt.stroke with collide", median(st), COLLIDE_STROKE_MS);
    budget(
        "sculpt.stroke with collide after an undo",
        median(after),
        COLLIDE_AFTER_UNDO_MS,
    );
}

#[test]
#[ignore = "time budget: run with --release -- --ignored"]
fn strokes_that_stop_at_surfaces_on_500k_triangles() {
    collide_on(177, COLLIDE_MS.1);
}
