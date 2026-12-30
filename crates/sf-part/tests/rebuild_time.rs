#![allow(clippy::unwrap_used, clippy::expect_used)]
//! How long a rebuild takes, and where the time goes (`docs/KERNEL-MEASURED.md`).
//!
//! The normal test builds a small form of the generated part and checks its volume by formula.
//! The measurement is
//! `cargo test --release -p sf-part --test rebuild_time -- --ignored --nocapture`.

mod common;

use std::f64::consts::PI;
use std::time::Instant;

use common::{feature, part, rect, root, sketch_feature};
use serde_json::{Map, Value, json};
use sf_core::model::DocKind;
use sf_kernel::{CurveType, Shape};
use sf_naming::{RefKind, RefSet};

/// Times a measurement is repeated: the small parts are cheap and noisy, the large one is slow.
const RUNS: usize = 15;
const RUNS_LARGE: usize = 7;

/// The reference to the circle edge of radius `r` centred at `at`, on the body as built.
fn circle_ref(features: &[Value], at: [f64; 3], r: f64) -> Value {
    let built = sf_part::rebuild(&part(features.to_vec()), "");
    assert!(built.errors.is_empty(), "{:?}", built.errors);
    let body: Shape = built.bodies[0].shape.clone();
    let edge = body
        .edges()
        .unwrap()
        .into_iter()
        .find(|e| {
            if e.curve_type().unwrap() != CurveType::Circle {
                return false;
            }
            let b = e.bounding_box().unwrap().unwrap();
            (0..3).all(|k| (0.5 * (b.min[k] + b.max[k]) - at[k]).abs() < 1e-4)
                && (b.max[0] - b.min[0] - 2.0 * r).abs() < 1e-4
        })
        .expect("the circle edge");
    let mut set = RefSet::new();
    set.capture_from(&body, RefKind::Edge, &[edge]).unwrap();
    Value::Array(set.to_json())
}

/// A plate with `units` cells of five features each: a boss, a rounded boss top, a hole through,
/// a chamfered hole mouth and a pocket. 2 + 5 * units features.
fn generated(units: usize) -> Map<String, Value> {
    let mut f = vec![
        sketch_feature(1, "XY", json!([rect([0.0, 0.0], [400.0, 300.0])])),
        feature("extrude", 2, json!({"sketch_id": 1, "distance": "10"})),
    ];
    for u in 0..units {
        let (x, y) = (50.0 * (u % 8) as f64, 50.0 * (u / 8) as f64);
        let (cx, cy) = (x + 15.0, y + 25.0);
        let at = |x: f64, y: f64, z: f64| json!([x.to_string(), y.to_string(), z.to_string()]);
        let next = |f: &Vec<Value>| f.len() as i64 + 1;
        f.push(feature(
            "primitive",
            next(&f),
            json!({"kind": "cylinder", "a": "10", "b": "10", "operation": "join",
                   "origin": at(cx, cy, 10.0)}),
        ));
        let refs = circle_ref(&f, [cx, cy, 20.0], 10.0);
        f.push(feature(
            "fillet",
            next(&f),
            json!({"radius": "2", "refs": refs}),
        ));
        f.push(feature(
            "primitive",
            next(&f),
            json!({"kind": "cylinder", "a": "4", "b": "22", "operation": "cut",
                   "origin": at(cx, cy, -1.0)}),
        ));
        let refs = circle_ref(&f, [cx, cy, 20.0], 4.0);
        f.push(feature(
            "chamfer",
            next(&f),
            json!({"distance": "1", "refs": refs}),
        ));
        f.push(feature(
            "primitive",
            next(&f),
            json!({"kind": "box", "a": "12", "b": "12", "c": "6", "operation": "cut",
                   "origin": at(x + 32.0, y + 19.0, 5.0)}),
        ));
    }
    part(f)
}

/// The volume of [`generated`]: the plate, and for each cell the boss, less what the round takes
/// off its top (area r^2 (1 - pi/4), turned at the radius of its centroid), less the hole, less
/// the chamfer (area d^2/2, centroid d/3 out from the hole), less the pocket.
fn expected(units: usize) -> f64 {
    let (r, d) = (2.0_f64, 1.0_f64);
    let spandrel = r * r * (1.0 - PI / 4.0);
    let centre = r * (10.0 - 3.0 * PI) / (3.0 * (4.0 - PI));
    let unit = PI * 100.0 * 10.0
        - spandrel * 2.0 * PI * (10.0 - centre)
        - PI * 16.0 * 20.0
        - d * d / 2.0 * 2.0 * PI * (4.0 + d / 3.0)
        - 12.0 * 12.0 * 5.0;
    400.0 * 300.0 * 10.0 + units as f64 * unit
}

fn volume(built: &sf_part::Rebuilt) -> f64 {
    built.shape().unwrap().properties().unwrap().volume
}

#[test]
fn the_generated_part_has_the_volume_worked_out_by_hand() {
    sf_kernel::init();
    let built = sf_part::rebuild(&generated(2), "");
    assert!(built.errors.is_empty(), "{:?}", built.errors);
    let (got, want) = (volume(&built), expected(2));
    assert!((got - want).abs() < 1e-6 * want, "{got} {want}");
}

