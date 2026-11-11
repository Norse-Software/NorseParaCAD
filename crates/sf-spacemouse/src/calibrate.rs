//! Measure how this particular SpaceMouse reports its axes, and remember it: six movements, one
//! at a time, each held for three seconds. It records what the device actually sent, works out
//! which raw axis each movement used and in which direction, and saves that as the map for the
//! backend that was talking. Nothing here assumes a model, a driver or a wiring.
//!
//! If it cannot tell the movements apart it says so and saves nothing.

use std::io::Write;
use std::path::PathBuf;

use crate::axes::{self, AxisMap, CANON, GESTURES};
use crate::poll::Backend;

/// How long each movement is held.
pub const HOLD_MS: u64 = 3000;

/// What the tool needs of the world, so that a pretend puck can stand in for the real one.
pub trait Device {
    /// Open whatever can be opened.
    fn start(&mut self) -> bool;
    fn summary(&self) -> String;
    /// Wait for the person, then collect every raw frame that arrives during the hold.
    fn record_gesture(&mut self, index: usize, text: &str) -> Vec<(Backend, [f64; 6])>;
    fn profile_file(&self) -> PathBuf;
    /// Keep a map for this backend; whether it was written.
    fn set_profile(&mut self, backend: Backend, map: AxisMap) -> bool;
}

/// What six recordings come to.
#[derive(Debug)]
pub struct Evaluation {
    /// The backend that talked the most.
    pub backend: Option<Backend>,
    pub counts: Vec<(Backend, usize)>,
    pub measured: Vec<[f64; 6]>,
    pub map: Option<AxisMap>,
    pub problems: Vec<String>,
}

pub fn evaluate(per_gesture: &[Vec<(Backend, [f64; 6])>]) -> Evaluation {
    let mut counts: Vec<(Backend, usize)> = Vec::new();
    for frames in per_gesture {
        for (b, _) in frames {
            match counts.iter_mut().find(|c| c.0 == *b) {
                Some(c) => c.1 += 1,
                None => counts.push((*b, 1)),
            }
        }
    }
    // the first of equals wins
    let backend = counts
        .iter()
        .fold(None::<(Backend, usize)>, |best, c| match best {
            Some(b) if b.1 >= c.1 => Some(b),
            _ => Some(*c),
        });
    let Some((backend, _)) = backend else {
        return Evaluation {
            backend: None,
            counts,
            measured: Vec::new(),
            map: None,
            problems: Vec::new(),
        };
    };
    let measured: Vec<[f64; 6]> = per_gesture
        .iter()
        .map(|frames| {
            let own: Vec<[f64; 6]> = frames
                .iter()
                .filter(|f| f.0 == backend)
                .map(|f| f.1)
                .collect();
            axes::peak_vector(&own)
        })
        .collect();
    let (map, problems) = axes::derive_map(&measured);
    Evaluation {
        backend: Some(backend),
        counts,
        measured,
        map,
        problems,
    }
}

/// The whole tool. `args` are `--show`, `--reset`, `--dry-run`. The exit code: 0 done, 1 could not
/// tell the movements apart, 2 no way to reach a device, 3 nothing arrived, 4 could not write.
pub fn run(args: &[String], dev: &mut dyn Device, out: &mut dyn Write) -> i32 {
    let has = |f: &str| args.iter().any(|a| a == f);
    let path = dev.profile_file();
    if has("--show") {
        for (k, v) in axes::load_profiles(&path) {
            let _ = writeln!(out, "{k:<40} {}", v.to_json());
        }
        let _ = writeln!(out, "(file: {})", path.display());
        return 0;
    }
    if has("--reset") {
        match std::fs::remove_file(&path) {
            Ok(()) => {
                let _ = writeln!(out, "Removed {}", path.display());
            }
            Err(_) => {
                let _ = writeln!(out, "Nothing saved.");
            }
        }
        return 0;
    }
    if !dev.start() {
        let _ = writeln!(
            out,
            "No SpaceMouse could be opened (no hidraw device I may read, no spacenavd)."
        );
        return 2;
    }
    let _ = writeln!(out, "Connected: {}", dev.summary());
    let mut per_gesture = Vec::new();
    for (i, text) in GESTURES.iter().enumerate() {
        let frames = dev.record_gesture(i, text);
        let _ = writeln!(out, "      got {} frame(s)", frames.len());
        per_gesture.push(frames);
    }
    let ev = evaluate(&per_gesture);
    let Some(backend) = ev.backend else {
        let _ = writeln!(
            out,
            "\nNothing arrived from the device. Is it plugged in and awake?"
        );
        return 3;
    };
    let counts: Vec<String> = ev
        .counts
        .iter()
        .map(|(b, n)| format!("{}: {n}", b.key()))
        .collect();
    let _ = writeln!(
        out,
        "\nBackend that answered: {} ({})",
        backend.key(),
        counts.join(", ")
    );
    for (name, v) in CANON.iter().zip(&ev.measured) {
        let row: Vec<String> = v.iter().map(|x| format!("{x:+.2}")).collect();
        let _ = writeln!(out, "  {name:<3}  {}", row.join(" "));
    }
    let Some(map) = ev.map else {
        let _ = writeln!(out, "\nCould not work out a map:");
        for p in &ev.problems {
            let _ = writeln!(out, "  - {p}");
        }
        let _ = writeln!(
            out,
            "Nothing was saved. Try again, pushing one direction at a time."
        );
        return 1;
    };
    let _ = writeln!(
        out,
        "\nMap for {} (canonical axis <- raw axis):",
        backend.key()
    );
    for (name, (index, sign)) in CANON.iter().zip(map.pairs) {
        let _ = writeln!(
            out,
            "  {name:<3} <- {} raw[{index}]",
            if sign > 0 { "+" } else { "-" }
        );
    }
    if has("--dry-run") {
        let _ = writeln!(out, "\n--dry-run: not saved.");
        return 0;
    }
    if dev.set_profile(backend, map) {
        let _ = writeln!(out, "\nSaved to {}", path.display());
        let _ = writeln!(out, "Start Norse ParaCAD again; it will use it.");
        0
    } else {
        let _ = writeln!(out, "\nCould not write {}", path.display());
        4
    }
}
