#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The buttons round the cube against the old program's own: which points of each one's square
//! it takes as on the button, and what each one is called.

use serde_json::Value;
use sf_nav::overlay::{BUTTONS, Button, SIZE, button_at};

fn oracle() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../oracle/navigation.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn every_button_takes_the_same_points_as_the_old_ones_outline() {
    let o = oracle();
    let hits = o["overlay_hits"].as_object().unwrap();
    assert_eq!(hits.len(), BUTTONS.len());
    for b in BUTTONS {
        let want: std::collections::HashSet<(i64, i64)> = hits[b.key()]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p[0].as_i64().unwrap(), p[1].as_i64().unwrap()))
            .collect();
        let mut ours = std::collections::HashSet::new();
        for y in -5..(SIZE as i64 + 60) {
            for x in -5..(SIZE as i64 + 20) {
                if b.contains_local(x as f64 + 0.5, y as f64 + 0.5) {
                    ours.insert((x, y));
                }
            }
        }
        let diff = want.symmetric_difference(&ours).count();
        // a point of the edge may go either way between two fill rules
        assert!(
            diff * 100 <= want.len(),
            "{}: {} points differ of {}",
            b.key(),
            diff,
            want.len()
        );
    }
}

#[test]
fn the_buttons_sit_round_the_cubes_corner_and_say_what_they_are() {
    let o = oracle();
    let w = o["view"]["width"].as_f64().unwrap();
    // the middle of each triangle is on it, and the tips are the old words
    for b in BUTTONS {
        let [x, y] = b.anchor(w);
        assert_eq!(button_at(w, x, y), Some(b), "{}", b.key());
        assert_eq!(b.tip(), o["overlay"]["tips"][b.key()].as_str().unwrap());
    }
    // the cube's own middle is not a button
    assert_eq!(button_at(w, w - 85.0, 85.0), None);
    assert_eq!(Button::Home.tip(), "Home view (isometric)");
}

#[test]
fn the_triangles_cut_from_a_button_cover_what_the_button_covers() {
    use sf_nav::overlay::triangulate;
    for b in BUTTONS {
        let poly = b.outline();
        let tris = triangulate(poly);
        assert_eq!(tris.len(), poly.len() - 2, "{}", b.key());
        // the area of the triangles is the polygon's area
        let area = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
            ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.0
        };
        let sum: f64 = tris
            .iter()
            .map(|t| area(poly[t[0]], poly[t[1]], poly[t[2]]))
            .sum();
        let n = poly.len();
        let shoelace: f64 = (0..n)
            .map(|i| {
                let (p, q) = (poly[i], poly[(i + 1) % n]);
                p[0] * q[1] - q[0] * p[1]
            })
            .sum::<f64>()
            .abs()
            / 2.0;
        assert!(
            (sum - shoelace).abs() < 1e-6 * shoelace.max(1.0),
            "{}: {sum} vs {shoelace}",
            b.key()
        );
    }
}
