#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The history of a brush command keeps only what changed (a `SculptDelta`), not a copy of the
//! document. These tests run the same commands in two sessions, one as the program runs and one
//! whose history keeps the documents as they were for every step (as it always did before), and
//! check after every command, undo and redo that both have the same document, the same answers
//! and the same history. In a debug build the session also proves every described step when it
//! makes it (undone and redone it gives the member as it was and as it is).

mod cmd_common;

use cmd_common::{Rig, scratch};
use serde_json::{Value, json};
use sf_core::model::{DocKind, Document};

const MEMBER: &str = "sculpt.json";

/// Two sessions given the same commands: `a` with described steps, `b` with copies.
struct Pair {
    a: Rig,
    b: Rig,
}

impl Pair {
    fn new() -> Pair {
        let a = Rig::new();
        let mut b = Rig::new();
        b.s.set_delta_undo(false);
        Pair { a, b }
    }

    /// The same command in both; the answers must be the same, to the bit.
    fn run(&mut self, name: &str, args: Value) -> Value {
        let x = self.a.call(name, args.clone());
        let y = self.b.call(name, args);
        assert_eq!(x, y, "{name} answered differently");
        self.same(name);
        x
    }

    fn undo(&mut self) -> Value {
        self.run("session.undo", json!({}))
    }

    fn redo(&mut self) -> Value {
        self.run("session.redo", json!({}))
    }

    /// Both documents and both histories are the same.
    fn same(&mut self, after: &str) {
        let ids = self.a.s.ids();
        assert_eq!(ids, self.b.s.ids());
        for id in &ids {
            let da = &self.a.s.entry(Some(id)).unwrap().1.doc;
            let db = &self.b.s.entry(Some(id)).unwrap().1.doc;
            assert_eq!(
                da.extra.get(MEMBER),
                db.extra.get(MEMBER),
                "after {after}: the sculpts of {id} differ"
            );
            assert!(da == db, "after {after}: the documents {id} differ");
        }
        assert_eq!(self.a.s.history(), self.b.s.history(), "after {after}");
        let dirty = |r: &Rig| r.s.snapshot().docs.iter().map(|d| d.2).collect::<Vec<_>>();
        assert_eq!(
            dirty(&self.a),
            dirty(&self.b),
            "after {after}: unsaved flags"
        );
        if self
            .a
            .s
            .entry(None)
            .is_ok_and(|(_, e)| e.doc.extra.contains_key(MEMBER))
        {
            let m = |r: &mut Rig| r.ok("sculpt.mesh", json!({"include_mesh": true}));
            assert_eq!(
                m(&mut self.a),
                m(&mut self.b),
                "after {after}: the meshes differ"
            );
        }
    }
}

fn stroke(layer: &str, p: [f64; 3], depth: f64) -> Value {
    json!({"layer": layer, "point": p, "radius": 5, "depth": depth})
}

fn ball(pair: &mut Pair) {
    pair.run(
        "sculpt.create",
        json!({"name": "ball", "shape": "sphere", "radius": 20, "resolution": 16}),
    );
    pair.run("sculpt.layer_add", json!({"name": "a"}));
}

#[test]
fn strokes_mixed_with_other_commands_undo_and_redo_to_the_same_documents() {
    let mut p = Pair::new();
    ball(&mut p);
    let mut steps = 0;
    for k in 0..6 {
        let t = k as f64 * 0.7;
        p.run(
            "sculpt.stroke",
            stroke("a", [20.0 * t.cos(), 20.0 * t.sin(), 3.0], 1.0),
        );
        steps += 1;
    }
    p.run(
        "sculpt.mask_set",
        json!({"layer": "a", "action": "set", "point": [20, 0, 0], "radius": 6, "value": 0.2}),
    );
    p.run("sculpt.stroke", stroke("a", [19.0, 2.0, 0.0], 2.0));
    // a structural step in the middle: a new layer, its strokes, a weight
    p.run(
        "sculpt.layer_add",
        json!({"name": "b", "mode": "keep_proportions"}),
    );
    p.run("sculpt.stroke", stroke("b", [0.0, 0.0, 20.0], -1.5));
    p.run(
        "sculpt.stroke",
        json!({"layer": "b", "point": [0, 0, 20], "radius": 7, "brush": {"kind": "smooth", "strength": 0.6}}),
    );
    p.run(
        "sculpt.layer_set_weight",
        json!({"layer": "a", "weight": 0.5}),
    );
    p.run(
        "sculpt.stroke",
        json!({"layer": "a", "point": [10, 10, 15], "radius": 4, "depth": -1, "symmetry": {"mirror": ["x"]}}),
    );
    p.run(
        "sculpt.strokes",
        json!({"strokes": [stroke("a", [0.0, 20.0, 0.0], 1.0), stroke("b", [0.0, -20.0, 0.0], 0.5),
                           {"layer": "a", "point": [0, 20, 0], "radius": 5, "brush": {"kind": "pinch"}}]}),
    );
    // a frame change (all offsets follow) and a stroke on the new frame
    p.run("sculpt.resize_frame", json!({"radius": 25}));
    p.run("sculpt.stroke", stroke("a", [25.0, 0.0, 0.0], 1.0));
    steps += 10;
    let depth = p.a.s.history().0.len();
    assert!(depth >= steps, "{depth} steps");
    // back to the start, every step checked, and forward again
    for _ in 0..depth {
        p.undo();
    }
    for _ in 0..depth {
        p.redo();
    }
    // undo past the structural steps, then something new (the redo list goes)
    for _ in 0..7 {
        p.undo();
    }
    p.run("sculpt.stroke", stroke("a", [-20.0, 0.0, 0.0], 1.0));
    assert!(p.a.s.history().1.is_empty());
    for _ in 0..4 {
        p.undo();
    }
    p.redo();
    p.redo();
}

