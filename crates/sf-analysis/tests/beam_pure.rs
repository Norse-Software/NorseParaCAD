#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The beam solver on its own, with sections and loads given here: a simply supported beam
//! with an overhang (the deflection is integrated both ways from the first support), and a
//! cantilever held at its far end.

use sf_analysis::beam::{self, Action, Case, Hold, Station, Support};
use sf_analysis::geom::frame_round;
use sf_analysis::section::{self, Frame};

const E: f64 = 200_000.0;

fn frame() -> Frame {
    let axis = [1.0, 0.0, 0.0];
    let (u, v) = frame_round(axis);
    Frame {
        origin: [0.0; 3],
        axis,
        u,
        v,
    }
}

/// A rectangle b wide (across, v) and h high (along u = Z), centred on the axis.
fn stations(length: f64, step: f64, b: f64, h: f64) -> Vec<Station> {
    let sec = section::polygon(&[
        [-h / 2.0, -b / 2.0],
        [h / 2.0, -b / 2.0],
        [h / 2.0, b / 2.0],
        [-h / 2.0, b / 2.0],
    ])
    .unwrap();
    let n = (length / step).round() as usize;
    (0..=n)
        .map(|i| Station {
            s: i as f64 * step,
            section: sec.clone(),
        })
        .collect()
}

fn close(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs()
}

#[test]
fn an_overhanging_beam_bends_up_behind_the_first_support() {
    let (b, h, force): (f64, f64, f64) = (10.0, 6.0, 200.0);
    let i = b * h.powi(3) / 12.0;
    let st = stations(300.0, 2.5, b, h);
    // pinned at 55 and 255, a load down at the free end 300: span 200, overhang 45
    let (l, a) = (200.0, 45.0);
    let supports = [
        Support {
            s: 55.0,
            at: [55.0, 0.0, 0.0],
            hold: Hold::Pinned,
        },
        Support {
            s: 255.0,
            at: [255.0, 0.0, 0.0],
            hold: Hold::Pinned,
        },
    ];
    let loads = [Action {
        s: 300.0,
        at: [300.0, 0.0, 0.0],
        force: [0.0, 0.0, -force],
        couple: [0.0; 3],
    }];
    let r = beam::solve(&beam::Input {
        frame: frame(),
        stations: &st,
        loads: &loads,
        supports: &supports,
        e: E,
        strength: 250.0,
        k_factor: None,
    })
    .unwrap();
    assert_eq!(r.case, Case::SimplySupported);
    // the largest moment F a is over the second support: sigma = F a (h / 2) / I
    let sigma = force * a * (h / 2.0) / i;
    let top = r.stations.iter().map(|x| x.sigma).fold(0.0, f64::max);
    assert!(close(top, sigma, 1e-9), "{top} {sigma}");
    assert!((r.stations[r.weakest].s - 255.0).abs() < 1e-9);
    // reactions: F (L + a) / L up at the second support, F a / L down at the first
    assert!(close(r.reactions[1].0[2], force * (l + a) / l, 1e-12));
    assert!(close(r.reactions[0].0[2], -force * a / l, 1e-12));
    // the tip goes down F a^2 (L + a) / (3 E I)
    let tip = r.deflection.last().unwrap()[2];
    let want = force * a * a * (l + a) / (3.0 * E * i);
    assert!(close(-tip, want, 1e-9), "{tip} {want}");
    // the span bows up, so the start, 55 behind the first support, goes down by the slope
    // there, F a L / (6 E I), times 55
    let start = r.deflection[0][2];
    let want0 = force * a * l / (6.0 * E * i) * 55.0;
    assert!(close(-start, want0, 1e-9), "{start} {want0}");
    let mid = r.deflection[st.iter().position(|x| (x.s - 155.0).abs() < 1e-9).unwrap()][2];
    assert!(mid > 0.0, "{mid}");
    // and the supports do not move
    let at = |s: f64| r.deflection[st.iter().position(|x| (x.s - s).abs() < 1e-9).unwrap()][2];
    assert!(at(55.0).abs() < 1e-12 && at(255.0).abs() < 1e-12);
}

#[test]
fn a_cantilever_held_at_its_far_end_is_the_same_as_one_held_at_its_near_end() {
    let (b, h, force, l): (f64, f64, f64, f64) = (10.0, 5.0, 100.0, 100.0);
    let st = stations(l, 1.25, b, h);
    let solve = |held: f64, load: f64| {
        beam::solve(&beam::Input {
            frame: frame(),
            stations: &st,
            loads: &[Action {
                s: load,
                at: [load, 0.0, 0.0],
                force: [0.0, 0.0, -force],
                couple: [0.0; 3],
            }],
            supports: &[Support {
                s: held,
                at: [held, 0.0, 0.0],
                hold: Hold::Fixed,
            }],
            e: E,
            strength: 250.0,
            k_factor: None,
        })
        .unwrap()
    };
    let i = b * h.powi(3) / 12.0;
    let want = force * l.powi(3) / (3.0 * E * i);
    for (held, load, tip) in [(0.0, l, st.len() - 1), (l, 0.0, 0)] {
        let r = solve(held, load);
        assert_eq!(r.case, Case::Cantilever);
        assert!(
            close(-r.deflection[tip][2], want, 1e-9),
            "{:?}",
            r.deflection[tip]
        );
        assert!(close(r.max_deflection, want, 1e-9));
    }
}
