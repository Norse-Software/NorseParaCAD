#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The calibration end to end with a pretend puck: a wiring is hidden behind the device, the tool
//! is driven through its real steps and must end with a saved map that undoes that wiring; the
//! refusals must save nothing. The wiring is the test's own (a permutation with signs), the map
//! is checked by applying it, not by comparing it with what the code made.

use std::path::PathBuf;

use sf_spacemouse::axes::{self, AxisMap};
use sf_spacemouse::calibrate::{Device, run};
use sf_spacemouse::poll::Backend;

struct Pretend {
    gestures: Vec<[f64; 6]>,
    file: PathBuf,
    backend: Backend,
    connected: bool,
    frames_per_gesture: usize,
}

impl Device for Pretend {
    fn start(&mut self) -> bool {
        self.connected
    }
    fn summary(&self) -> String {
        "pretend puck".into()
    }
    fn record_gesture(&mut self, index: usize, _text: &str) -> Vec<(Backend, [f64; 6])> {
        if self.frames_per_gesture == 0 {
            return Vec::new();
        }
        // a ramp up, the hold, a ramp down, as a hand does it
        let g = self.gestures[index];
        (0..self.frames_per_gesture)
            .map(|k| {
                let t = k as f64 / (self.frames_per_gesture - 1).max(1) as f64;
                let w = (1.0 - (2.0 * t - 1.0).abs() * 0.7).min(1.0);
                (self.backend, g.map(|v| v * w))
            })
            .collect()
    }
    fn profile_file(&self) -> PathBuf {
        self.file.clone()
    }
    fn set_profile(&mut self, backend: Backend, map: AxisMap) -> bool {
        axes::save_profile(&self.file, backend.key(), &map)
    }
}

/// A tiny deterministic generator, so that the wiring and the noise are the test's own.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 11) as f64) / ((1u64 << 53) as f64)
    }
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sf-cal-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.join("axes.json")
}

/// raw[order[k]] = signs[k] * canonical[k]
fn wiring(rng: &mut Lcg) -> ([usize; 6], [f64; 6]) {
    let mut order = [0, 1, 2, 3, 4, 5];
    for i in (1..6).rev() {
        order.swap(i, (rng.next() * (i + 1) as f64) as usize);
    }
    let signs = [0; 6].map(|_| if rng.next() < 0.5 { -1.0 } else { 1.0 });
    (order, signs)
}

fn raw_for(order: &[usize; 6], signs: &[f64; 6], canon: &[f64; 6]) -> [f64; 6] {
    let mut raw = [0.0; 6];
    for k in 0..6 {
        raw[order[k]] = signs[k] * canon[k];
    }
    raw
}

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| (*s).to_owned()).collect()
}

fn pretend(gestures: Vec<[f64; 6]>, file: PathBuf) -> Pretend {
    Pretend {
        gestures,
        file,
        backend: Backend::Spnav,
        connected: true,
        frames_per_gesture: 20,
    }
}

#[test]
fn a_clean_calibration_is_saved_and_undoes_the_hidden_wiring_for_many_wirings() {
    let mut rng = Lcg(7);
    for trial in 0..100 {
        let (order, signs) = wiring(&mut rng);
        let gestures: Vec<[f64; 6]> = (0..6)
            .map(|g| {
                let mut canon = [0.0; 6];
                canon[g] = 0.8;
                raw_for(&order, &signs, &canon).map(|v| v + (rng.next() - 0.5) * 0.1)
            })
            .collect();
        let file = scratch(&format!("clean{trial}"));
        let mut out = Vec::new();
        let mut dev = pretend(gestures, file.clone());
        assert_eq!(
            run(&[], &mut dev, &mut out),
            0,
            "{}",
            String::from_utf8_lossy(&out)
        );
        let saved = axes::load_profiles(&file);
        assert_eq!(
            saved.keys().collect::<Vec<_>>(),
            ["spnav"],
            "one map, for the backend that talked"
        );
        let map = saved["spnav"];
        for g in 0..6 {
            let mut canon = [0.0; 6];
            canon[g] = 1.0;
            let back = map.apply(&raw_for(&order, &signs, &canon));
            for k in 0..6 {
                assert!(
                    (back[k] - canon[k]).abs() < 1e-12,
                    "trial {trial}: {back:?}"
                );
            }
        }
    }
}