#[test]
fn a_group_of_strokes_is_one_step_and_one_with_another_command_too() {
    let mut p = Pair::new();
    ball(&mut p);
    p.run("session.begin_group", json!({"label": "drag"}));
    for k in 0..8 {
        p.run("sculpt.stroke", stroke("a", [20.0, k as f64, 0.0], 0.4));
    }
    p.run("session.end_group", json!({}));
    assert_eq!(p.a.s.history().0.last().unwrap(), "drag");
    p.run("session.begin_group", json!({"label": "mixed"}));
    p.run("sculpt.stroke", stroke("a", [0.0, 20.0, 0.0], 0.4));
    p.run("sculpt.layer_add", json!({"name": "c"}));
    p.run("sculpt.stroke", stroke("c", [0.0, 20.0, 0.0], 0.4));
    p.run("session.end_group", json!({}));
    for _ in 0..2 {
        p.undo();
    }
    for _ in 0..2 {
        p.redo();
    }
    p.undo();
    p.undo();
    p.undo();
}

#[test]
fn strokes_on_a_masked_layer_and_a_retarget_keep_the_history_in_step() {
    let mut p = Pair::new();
    ball(&mut p);
    p.run("sculpt.stroke", stroke("a", [20.0, 0.0, 0.0], 1.0));
    p.run(
        "sculpt.mask_set",
        json!({"layer": "a", "action": "set", "value": 0}),
    );
    // fully masked: the stroke moves no point (it is still stored on the layer), and a
    // retarget then replays the strokes (a copy step between described ones)
    p.run("sculpt.stroke", stroke("a", [0.0, 20.0, 0.0], 1.0));
    p.run("sculpt.retarget", json!({}));
    p.run("sculpt.stroke", stroke("a", [0.0, 0.0, 20.0], 1.0));
    p.undo();
    p.undo();
    p.undo();
    p.undo();
    p.redo();
}

#[test]
fn strokes_in_two_documents_undo_in_the_order_they_were_made() {
    let mut p = Pair::new();
    ball(&mut p);
    for r in [&mut p.a, &mut p.b] {
        r.s.add_document(Document::new(DocKind::Part), None);
    }
    p.same("a second document");
    ball(&mut p);
    let first = p.a.s.ids()[0].clone();
    let second = p.a.s.ids()[1].clone();
    for k in 0..3 {
        let mut s1 = stroke("a", [20.0, k as f64, 0.0], 1.0);
        s1["doc"] = json!(first);
        p.run("sculpt.stroke", s1);
        let mut s2 = stroke("a", [0.0, 20.0, k as f64], -1.0);
        s2["doc"] = json!(second);
        p.run("sculpt.stroke", s2);
    }
    for _ in 0..6 {
        p.undo();
    }
    for _ in 0..6 {
        p.redo();
    }
}

#[test]
fn a_saved_file_after_undo_and_redo_opens_to_the_same_sculpt() {
    let dir = scratch("undo-delta");
    let mut p = Pair::new();
    ball(&mut p);
    for k in 0..5 {
        p.run("sculpt.stroke", stroke("a", [20.0, 0.0, k as f64], 0.8));
    }
    p.undo();
    p.undo();
    p.redo();
    p.a.s.project_dir = Some(dir.clone());
    p.a.ok("document.save", json!({"path": "delta.sforge"}));
    let mut other = Rig::new();
    other.s.project_dir = Some(dir.clone());
    other.ok("document.open", json!({"path": "delta.sforge"}));
    let m = |r: &mut Rig| r.ok("sculpt.mesh", json!({"include_mesh": true}));
    assert_eq!(m(&mut other), m(&mut p.b));
    let opened = other
        .s
        .entry(None)
        .unwrap()
        .1
        .doc
        .extra
        .get(MEMBER)
        .cloned();
    let reference = p.b.s.entry(None).unwrap().1.doc.extra.get(MEMBER).cloned();
    assert_eq!(opened, reference);
    // and the opened file sculpts and undoes as any other
    other.ok("sculpt.stroke", stroke("a", [0.0, 0.0, 20.0], 1.0));
    other.undo();
    assert_eq!(m(&mut other), m(&mut p.b));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_history_of_strokes_keeps_only_what_they_changed() {
    let mut rig = Rig::new();
    rig.ok(
        "sculpt.create",
        json!({"name": "ball", "shape": "sphere", "radius": 20, "resolution": 24}),
    );
    rig.ok("sculpt.layer_add", json!({"name": "a"}));
    // every point offset first, so a copy of the sculpt would be large
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "point": [20, 0, 0], "radius": 60, "depth": 0.5}),
    );
    let whole = serde_json::to_string(rig.s.entry(None).unwrap().1.doc.extra.get(MEMBER).unwrap())
        .unwrap()
        .len();
    let before = rig.s.history_delta_bytes();
    let n = 40;
    for k in 0..n {
        let t = k as f64 * 0.3;
        rig.ok(
            "sculpt.stroke",
            stroke("a", [20.0 * t.cos(), 20.0 * t.sin(), 0.0], 0.2),
        );
    }
    let per_step = (rig.s.history_delta_bytes() - before) / n;
    assert!(per_step > 0, "the strokes are kept as described steps");
    assert!(
        per_step * 10 < whole,
        "a step keeps {per_step} bytes, the whole sculpt is {whole}"
    );
}
