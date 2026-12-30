#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Section views with several planes and caps, and the visual styles. The expected numbers are
//! worked out by hand from the shapes (a box's cross-section is width times height, a ring's is
//! pi times the difference of the squares of its radii), not from the code under test; the
//! pictures are counted pixel by pixel.

mod common;

use common::*;
use sf_render::StandardView::*;
use sf_viewport::cutview::{Caps, ClipPlane, Combine, SectionView, clip_loop, signed_area};
use sf_viewport::style::{Eye, VisualStyle, body_outline, dash_on};
use sf_viewport::{Body, Viewport};

const SIZE: (u32, u32) = (320, 240);
const MAGENTA: [u8; 3] = [255, 0, 255];

/// 30 x 20 x 10, from the origin.
fn block(id: u32) -> Body {
    sf_kernel::init();
    let s = sf_kernel::box_shape(30.0, 20.0, 10.0, [0.0; 3], false).unwrap();
    Body::from_shape(id, "block", PALETTE[0], 1, &s).unwrap()
}

/// A tube along z: outer radius 10, inner 6, 20 long.
fn tube() -> Body {
    sf_kernel::init();
    let outer = sf_kernel::cylinder(10.0, 20.0, [0.0; 3], [0.0, 0.0, 1.0]).unwrap();
    let inner = sf_kernel::cylinder(6.0, 20.0, [0.0; 3], [0.0, 0.0, 1.0]).unwrap();
    let s = sf_kernel::boolean(&outer, &inner, sf_kernel::BoolOp::Cut).unwrap();
    Body::from_shape(0, "tube", PALETTE[1], 1, &s).unwrap()
}

fn view(planes: Vec<ClipPlane>, combine: Combine, caps: Caps) -> SectionView {
    SectionView {
        planes,
        combine,
        caps,
        cap_colour: Some(MAGENTA),
        hatch_mm: 3.0,
        uncut: Vec::new(),
    }
}

fn near(p: [u8; 3], q: [u8; 3], tol: i32) -> bool {
    (0..3).all(|k| (i32::from(p[k]) - i32::from(q[k])).abs() <= tol)
}

fn count(pic: &[[u8; 3]], colour: [u8; 3]) -> usize {
    pic.iter().filter(|p| near(**p, colour, 8)).count()
}

/// Pixels per millimetre of an orthographic camera at this picture size.
fn scale(cam: &sf_render::Camera) -> f64 {
    f64::from(SIZE.1) / cam.ortho_height
}

fn setup(bodies: &[Body]) -> Viewport {
    let gpu = software();
    let mut vp = viewport(&gpu);
    vp.set_show_edges(false);
    vp.sync(bodies);
    // the viewport keeps the device alive through its own handles
    vp
}

// ------------------------------------------------------------------ the planes, by hand

#[test]
fn a_point_is_on_the_side_a_plane_says_worked_by_hand() {
    // x = 5, keep below: 7 is 2 over the plane and goes, 3 is 2 under and stays
    let p = ClipPlane::axis(0, 5.0, true);
    assert_eq!(p.side([7.0, 100.0, -3.0]), 2.0);
    assert!(p.removes([7.0, 0.0, 0.0]));
    assert!(!p.removes([3.0, 0.0, 0.0]));
    // keep above: the other way round
    let q = ClipPlane::axis(0, 5.0, false);
    assert_eq!(q.side([3.0, 0.0, 0.0]), 2.0);
    assert!(q.removes([3.0, 0.0, 0.0]));
    // a slanted plane: normal (0.6, 0.8, 0), offset 5. (3, 4) is on it (1.8 + 3.2 = 5), (6, 8)
    // is 5 past it (3.6 + 6.4 - 5)
    let s = ClipPlane {
        normal: [0.6, 0.8, 0.0],
        offset: 5.0,
    };
    assert!((s.side([3.0, 4.0, 0.0])).abs() < 1e-12);
    assert!(!s.removes([3.0, 4.0, 0.0]));
    assert!((s.side([6.0, 8.0, 0.0]) - 5.0).abs() < 1e-12);

    // a quarter cut at the origin across x and y takes only what is past both planes
    let quarter = SectionView::quarter([0.0; 3], 0, 1, [true, true]);
    assert_eq!(quarter.combine, Combine::All);
    assert!(quarter.removes([1.0, 1.0, 9.0]));
    assert!(!quarter.removes([1.0, -1.0, 9.0]));
    assert!(!quarter.removes([-1.0, 1.0, 9.0]));
    assert!(!quarter.removes([-1.0, -1.0, 9.0]));
    // the same two planes with Any keep only the quarter behind both
    let any = SectionView {
        combine: Combine::Any,
        ..quarter.clone()
    };
    assert!(any.removes([1.0, -1.0, 0.0]));
    assert!(any.removes([-1.0, 1.0, 0.0]));
    assert!(!any.removes([-1.0, -1.0, 0.0]));
    // no plane takes nothing
    assert!(!view(vec![], Combine::Any, Caps::Off).removes([1e9; 3]));
}

