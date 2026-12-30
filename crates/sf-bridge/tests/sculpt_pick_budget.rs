#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Time budget of picking a sculpt under the pointer (perf track A): a ray against a skin of
//! about 500,000 triangles goes through the tree of the view and not through every triangle.
//! The budget is generous (the study asked 0.1 ms a pick at a million triangles; a release
//! build takes about a microsecond here), so only a pick that walks the whole mesh again trips
//! it.
//!
//! Run in a release build: `cargo test --release -p sf-bridge --test sculpt_pick_budget --
//! --ignored --nocapture`. A debug build measures and prints, and checks no budget.

use std::time::Instant;

use sf_core::model::{DocKind, Document as CoreDoc};
use sf_core::session::Session;
use sf_sculpt::brush::{BrushKind, BrushSpec, Falloff, Symmetry, apply_with};
use sf_sculpt::commands::store::{Entry, Store};
use sf_sculpt::frame::{FrameSpec, SphereFrame};
use sf_sculpt::layer::{Layer, Reach, StretchMode};

const PICK_MS: f64 = 0.1;

fn session(n: u32) -> (Session, String) {
    let mut sc = sf_sculpt::Document::new(FrameSpec::Sphere(SphereFrame::new(50.0)), n);
    let rig = sf_sculpt::Rig::analytic(&sc).unwrap();
    let reach = Reach::of(&rig.skin, &*rig.frame);
    let mut layers = vec![Layer::new("a", StretchMode::AbsoluteDepth)];
    let spec = BrushSpec {
        kind: BrushKind::Draw,
        radius: 20.0,
        depth: 4.0,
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
    .write(&mut doc)
    .unwrap();
    let mut s = Session::new();
    s.add_document(doc, None);
    let id = s.resolve(None).unwrap();
    (s, id)
}

#[test]
#[ignore = "time budget: run with --release -- --ignored"]
fn a_pick_on_500k_triangles_takes_no_time() {
    let (mut s, doc) = session(177);
    let views = sf_bridge::sculpt::views(&mut s, &doc);
    assert!(views[0].triangles.len() > 490_000);
    // a second view of the same skin gets the tree brought up to date, not made anew
    let views = sf_bridge::sculpt::views(&mut s, &doc);
    let v = &views[0];
    let mut times = Vec::new();
    let mut hits = 0;
    for k in 0..200 {
        let a = k as f64 * 0.731;
        let o = [
            200.0 * a.cos(),
            200.0 * a.sin(),
            60.0 * (k as f64 * 0.37).sin(),
        ];
        let d = [-o[0] + (k % 7) as f64, -o[1], -o[2] + (k % 5) as f64 * 3.0];
        let t = Instant::now();
        let p = v.pick(o, d);
        times.push(t.elapsed().as_secs_f64() * 1000.0);
        hits += usize::from(p.is_some());
    }
    assert!(hits > 150, "{hits} hits");
    times.sort_by(|a, b| a.total_cmp(b));
    let ms = times[times.len() / 2];
    println!(
        "pick on {} triangles: {ms:.4} ms (budget {PICK_MS} ms)",
        v.triangles.len()
    );
    if !cfg!(debug_assertions) {
        assert!(
            ms <= PICK_MS,
            "a pick took {ms:.4} ms, over the budget of {PICK_MS} ms"
        );
    }
}