#[test]
fn show_reset_dry_run_and_the_refusals() {
    let mut rng = Lcg(99);
    let (order, signs) = wiring(&mut rng);
    let good: Vec<[f64; 6]> = (0..6)
        .map(|g| {
            let mut canon = [0.0; 6];
            canon[g] = 0.8;
            raw_for(&order, &signs, &canon)
        })
        .collect();
    let file = scratch("modes");
    let said = |out: &[u8]| String::from_utf8_lossy(out).into_owned();

    let mut out = Vec::new();
    assert_eq!(
        run(&[], &mut pretend(good.clone(), file.clone()), &mut out),
        0
    );
    assert!(file.exists());
    let mut out = Vec::new();
    assert_eq!(
        run(
            &args(&["--show"]),
            &mut pretend(good.clone(), file.clone()),
            &mut out
        ),
        0
    );
    assert!(
        said(&out).contains("spnav") && said(&out).contains("(file:"),
        "{}",
        said(&out)
    );
    let mut out = Vec::new();
    assert_eq!(
        run(
            &args(&["--reset"]),
            &mut pretend(good.clone(), file.clone()),
            &mut out
        ),
        0
    );
    assert!(!file.exists(), "forgotten");
    let mut out = Vec::new();
    assert_eq!(
        run(
            &args(&["--reset"]),
            &mut pretend(good.clone(), file.clone()),
            &mut out
        ),
        0
    );
    assert!(said(&out).contains("Nothing saved"));

    // a muddled gesture: refused with a reason, nothing written
    let mut muddled = good.clone();
    muddled[1] = [0.4; 6];
    let mut out = Vec::new();
    assert_eq!(run(&[], &mut pretend(muddled, file.clone()), &mut out), 1);
    assert!(
        said(&out).contains("ty: movement was spread over several axes"),
        "{}",
        said(&out)
    );
    assert!(!file.exists());

    // measuring only
    let mut out = Vec::new();
    assert_eq!(
        run(
            &args(&["--dry-run"]),
            &mut pretend(good.clone(), file.clone()),
            &mut out
        ),
        0
    );
    assert!(!file.exists() && said(&out).contains("not saved"));

    // a silent device: frames of nothing are refused; no frames at all is another answer
    let mut out = Vec::new();
    assert_eq!(
        run(&[], &mut pretend(vec![[0.0; 6]; 6], file.clone()), &mut out),
        1
    );
    let mut silent = pretend(good.clone(), file.clone());
    silent.frames_per_gesture = 0;
    let mut out = Vec::new();
    assert_eq!(run(&[], &mut silent, &mut out), 3);
    assert!(said(&out).contains("Nothing arrived"));

    // no device to open
    let mut none = pretend(good.clone(), file.clone());
    none.connected = false;
    let mut out = Vec::new();
    assert_eq!(run(&[], &mut none, &mut out), 2);

    // a place it cannot write
    let mut unwritable = pretend(good, PathBuf::from("/proc/sf-no-such-dir/axes.json"));
    let mut out = Vec::new();
    assert_eq!(run(&[], &mut unwritable, &mut out), 4);
    assert!(!file.exists());
}

#[test]
fn the_backend_that_talked_most_is_the_one_measured() {
    use sf_spacemouse::calibrate::evaluate;
    let mut frames = vec![Vec::new(); 6];
    for (g, f) in frames.iter_mut().enumerate() {
        let mut v = [0.0; 6];
        v[g] = 0.9;
        f.push((Backend::Hid, v));
        f.push((Backend::Spnav, v));
        f.push((Backend::Spnav, v));
    }
    let ev = evaluate(&frames);
    assert_eq!(ev.backend, Some(Backend::Spnav));
    assert_eq!(ev.map, Some(axes::IDENTITY));
    // equal counts: the first to speak
    for f in &mut frames {
        f.pop();
    }
    assert_eq!(evaluate(&frames).backend, Some(Backend::Hid));
}