#[test]
fn a_loop_clipped_by_a_half_plane_keeps_the_area_worked_by_hand() {
    // a 4 x 2 rectangle, counter-clockwise seen from +z: area 8
    let r = vec![
        [0.0, 0.0, 0.0],
        [4.0, 0.0, 0.0],
        [4.0, 2.0, 0.0],
        [0.0, 2.0, 0.0],
    ];
    assert!((signed_area(&r, [0.0, 0.0, 1.0]) - 8.0).abs() < 1e-12);
    assert!((signed_area(&r, [0.0, 0.0, -1.0]) + 8.0).abs() < 1e-12);
    // keep x <= 1: a 1 x 2 strip
    let left = clip_loop(&r, |p| p[0] - 1.0);
    assert!((signed_area(&left, [0.0, 0.0, 1.0]) - 2.0).abs() < 1e-12);
    // keep below the diagonal y <= x / 2 (half of it)
    let half = clip_loop(&r, |p| p[1] - p[0] / 2.0);
    assert!((signed_area(&half, [0.0, 0.0, 1.0]) - 4.0).abs() < 1e-12);
}

// ------------------------------------------------------------------ cap areas

#[test]
fn the_cap_of_a_box_is_its_cross_section() {
    let b = block(0);
    // across x at 12: the y-z rectangle, 20 x 10
    let v = view(
        vec![ClipPlane::axis(0, 12.0, true)],
        Combine::Any,
        Caps::Colour,
    );
    assert!(
        (v.cap_area(&b, 0) - 200.0).abs() < 1e-6,
        "{}",
        v.cap_area(&b, 0)
    );
    // keeping the other side gives the same face (seen from the other side)
    let w = view(
        vec![ClipPlane::axis(0, 12.0, false)],
        Combine::Any,
        Caps::Colour,
    );
    assert!((w.cap_area(&b, 0) - 200.0).abs() < 1e-6);
    // across z at 4: 30 x 20
    let z = view(
        vec![ClipPlane::axis(2, 4.0, true)],
        Combine::Any,
        Caps::Colour,
    );
    assert!((z.cap_area(&b, 0) - 600.0).abs() < 1e-6);
    // a plane that misses the box has no cap
    let off = view(
        vec![ClipPlane::axis(0, 50.0, true)],
        Combine::Any,
        Caps::Colour,
    );
    assert_eq!(off.cap_area(&b, 0), 0.0);
    // a body left whole has none either
    let mut kept = v.clone();
    kept.uncut = vec![0];
    assert_eq!(kept.cap_area(&b, 0), 0.0);
}

