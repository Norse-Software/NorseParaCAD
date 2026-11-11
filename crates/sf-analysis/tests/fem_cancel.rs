#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Progress and cancel of the finite element check (wave 2B): a deliberately large check is
//! stopped from another thread at a chosen stage, answers `cancelled` within about a second,
//! leaves the document, the history and the files as they were, takes itself off the job board,
//! and the next check runs as usual. `benchmark_plate_times` (ignored; release) prints the times
//! of each step of the F17.5 benchmark plate.
//!
//! The tests skip (and say `SKIPPED`) when the mesher library is not there;
//! `SF_NETGEN_REQUIRE=1` makes that a failure.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use common::*;
use serde_json::{Value, json};
use sf_core::progress::{Jobs, board};

fn mesher() -> bool {
    match sf_netgen::Mesher::load() {
        Ok(_) => true,
        Err(e) => {
            assert!(
                std::env::var("SF_NETGEN_REQUIRE").as_deref() != Ok("1"),
                "the mesher is required: {e}"
            );
            eprintln!("SKIPPED: {e}");
            false
        }
    }
}

/// A block 100 x 50 x 50 of S235 held at x = 0 with a force on x = 100, meshed at 4 mm (about
/// 50 000 nodes): many seconds of meshing and solving in a debug build.
fn large_block(label: &str) -> Rig {
    let mut rig = Rig::new(label);
    rig.bar(100.0, 50.0, 50.0);
    rig.material("Steel S235");
    rig.support([0.0, 25.0, 25.0], "fixed");
    rig.force([100.0, 25.0, 25.0], 1000.0, [0.0, 0.0, -1.0]);
    rig.ok(
        "analysis.set_options",
        json!({"method": "fem", "mesh_size": 4}),
    );
    rig
}