fn example(name: &str) -> (Map<String, Value>, String) {
    let path = root().join("examples").join(name);
    let doc = sf_io::sforge::read(&path, Some(DocKind::Part)).unwrap();
    (
        doc.model,
        path.parent().unwrap().to_str().unwrap().to_owned(),
    )
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// `(median, least, most)` of some times in milliseconds.
fn spread(mut v: Vec<f64>) -> (f64, f64, f64) {
    let m = median(&mut v);
    (m, v[0], v[v.len() - 1])
}

fn timed(model: &Map<String, Value>, base: &str) -> (f64, sf_part::Rebuilt) {
    let start = Instant::now();
    let built = sf_part::rebuild(model, base);
    (start.elapsed().as_secs_f64() * 1000.0, built)
}

/// Every part in `examples/`, whole.
fn whole_examples() {
    let mut names = Vec::new();
    for dir in std::fs::read_dir(root().join("examples")).unwrap() {
        let dir = dir.unwrap().path();
        let Ok(files) = std::fs::read_dir(&dir) else {
            continue;
        };
        for f in files {
            let p = f.unwrap().path();
            if p.extension().is_some_and(|e| e == "sforge")
                && sf_io::sforge::peek_kind(&p).unwrap() == DocKind::Part
            {
                names.push(
                    p.strip_prefix(root().join("examples"))
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .to_owned(),
                );
            }
        }
    }
    names.sort();
    println!("\nexample parts, whole rebuild, ms (median of {RUNS}, least, most)");
    for name in names {
        let (model, base) = example(&name);
        let count = model["features"].as_array().map_or(0, Vec::len);
        let mut times = Vec::new();
        let mut errors = 0;
        for _ in 0..RUNS {
            let (t, built) = timed(&model, &base);
            times.push(t);
            errors = built.errors.len();
        }
        let (m, lo, hi) = spread(times);
        println!("{name:<34} {count:>3} features {m:>9.2} {lo:>9.2} {hi:>9.2}  errors {errors}");
    }
}

/// The times to build the first `k` features, for each `k` asked for: `(least, median, most)`.
/// The runs go round all the cuts in turn, so a busy spell does not fall on one cut only.
fn cuts(model: &Map<String, Value>, base: &str, ks: &[usize], runs: usize) -> Vec<[f64; 3]> {
    let mut times = vec![Vec::new(); ks.len()];
    let _warm = timed(model, base);
    for _ in 0..runs {
        for (i, k) in ks.iter().enumerate() {
            let mut m = model.clone();
            m.insert("rollback".into(), json!(k));
            let (t, built) = timed(&m, base);
            assert!(built.errors.is_empty(), "{:?}", built.errors);
            times[i].push(t);
        }
    }
    times
        .into_iter()
        .map(|v| {
            let (m, lo, hi) = spread(v);
            [lo, m, hi]
        })
        .collect()
}

/// Time per feature, as the difference between the least time with it and the least without.
/// The least of many runs is the figure a busy machine disturbs least.
fn per_feature(title: &str, model: &Map<String, Value>, base: &str, which: &[usize], runs: usize) {
    let features = model["features"].as_array().unwrap();
    let n = features.len();
    let mut ks: Vec<usize> = which.iter().flat_map(|&k| [k - 1, k]).chain([n]).collect();
    ks.sort_unstable();
    ks.dedup();
    let got = cuts(model, base, &ks, runs);
    let at = |k: usize| got[ks.binary_search(&k).unwrap()];
    let [lo, m, hi] = at(n);
    println!(
        "\n== {title}: {n} features, whole rebuild least {lo:.2} median {m:.2} most {hi:.2} ms"
    );
    println!("feature, type, ms added (difference of least times, difference of medians)");
    for &k in which {
        let kind = features[k - 1]["type"].as_str().unwrap();
        let (with, without) = (at(k), at(k - 1));
        println!(
            "{k:>3} {kind:<10} {:>9.2} {:>9.2}",
            with[0] - without[0],
            with[1] - without[1]
        );
    }
}

#[test]
#[ignore = "a measurement; see docs/KERNEL-MEASURED.md"]
fn measure_rebuild() {
    sf_kernel::init();
    whole_examples();
    let (m, base) = example("angle_bracket/Angle Bracket.sforge");
    per_feature("small (Angle Bracket)", &m, &base, &[1, 2, 3, 4], RUNS);
    let (m, base) = example("dragon/wing.sforge");
    let all: Vec<usize> = (1..=14).collect();
    per_feature("middle (dragon wing)", &m, &base, &all, RUNS);
}

/// Some minutes. The growth of the whole time with the number of features, then the features of
/// the first, the middle and the last cell one by one.
#[test]
#[ignore = "a measurement; see docs/KERNEL-MEASURED.md"]
fn measure_rebuild_large() {
    sf_kernel::init();
    let big = generated(24);
    let built = sf_part::rebuild(&big, "");
    assert!(built.errors.is_empty(), "{:?}", built.errors);
    let (got, want) = (volume(&built), expected(24));
    assert!((got - want).abs() < 1e-6 * want, "{got} {want}");
    let shape = built.shape().unwrap();
    println!(
        "generated part: {} faces, {} edges",
        shape.faces().unwrap().len(),
        shape.edges().unwrap().len()
    );
    let ks = [2, 32, 62, 92, 122];
    println!("features built, ms (least, median, most)");
    for (k, [lo, m, hi]) in ks.iter().zip(cuts(&big, "", &ks, RUNS_LARGE)) {
        println!("{k:>4} {lo:>9.1} {m:>9.1} {hi:>9.1}");
    }
    // cells 1, 12 and 24: features 3..=7, 58..=62 and 118..=122
    let some: Vec<usize> = (3..=7).chain(58..=62).chain(118..=122).collect();
    per_feature("large (generated)", &big, "", &some, RUNS_LARGE);
}