#[test]
fn the_cap_of_a_tube_is_a_ring() {
    let t = tube();
    // across z at 7: pi (10^2 - 6^2) = 64 pi; the mesh is a polygon a little inside the circle
    let v = view(
        vec![ClipPlane::axis(2, 7.0, true)],
        Combine::Any,
        Caps::Colour,
    );
    let want = std::f64::consts::PI * (100.0 - 36.0);
    let got = v.cap_area(&t, 0);
    assert!((got - want).abs() < 0.01 * want, "{got} vs {want}");
    // the hole is a loop of its own, the other way round
    let loops = v.cap_loops(&t, 0);
    assert_eq!(loops.len(), 2, "outer and inner loop");
    let areas: Vec<f64> = loops
        .iter()
        .map(|l| signed_area(l, [0.0, 0.0, 1.0]))
        .collect();
    assert!(areas.iter().any(|a| *a > 0.0) && areas.iter().any(|a| *a < 0.0));
    // lengthwise through the axis: two strips 4 wide and 20 long
    let x = view(
        vec![ClipPlane::axis(0, 0.0, true)],
        Combine::Any,
        Caps::Colour,
    );
    let got = x.cap_area(&t, 0);
    assert!((got - 160.0).abs() < 0.01 * 160.0, "{got}");
}

#[test]
fn a_quarter_cut_caps_only_where_the_other_plane_cuts() {
    let b = block(0);
    // planes x = 15 and y = 5, both keeping the smaller side. All (a quarter): the cap on x is
    // where y > 5, 15 x 10; the cap on y is where x > 15, 15 x 10.
    let planes = vec![
        ClipPlane::axis(0, 15.0, true),
        ClipPlane::axis(1, 5.0, true),
    ];
    let all = view(planes.clone(), Combine::All, Caps::Colour);
    assert!(
        (all.cap_area(&b, 0) - 150.0).abs() < 1e-6,
        "{}",
        all.cap_area(&b, 0)
    );
    assert!(
        (all.cap_area(&b, 1) - 150.0).abs() < 1e-6,
        "{}",
        all.cap_area(&b, 1)
    );
    // Any (only the corner behind both stays): the cap on x is where y < 5, 5 x 10; on y where
    // x < 15, 15 x 10
    let any = view(planes, Combine::Any, Caps::Colour);
    assert!(
        (any.cap_area(&b, 0) - 50.0).abs() < 1e-6,
        "{}",
        any.cap_area(&b, 0)
    );
    assert!((any.cap_area(&b, 1) - 150.0).abs() < 1e-6);
}

// ------------------------------------------------------------------ caps on the card

#[test]
fn the_cap_on_the_card_covers_the_cross_section() {
    let b = vec![block(0)];
    let mut vp = setup(&b);
    let (_, cam) = camera_for(&b, Right, false, SIZE);
    let px = scale(&cam);
    let cut = vec![ClipPlane::axis(0, 12.0, true)];

    // open: the inside is seen, nothing is magenta
    vp.set_section_view(Some(view(cut.clone(), Combine::Any, Caps::Off)));
    let open = gpu_picture(&mut vp, &cam, SIZE);
    assert_eq!(count(&open, MAGENTA), 0);

    // filled: the 20 x 10 face, in pixels
    vp.set_section_view(Some(view(cut.clone(), Combine::Any, Caps::Colour)));
    let filled = gpu_picture(&mut vp, &cam, SIZE);
    dump("cap_filled", &filled, SIZE);
    let want = 200.0 * px * px;
    let got = count(&filled, MAGENTA) as f64;
    assert!((got - want).abs() < 0.04 * want, "{got} pixels vs {want}");

    // hatched: the same face with lines over about a fifth of it
    let mut h = view(cut.clone(), Combine::Any, Caps::Hatch);
    h.hatch_mm = 2.0;
    vp.set_section_view(Some(h));
    let hatched = count(&gpu_picture(&mut vp, &cam, SIZE), MAGENTA) as f64;
    let share = hatched / got;
    assert!((0.7..0.92).contains(&share), "hatched {hatched} of {got}");

    // seen from the side that is kept, no cap is seen: the uncut end hides it
    let (_, left) = camera_for(&b, Left, false, SIZE);
    vp.set_section_view(Some(view(cut.clone(), Combine::Any, Caps::Colour)));
    let from_left = gpu_picture(&mut vp, &left, SIZE);
    dump("cap_from_left", &from_left, SIZE);
    assert_eq!(count(&from_left, MAGENTA), 0);

    // a plane that misses the body: no cap
    vp.set_section_view(Some(view(
        vec![ClipPlane::axis(0, 50.0, true)],
        Combine::Any,
        Caps::Colour,
    )));
    assert_eq!(count(&gpu_picture(&mut vp, &cam, SIZE), MAGENTA), 0);
}

