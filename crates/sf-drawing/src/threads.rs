//! Cosmetic threads on a drawing: the thin lines a drawing uses for a thread instead of its
//! helix. The part notes each thread that is not cut (`sf_part::cosmetic`); a view lays it on the
//! paper the usual way:
//!
//! - seen from the side (the axis in the paper), two thin lines along the thread at the thread
//!   line (the major diameter in a hole, the minor one on a shaft) and a line across where the
//!   thread ends; a thread in a hole is hidden (dashed, only in a view that shows hidden lines)
//!   unless a section cuts the hole open, where its lines are seen;
//! - seen end on (the axis square to the paper), three quarters of a thin circle at the thread
//!   line, open in the upper right quarter, when the end of the hole or shaft is seen there (its
//!   circle is among the view's visible lines); otherwise dashed, as hidden;
//! - at a slant, nothing (the thread would be an ellipse; not drawn yet).

use std::path::Path;

use sf_part::cosmetic::{CosmeticThread, may_have, of_rebuilt};

use crate::hlr::{self, V3, dot};
use crate::projection::{HIDDEN, OUTLINE, Polyline, VISIBLE};

/// A thin continuous line of a thread.
pub const THREAD: &str = "thread";
/// A thin dashed line of a thread that is hidden.
pub const THREAD_HIDDEN: &str = "thread_hidden";

/// How many short lines a full circle is cut into.
const PER_TURN: usize = 72;

/// The cosmetic threads of a part file, rebuilt from its document (none for an assembly, or for
/// a part with no thread or tapped hole, which is not rebuilt for it).
pub fn of_part(path: &Path, document: Option<&sf_core::model::Document>) -> Vec<CosmeticThread> {
    let Some(doc) = document.filter(|d| d.kind == sf_core::model::DocKind::Part) else {
        return Vec::new();
    };
    if !may_have(&doc.model) {
        return Vec::new();
    }
    let base = path
        .parent()
        .map_or_else(String::new, |p| p.display().to_string());
    let who = sf_part::CodeWho {
        doc: None,
        path: Some(path.to_path_buf()),
        from_disk: true,
    };
    let built = sf_part::rebuild_as(&doc.model, &base, &who);
    of_rebuilt(&built).into_iter().map(|(_, t)| t).collect()
}

fn distance_to_segment(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 <= 1e-18 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    };
    ((p.0 - a.0 - dx * t).powi(2) + (p.1 - a.1 - dy * t).powi(2)).sqrt()
}

/// Whether a circle of `radius` round `c` on the paper is among the seen lines of the view: most
/// of eight points round it lie on a visible line.
fn circle_seen(c: (f64, f64), radius: f64, lines: &[Polyline]) -> bool {
    let tol = 0.02 * radius + 0.01;
    let seen: Vec<&Polyline> = lines
        .iter()
        .filter(|l| l.kind == VISIBLE || l.kind == OUTLINE)
        .collect();
    let on = (0..8)
        .filter(|k| {
            let a = std::f64::consts::TAU * f64::from(*k) / 8.0;
            let p = (c.0 + radius * a.cos(), c.1 + radius * a.sin());
            seen.iter().any(|l| {
                l.points
                    .windows(2)
                    .any(|w| distance_to_segment(p, w[0], w[1]) <= tol)
            })
        })
        .count();
    on >= 5
}

fn arc(c: (f64, f64), r: f64, from_deg: f64, to_deg: f64) -> Vec<(f64, f64)> {
    let n = ((to_deg - from_deg).abs() / 360.0 * PER_TURN as f64)
        .ceil()
        .max(2.0) as usize;
    (0..=n)
        .map(|k| {
            let a = (from_deg + (to_deg - from_deg) * k as f64 / n as f64).to_radians();
            (c.0 + r * a.cos(), c.1 + r * a.sin())
        })
        .collect()
}