/// Everything about the session that a check must not change: the documents (id, generation,
/// unsaved), the history depth, the part's model and the files in the project folder.
fn state(rig: &mut Rig) -> String {
    let snap = rig.s.snapshot();
    let model = serde_json::to_string(&rig.s.entry(None).unwrap().1.doc.model).unwrap();
    let mut files: Vec<String> = std::fs::read_dir(&rig.dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    format!(
        "{:?} {} {} {model} {files:?}",
        snap.docs, snap.history_depth, snap.redo_depth
    )
}

/// Run `command` on the large block and cancel it `delay` after a stage starting with `stage`
/// shows on the job board. Gives the answer, the seconds from the cancel to the answer, and the
/// stages seen.
fn cancel_at(
    rig: &mut Rig,
    command: &str,
    args: Value,
    stage: &str,
    delay: Duration,
) -> (Value, f64, Vec<String>) {
    let jobs: Arc<Jobs> = board(&mut rig.s);
    let asked: Arc<std::sync::Mutex<Option<Instant>>> = Arc::default();
    let seen: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    let done = Arc::new(AtomicBool::new(false));
    let watcher = {
        let (jobs, asked, seen, done) = (
            Arc::clone(&jobs),
            Arc::clone(&asked),
            Arc::clone(&seen),
            Arc::clone(&done),
        );
        let stage = stage.to_owned();
        std::thread::spawn(move || {
            let mut since: Option<Instant> = None;
            while !done.load(Ordering::SeqCst) {
                if let Some(j) = jobs.list().first() {
                    let mut s = seen.lock().unwrap();
                    if s.last() != Some(&j.stage) {
                        s.push(j.stage.clone());
                    }
                    if j.stage.starts_with(&stage) {
                        since.get_or_insert_with(Instant::now);
                    }
                    if since.is_some_and(|t| t.elapsed() >= delay) && !j.cancel_requested {
                        *asked.lock().unwrap() = Some(Instant::now());
                        assert!(jobs.cancel(j.id));
                    }
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        })
    };
    let answer = rig.run(command, args);
    let ended = Instant::now();
    done.store(true, Ordering::SeqCst);
    watcher.join().unwrap();
    let took = asked
        .lock()
        .unwrap()
        .map_or(f64::NAN, |t| ended.duration_since(t).as_secs_f64());
    let seen = seen.lock().unwrap().clone();
    (answer, took, seen)
}

#[test]
fn a_large_check_is_cancelled_within_a_second_and_leaves_everything_as_it_was() {
    if !mesher() {
        return;
    }
    let mut rig = large_block("fem-cancel");
    let before = state(&mut rig);
    for (command, stage, delay) in [
        ("analysis.check", "Meshing the volume", 300),
        ("analysis.check", "Element stiffness", 0),
        ("analysis.report", "Meshing the surface", 100),
    ] {
        let args = if command == "analysis.report" {
            json!({"path": "cancelled-report"})
        } else {
            json!({"overlay": true})
        };
        let (answer, took, seen) =
            cancel_at(&mut rig, command, args, stage, Duration::from_millis(delay));
        eprintln!("{command} cancelled in {stage:?}: answered {took:.3} s later; stages {seen:?}");
        assert_eq!(answer["ok"], false, "{command} at {stage}: {answer}");
        assert_eq!(answer["error"]["code"], "cancelled", "{answer}");
        assert_eq!(answer["error"]["message"], "Cancelled.");
        assert!(took < 1.0, "{command} at {stage}: {took} s from the cancel");
        assert!(seen.iter().any(|s| s.starts_with(stage)), "{seen:?}");
        // nothing changed, nothing written, nothing left on the board
        assert_eq!(state(&mut rig), before, "{command} at {stage}");
        assert!(board(&mut rig.s).list().is_empty());
    }
    assert!(!rig.dir.join("cancelled-report.txt").exists());
    assert!(!rig.dir.join("cancelled-report.png").exists());
    // the next check runs as usual (a coarser mesh, to be quick)
    rig.ok("analysis.set_options", json!({"mesh_size": 12}));
    let r = rig.ok("analysis.check", json!({}));
    assert_eq!(r["method"], "fem");
    assert!(f(&r["max_deflection"]["mm"]) > 0.0);
    assert!(
        r["fem"]["times"]["factorisation_s"].is_number(),
        "{}",
        r["fem"]
    );
}

#[test]
fn a_cancel_on_auto_does_not_fall_back_to_the_beam_check() {
    if !mesher() {
        return;
    }
    let mut rig = large_block("fem-cancel-auto");
    rig.ok("analysis.set_options", json!({"method": "auto"}));
    let (answer, _, _) = cancel_at(
        &mut rig,
        "analysis.check",
        json!({}),
        "Meshing",
        Duration::from_millis(50),
    );
    assert_eq!(answer["error"]["code"], "cancelled", "{answer}");
}

#[test]
fn the_check_reports_its_stages_in_order_and_ends_at_the_whole() {
    if !mesher() {
        return;
    }
    let mut rig = Rig::new("fem-progress");
    rig.bar(200.0, 20.0, 10.0);
    rig.material("Steel S235");
    rig.support([0.0, 10.0, 5.0], "fixed");
    rig.force([200.0, 10.0, 5.0], 100.0, [0.0, 0.0, -1.0]);
    let jobs = board(&mut rig.s);
    let seen: Arc<std::sync::Mutex<Vec<(String, f64)>>> = Arc::default();
    let done = Arc::new(AtomicBool::new(false));
    let w = {
        let (jobs, seen, done) = (Arc::clone(&jobs), Arc::clone(&seen), Arc::clone(&done));
        std::thread::spawn(move || {
            while !done.load(Ordering::SeqCst) {
                for j in jobs.list() {
                    seen.lock().unwrap().push((j.stage.clone(), j.fraction));
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        })
    };
    let r = rig.ok("analysis.check", json!({"method": "fem"}));
    done.store(true, Ordering::SeqCst);
    w.join().unwrap();
    assert_eq!(r["method"], "fem");
    let seen = seen.lock().unwrap().clone();
    assert!(!seen.is_empty());
    // the whole never goes back
    for w in seen.windows(2) {
        assert!(w[1].1 >= w[0].1, "{seen:?}");
    }
    assert!(jobs.list().is_empty(), "the job left the board");
    let t = &r["fem"]["times"];
    for k in [
        "surface_s",
        "mesh_s",
        "setup_s",
        "elements_s",
        "assembly_s",
        "factorisation_s",
        "substitution_s",
        "stresses_s",
    ] {
        assert!(f(&t[k]) >= 0.0, "{k}: {t}");
    }
    assert!(t["threads"].as_u64().unwrap() >= 1);
}

/// The F17.5 benchmark plate 200 x 100 x 5 with a hole of 10, held at x = 0, 4500 N at x = 200.
fn benchmark_plate(label: &str) -> Rig {
    let mut rig = Rig::new(label);
    rig.bar(200.0, 100.0, 5.0);
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 5, "b": 5, "origin": [100, 50, 0], "operation": "cut"}),
    );
    rig.material("Steel S235");
    rig.support([0.0, 50.0, 2.5], "fixed");
    rig.force([200.0, 50.0, 2.5], 4500.0, [1.0, 0.0, 0.0]);
    rig
}

#[test]
fn the_benchmark_plate_gives_the_same_answer_with_any_ordering_and_thread_count() {
    if !mesher() {
        return;
    }
    use sf_analysis::fem::SolverChoice;
    use sf_fem::Ordering;
    let mut rig = benchmark_plate("fem-same");
    let mut run = |threads: Option<usize>, ordering: Ordering| {
        *rig.s.ext::<SolverChoice>() = SolverChoice { threads, ordering };
        rig.ok("analysis.check", json!({"method": "fem", "overlay": true}))
    };
    // one thread and minimum degree: the solve as it was before wave 2B
    let old = run(Some(1), Ordering::MinimumDegree);
    for (threads, ordering) in [
        (None, Ordering::Auto),
        (Some(4), Ordering::NestedDissection),
    ] {
        let new = run(threads, ordering);
        let (a, b) = (&old["fem"], &new["fem"]);
        assert_eq!(a["nodes"], b["nodes"], "the same mesh");
        for k in [
            "max_von_mises_mpa",
            "max_displacement_mm",
            "strain_energy_nmm",
            "max_von_mises_away_from_held_mpa",
        ] {
            assert!(near(f(&b[k]), f(&a[k]), 1e-9), "{k}: {} {}", a[k], b[k]);
        }
        for d in 0..3 {
            let (x, y) = (f(&a["reaction_total_n"][d]), f(&b["reaction_total_n"][d]));
            assert!((x - y).abs() <= 1e-9 * 4500.0, "reaction {d}: {x} {y}");
        }
        assert_eq!(old["min_safety"].is_number(), new["min_safety"].is_number());
        assert!(near(f(&new["min_safety"]), f(&old["min_safety"]), 1e-9));
        let (sa, sb) = (
            old["overlay"]["safety"].as_array().unwrap(),
            new["overlay"]["safety"].as_array().unwrap(),
        );
        assert_eq!(sa.len(), sb.len());
        for (x, y) in sa.iter().zip(sb) {
            match (x.as_f64(), y.as_f64()) {
                (Some(x), Some(y)) => assert!(near(y, x, 1e-9), "{x} {y}"),
                (x, y) => assert_eq!(x, y),
            }
        }
    }
    assert_eq!(old["fem"]["times"]["threads"], 1);
    assert_eq!(old["fem"]["times"]["ordering"], "minimum degree");
}

#[test]
#[ignore = "timing: run in release with --ignored --nocapture"]
fn benchmark_plate_times() {
    if !mesher() {
        return;
    }
    use sf_analysis::fem::SolverChoice;
    use sf_fem::Ordering;
    // the plate of docs/ANALYSIS.md (F17.5 phase B), and a solid block 100 x 50 x 50 at 4 mm
    for (name, mut rig) in [
        ("plate", benchmark_plate("fem-bench")),
        ("block", large_block("fem-bench-block")),
    ] {
        // before: one thread and minimum degree (the solve as it was); after: the defaults
        for (when, choice) in [
            (
                "before",
                SolverChoice {
                    threads: Some(1),
                    ordering: Ordering::MinimumDegree,
                },
            ),
            ("after", SolverChoice::default()),
            (
                "before",
                SolverChoice {
                    threads: Some(1),
                    ordering: Ordering::MinimumDegree,
                },
            ),
            ("after", SolverChoice::default()),
        ] {
            *rig.s.ext::<SolverChoice>() = choice;
            let t0 = Instant::now();
            let r = rig.ok("analysis.check", json!({"method": "fem", "overlay": true}));
            let total = t0.elapsed().as_secs_f64();
            let fe = &r["fem"];
            println!(
                "{name} {when}: {} nodes, {} elements; command {total:.3} s; times {}; max von Mises {:.9} MPa, max displacement {:.12} mm",
                fe["nodes"],
                fe["elements"],
                fe["times"],
                f(&fe["max_von_mises_mpa"]),
                f(&fe["max_displacement_mm"])
            );
        }
    }
}