#[test]
fn caps_change_nothing_where_the_cut_misses_and_keep_the_edges() {
    let b = vec![block(0)];
    let gpu = software();
    let mut vp = viewport(&gpu);
    vp.set_show_edges(true);
    vp.sync(&b);
    let (_, cam) = camera_for(&b, Iso, false, SIZE);
    let plain = gpu_picture(&mut vp, &cam, SIZE);
    for caps in [Caps::Colour, Caps::Hatch] {
        vp.set_section_view(Some(view(
            vec![ClipPlane::axis(0, 50.0, true)],
            Combine::Any,
            caps,
        )));
        let pic = gpu_picture(&mut vp, &cam, SIZE);
        let differ: Vec<usize> = (0..pic.len()).filter(|i| pic[*i] != plain[*i]).collect();
        assert!(
            differ.is_empty(),
            "{caps:?}: {} pixels differ, first {:?}",
            differ.len(),
            differ
                .iter()
                .take(5)
                .map(|i| (i % SIZE.0 as usize, i / SIZE.0 as usize, pic[*i], plain[*i]))
                .collect::<Vec<_>>()
        );
    }
    // cut through the middle: the edges of the part that is kept are still drawn
    vp.set_section_view(Some(view(
        vec![ClipPlane::axis(0, 15.0, true)],
        Combine::Any,
        Caps::Colour,
    )));
    let cut = gpu_picture(&mut vp, &cam, SIZE);
    dump("cap_iso_edges", &cut, SIZE);
    let p = Projector::new(&cam, SIZE);
    // the near vertical edge at (0, 0) is kept and seen
    let edge = along(&p, [0.0, 0.0, 0.0], [0.0, 0.0, 10.0], 30);
    for q in &edge {
        assert_eq!(at(&cut, *q), at(&plain, *q), "{q:?}");
    }
    assert!(
        count(&cut, MAGENTA) > 1000,
        "the cap is seen from front right above"
    );
}

#[test]
fn a_quarter_cut_on_the_card_caps_only_the_quarter() {
    let b = vec![block(0)];
    let mut vp = setup(&b);
    let (_, cam) = camera_for(&b, Right, false, SIZE);
    let px = scale(&cam);
    // seen from +x the cap on the x plane is where y > 5: 15 x 10 (the cap on y is edge on)
    vp.set_section_view(Some(view(
        vec![
            ClipPlane::axis(0, 15.0, true),
            ClipPlane::axis(1, 5.0, true),
        ],
        Combine::All,
        Caps::Colour,
    )));
    let pic = gpu_picture(&mut vp, &cam, SIZE);
    dump("cap_quarter", &pic, SIZE);
    let want = 150.0 * px * px;
    let got = count(&pic, MAGENTA) as f64;
    assert!((got - want).abs() < 0.05 * want, "{got} pixels vs {want}");
    // and it lies on the right half of the picture (y grows to the right in this view): the
    // part of the face from y = 5 to 20
    let p = Projector::new(&cam, SIZE);
    let (x5, _, _) = p.project([15.0, 5.0, 5.0]).unwrap();
    let left_of = pic
        .iter()
        .enumerate()
        .filter(|(i, c)| near(**c, MAGENTA, 8) && ((*i as u32 % SIZE.0) as f64) < x5 - 2.0)
        .count();
    assert_eq!(left_of, 0, "no cap where y < 5");
}

#[test]
fn a_body_left_whole_is_not_cut_and_has_no_cap() {
    let b = vec![block(3)];
    let mut vp = setup(&b);
    let (_, cam) = camera_for(&b, Right, false, SIZE);
    let whole = gpu_picture(&mut vp, &cam, SIZE);
    let mut v = view(
        vec![ClipPlane::axis(0, 12.0, true)],
        Combine::Any,
        Caps::Colour,
    );
    v.uncut = vec![3];
    vp.set_section_view(Some(v));
    let pic = gpu_picture(&mut vp, &cam, SIZE);
    assert_eq!(count(&pic, MAGENTA), 0);
    assert_eq!(
        pic, whole,
        "the body left whole looks as it did with no cut"
    );
}