/// The lines of `threads` in a view looking along `direction` with `up` up, in the paper
/// millimetres of a projection whose centre is `centre` (before the view's scale). `shown` are
/// the lines the view already has (to tell whether the end of a hole is seen); `show_hidden` says
/// whether the view draws hidden lines; `cut` is the point and normal of a section's cutting
/// plane (the part kept is the side the normal points away from).
pub fn lines(
    threads: &[CosmeticThread],
    direction: V3,
    up: V3,
    centre: (f64, f64),
    show_hidden: bool,
    cut: Option<(V3, V3)>,
    shown: &[Polyline],
) -> Vec<Polyline> {
    let frame = hlr::camera(direction, up);
    let paper = |p: V3| hlr::to_paper(p, &frame, centre);
    let mut out = Vec::new();
    for t in threads {
        let (start, end) = (t.start, t.end());
        // where a section leaves the thread: cut open, whole behind the plane, or taken away
        let opened = match cut {
            None => false,
            Some((point, normal)) => {
                let n = hlr::unit(normal);
                let d = dot([0, 1, 2].map(|i| start[i] - point[i]), n);
                if d > t.face_radius {
                    // in the part of the model the section takes away
                    continue;
                }
                d.abs() < t.face_radius
            }
        };
        let along = dot(t.axis, frame.out);
        if along.abs() > 0.999 {
            // end on: the end nearer the viewer is the one seen
            let near = if dot(start, frame.out) >= dot(end, frame.out) {
                start
            } else {
                end
            };
            let c = paper(near);
            let seen = circle_seen(c, t.face_radius, shown);
            if !seen && !show_hidden {
                continue;
            }
            out.push(Polyline {
                points: arc(c, t.line_radius, 90.0, 360.0),
                kind: if seen { THREAD } else { THREAD_HIDDEN }.to_owned(),
            });
        } else if along.abs() < 0.01 {
            // from the side
            let (a, b) = (paper(start), paper(end));
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = (dx * dx + dy * dy).sqrt();
            if len < 1e-9 {
                continue;
            }
            let n = (-dy / len, dx / len);
            let hidden = t.internal && !opened;
            if hidden && !show_hidden {
                continue;
            }
            let (thin, across) = if hidden {
                (THREAD_HIDDEN, HIDDEN)
            } else {
                (THREAD, VISIBLE)
            };
            let r = t.line_radius;
            for s in [1.0, -1.0] {
                out.push(Polyline {
                    points: vec![
                        (a.0 + n.0 * r * s, a.1 + n.1 * r * s),
                        (b.0 + n.0 * r * s, b.1 + n.1 * r * s),
                    ],
                    kind: thin.to_owned(),
                });
            }
            // where the thread ends: a line across the whole of it
            let w = t.line_radius.max(t.face_radius);
            out.push(Polyline {
                points: vec![
                    (b.0 + n.0 * w, b.1 + n.1 * w),
                    (b.0 - n.0 * w, b.1 - n.1 * w),
                ],
                kind: across.to_owned(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hole() -> CosmeticThread {
        // M8 tapped up into a block from z = 0, 20 long, at (20, 20)
        CosmeticThread {
            designation: "M8".into(),
            start: [20.0, 20.0, 0.0],
            axis: [0.0, 0.0, 1.0],
            length: 20.0,
            face_radius: 3.4,
            line_radius: 4.0,
            internal: true,
            pitch: 1.25,
            left_hand: false,
            starts: 1,
        }
    }

    // a front view looks along +Y with Z up: X to the right, Z up the paper
    const FRONT: (V3, V3) = ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
    // a view from below looks up +Z
    const BELOW: (V3, V3) = ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]);

    #[test]
    fn a_hole_from_the_side_is_hidden_unless_a_section_opens_it() {
        let t = [hole()];
        // no hidden lines: nothing
        assert!(lines(&t, FRONT.0, FRONT.1, (0.0, 0.0), false, None, &[]).is_empty());
        // hidden lines: two dashed lines at the major diameter and the end line, dashed too
        let l = lines(&t, FRONT.0, FRONT.1, (0.0, 0.0), true, None, &[]);
        assert_eq!(l.len(), 3);
        assert!(l[..2].iter().all(|p| p.kind == THREAD_HIDDEN));
        assert_eq!(l[2].kind, HIDDEN);
        let xs: Vec<f64> = l[..2].iter().map(|p| p.points[0].0).collect();
        assert!(xs.iter().any(|x| (x - 24.0).abs() < 1e-9), "{xs:?}");
        assert!(xs.iter().any(|x| (x - 16.0).abs() < 1e-9), "{xs:?}");
        for p in &l[..2] {
            assert!((p.points[0].1 - 0.0).abs() < 1e-9 && (p.points[1].1 - 20.0).abs() < 1e-9);
        }
        // a section through the axis: seen, thin and whole, the end line a visible one
        let cut = Some(([20.0, 20.0, 10.0], [0.0, -1.0, 0.0]));
        let l = lines(&t, FRONT.0, FRONT.1, (0.0, 0.0), false, cut, &[]);
        assert_eq!(l.len(), 3);
        assert!(l[..2].iter().all(|p| p.kind == THREAD));
        assert_eq!(l[2].kind, VISIBLE);
        // a section that takes the hole away draws none of it
        let away = Some(([20.0, 30.0, 10.0], [0.0, -1.0, 0.0]));
        assert!(lines(&t, FRONT.0, FRONT.1, (0.0, 0.0), true, away, &[]).is_empty());
    }

    #[test]
    fn end_on_it_is_three_quarters_of_a_circle_seen_when_the_hole_is() {
        let t = [hole()];
        let frame = hlr::camera(BELOW.0, BELOW.1);
        let c = hlr::to_paper([20.0, 20.0, 0.0], &frame, (0.0, 0.0));
        let ring = Polyline {
            points: arc(c, 3.4, 0.0, 360.0),
            kind: VISIBLE.to_owned(),
        };
        let l = lines(&t, BELOW.0, BELOW.1, (0.0, 0.0), false, None, &[ring]);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].kind, THREAD);
        for p in &l[0].points {
            let r = ((p.0 - c.0).powi(2) + (p.1 - c.1).powi(2)).sqrt();
            assert!((r - 4.0).abs() < 1e-9);
        }
        // three quarters round: from straight up, round the left, to the right
        let first = l[0].points[0];
        let last = *l[0].points.last().unwrap();
        assert!((first.0 - c.0).abs() < 1e-9 && first.1 > c.1);
        assert!((last.1 - c.1).abs() < 1e-9 && last.0 > c.0);
        // the hole's circle not among the seen lines: hidden, and only where hidden lines are drawn
        assert!(lines(&t, BELOW.0, BELOW.1, (0.0, 0.0), false, None, &[]).is_empty());
        let l = lines(&t, BELOW.0, BELOW.1, (0.0, 0.0), true, None, &[]);
        assert_eq!(l[0].kind, THREAD_HIDDEN);
    }

    #[test]
    fn a_shaft_is_drawn_at_the_minor_diameter_and_a_slant_view_draws_nothing() {
        let shaft = CosmeticThread {
            internal: false,
            face_radius: 5.0,
            line_radius: 4.19,
            start: [0.0; 3],
            ..hole()
        };
        let l = lines(
            std::slice::from_ref(&shaft),
            FRONT.0,
            FRONT.1,
            (0.0, 0.0),
            false,
            None,
            &[],
        );
        assert_eq!(l.len(), 3);
        assert!(l[..2].iter().all(|p| p.kind == THREAD));
        let xs: Vec<f64> = l[..2].iter().map(|p| p.points[0].0.abs()).collect();
        assert!(xs.iter().all(|x| (x - 4.19).abs() < 1e-9), "{xs:?}");
        let iso = hlr::orientation("iso").unwrap();
        assert!(lines(&[shaft], iso.0, iso.1, (0.0, 0.0), true, None, &[]).is_empty());
    }
}