// ------------------------------------------------------------------ styles

/// Points along the segment from a to b as pixels, ends left out.
fn along(p: &Projector, a: [f64; 3], b: [f64; 3], n: usize) -> Vec<(u32, u32)> {
    (2..n - 2)
        .filter_map(|i| {
            let t = i as f64 / n as f64;
            let q = [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t);
            p.project(q)
                .map(|(x, y, _)| (x.round() as u32, y.round() as u32))
        })
        .collect()
}

/// The hidden vertical edge of the block seen from Iso, from z 1 to 8.
fn hidden_edge(p: &Projector) -> Vec<(u32, u32)> {
    (10..=80)
        .filter_map(|i| {
            p.project([0.0, 20.0, f64::from(i) / 10.0])
                .map(|(x, y, _)| (x.round() as u32, y.round() as u32))
        })
        .collect()
}

fn at(pic: &[[u8; 3]], (x, y): (u32, u32)) -> [u8; 3] {
    pic[(y * SIZE.0 + x) as usize]
}

/// The darkest pixel in a 3 x 3 square round the point (a one pixel line may fall beside it).
fn darkest(pic: &[[u8; 3]], (x, y): (u32, u32)) -> u32 {
    let mut best = u32::MAX;
    for dy in 0..3 {
        for dx in 0..3 {
            let c = at(pic, (x + dx - 1, y + dy - 1));
            best = best.min(c.iter().map(|v| u32::from(*v)).sum());
        }
    }
    best
}

#[test]
fn hidden_edges_are_dashed_and_only_in_the_styles_that_show_them() {
    let b = vec![block(0)];
    let mut vp = setup(&b);
    let (_, cam) = camera_for(&b, Iso, false, SIZE);
    let p = Projector::new(&cam, SIZE);
    // seen from front right above, the corner at (0, 20, 0) is the hidden one: the edge from it
    // up along z is behind the box (and crosses no edge that is seen; its top end, at the
    // outline, is left out)
    let hidden = hidden_edge(&p);

    vp.set_visual_style(VisualStyle::ShadedEdges);
    let plain = gpu_picture(&mut vp, &cam, SIZE);
    vp.set_visual_style(VisualStyle::ShadedHidden);
    let dashed = gpu_picture(&mut vp, &cam, SIZE);
    dump("hidden_dashed", &dashed, SIZE);
    // the edge colour is blue, the faces brown: how much bluer than red the bluest pixel round
    // the point is
    let blue = |pic: &[[u8; 3]], (x, y): (u32, u32)| {
        let mut best = i32::MIN;
        for dy in 0..3 {
            for dx in 0..3 {
                let c = at(pic, (x + dx - 1, y + dy - 1));
                best = best.max(i32::from(c[2]) - i32::from(c[0]));
            }
        }
        best
    };
    let changed = hidden
        .iter()
        .filter(|q| blue(&dashed, **q) > blue(&plain, **q) + 40)
        .count();
    let share = changed as f64 / hidden.len() as f64;
    assert!(
        (0.25..0.8).contains(&share),
        "a dashed line marks some of its points, not all: {changed} of {}",
        hidden.len()
    );
    // a visible edge is the same in both (the near vertical edge at (30, 0))
    let near_edge = along(&p, [30.0, 0.0, 0.0], [30.0, 0.0, 10.0], 30);
    for q in &near_edge {
        assert_eq!(at(&plain, *q), at(&dashed, *q));
    }

    // the wireframe draws the hidden edge whole; hidden lines removed shows nothing of it and
    // no face either
    vp.set_visual_style(VisualStyle::Wireframe);
    let wire = gpu_picture(&mut vp, &cam, SIZE);
    let solid = hidden.iter().filter(|q| darkest(&wire, **q) < 600).count();
    assert!(solid as f64 > 0.9 * hidden.len() as f64, "{solid}");
    vp.set_visual_style(VisualStyle::HiddenLine);
    let hl = gpu_picture(&mut vp, &cam, SIZE);
    dump("hidden_line", &hl, SIZE);
    for q in &hidden {
        assert!(
            darkest(&hl, *q) >= 3 * 250,
            "a hidden edge is left out: {q:?}"
        );
    }
    let (cx, cy, _) = p.project([15.0, 10.0, 10.0]).unwrap();
    assert_eq!(at(&hl, (cx as u32, cy as u32)), WHITE, "no face is drawn");
    // the visible edges are there
    let seen = near_edge.iter().filter(|q| darkest(&hl, **q) < 600).count();
    assert!(seen as f64 > 0.9 * near_edge.len() as f64);
}

#[test]
fn x_ray_shows_the_faces_faint_and_the_edges_behind() {
    let b = vec![block(0)];
    let mut vp = setup(&b);
    let (_, cam) = camera_for(&b, Iso, false, SIZE);
    let p = Projector::new(&cam, SIZE);
    let (cx, cy, _) = p.project([15.0, 10.0, 10.0]).unwrap();
    let centre = (cx as u32, cy as u32);
    vp.set_visual_style(VisualStyle::Shaded);
    let solid = at(&gpu_picture(&mut vp, &cam, SIZE), centre);
    vp.set_visual_style(VisualStyle::XRay);
    vp.set_xray_opacity(0.25);
    let pic = gpu_picture(&mut vp, &cam, SIZE);
    let faint = at(&pic, centre);
    // three quarters of the white behind comes through two layers of the face (top and bottom)
    let sum = |c: [u8; 3]| c.iter().map(|v| u32::from(*v)).sum::<u32>();
    assert!(sum(faint) > sum(solid) + 60, "{faint:?} vs {solid:?}");
    let hidden = hidden_edge(&p);
    let shown = hidden
        .iter()
        .filter(|q| darkest(&pic, **q) + 60 < sum(faint))
        .count();
    assert!(shown as f64 > 0.8 * hidden.len() as f64, "{shown}");
}

#[test]
fn the_outline_of_a_box_is_its_six_sided_silhouette() {
    // seen along (-1, 1, -0.8) (from front right above), the outline of a box is six of its
    // twelve edges: the two at the near top corner's ends... worked as: the edges between a
    // face that is seen (+x, -y, +z) and one that is not (-x, +y, -z)
    let b = block(0);
    let d = [-1.0, 1.0, -0.8];
    let out = body_outline(&b, Eye::Along(d));
    let len: f64 = out
        .iter()
        .map(|[a, c]| {
            ((a[0] - c[0]).powi(2) + (a[1] - c[1]).powi(2) + (a[2] - c[2]).powi(2)).sqrt()
        })
        .sum();
    // the edges between a seen and an unseen face: x-edges at (y 0, z 0) and (y 20, z 10):
    // 2 x 30; y-edges at (x 0, z 10) and (x 30, z 0): 2 x 20; z-edges at (x 0, y 0) and
    // (x 30, y 20): 2 x 10. 120 in all.
    assert!((len - 120.0).abs() < 1e-6, "{len}");
    for [a, c] in &out {
        let mid = [0, 1, 2].map(|k| (a[k] + c[k]) / 2.0);
        let on = |v: f64, lo: f64, hi: f64| (v - lo).abs() < 1e-6 || (v - hi).abs() < 1e-6;
        // every outline edge lies on two faces of the box: two of its coordinates at a bound
        let bounds = [
            on(mid[0], 0.0, 30.0),
            on(mid[1], 0.0, 20.0),
            on(mid[2], 0.0, 10.0),
        ];
        assert_eq!(bounds.iter().filter(|x| **x).count(), 2, "{mid:?}");
    }
}

#[test]
fn the_outline_of_a_sphere_is_the_circle_square_to_the_view() {
    sf_kernel::init();
    let s = sf_kernel::sphere(12.0, [0.0; 3]).unwrap();
    let b = Body::from_shape(0, "ball", PALETTE[2], 1, &s).unwrap();
    let d = [0.0, 1.0, 0.0];
    let out = body_outline(&b, Eye::Along(d));
    assert!(out.len() > 20);
    for [a, c] in &out {
        let mid = [0, 1, 2].map(|k| (a[k] + c[k]) / 2.0);
        let r = (mid[0] * mid[0] + mid[1] * mid[1] + mid[2] * mid[2]).sqrt();
        assert!((r - 12.0).abs() < 0.5, "{r}");
        // within a facet's width of the plane square to the view through the centre
        assert!(mid[1].abs() < 2.0, "{mid:?}");
    }
    // on the card: the ring is drawn round the picture of the ball
    let bodies = vec![b];
    let mut vp = setup(&bodies);
    let (_, cam) = camera_for(&bodies, Front, false, SIZE);
    // the outline is the edge colour (default 0.12, 0.2, 0.55) at 60 per cent
    let ink = [18, 31, 84];
    let inked = |pic: &[[u8; 3]], (x, y): (u32, u32)| {
        (0..5).any(|dy| (0..5).any(|dx| near(at(pic, (x + dx - 2, y + dy - 2)), ink, 25)))
    };
    vp.set_visual_style(VisualStyle::Outline);
    let with = gpu_picture(&mut vp, &cam, SIZE);
    dump("outline_ball", &with, SIZE);
    vp.set_visual_style(VisualStyle::Shaded);
    let without = gpu_picture(&mut vp, &cam, SIZE);
    let p = Projector::new(&cam, SIZE);
    let (mut on_ring, mut before) = (0, 0);
    for k in 0..16 {
        let a = f64::from(k) * std::f64::consts::TAU / 16.0;
        let q = p.project([12.0 * a.cos(), 0.0, 12.0 * a.sin()]).unwrap();
        let q = (q.0.round() as u32, q.1.round() as u32);
        on_ring += usize::from(inked(&with, q));
        before += usize::from(inked(&without, q));
    }
    assert!(
        on_ring >= 14,
        "{on_ring} of 16 points on the ring are drawn"
    );
    assert_eq!(before, 0, "no outline without the style");
    // and not inside the ball
    let c = p.project([0.0; 3]).unwrap();
    assert!(!inked(&with, (c.0 as u32, c.1 as u32)));
}

#[test]
fn the_dash_pattern_is_a_dash_and_a_gap_of_one_cell_each() {
    // by hand: cells of 5 pixels; 0 to 5 on, 5 to 10 off, 10 to 15 on
    assert!(dash_on(0.0, 5.0));
    assert!(dash_on(4.9, 5.0));
    assert!(!dash_on(5.1, 5.0));
    assert!(!dash_on(9.9, 5.0));
    assert!(dash_on(10.1, 5.0));
    // half of any length is drawn
    let on = (0..1000)
        .filter(|i| dash_on(f64::from(*i) * 0.1, 5.0))
        .count();
    assert_eq!(on, 500);
}

#[test]
fn every_style_has_a_key_that_reads_back() {
    for s in VisualStyle::ALL {
        assert_eq!(VisualStyle::from_key(s.key()), Some(s));
        assert!(!s.label().is_empty());
    }
    for c in Caps::ALL {
        assert_eq!(Caps::from_key(c.key()), Some(c));
    }
}

#[test]
fn bodies_that_dress_the_view_are_not_cut_or_outlined() {
    // body 7 stands for a floor or a shadow: numbered from the first such body on
    let b = vec![block(7)];
    let mut vp = setup(&b);
    let (_, cam) = camera_for(&b, Right, false, SIZE);
    let whole = gpu_picture(&mut vp, &cam, SIZE);
    vp.set_plain_from(Some(7));
    vp.set_section_view(Some(view(
        vec![ClipPlane::axis(0, 12.0, true)],
        Combine::Any,
        Caps::Colour,
    )));
    vp.set_visual_style(VisualStyle::Outline);
    vp.set_visual_style(VisualStyle::Shaded);
    vp.set_outline(true);
    assert_eq!(gpu_picture(&mut vp, &cam, SIZE), whole);
    // from 8 on: body 7 is an ordinary body again, cut and capped
    vp.set_plain_from(Some(8));
    assert!(count(&gpu_picture(&mut vp, &cam, SIZE), MAGENTA) > 1000);
}
