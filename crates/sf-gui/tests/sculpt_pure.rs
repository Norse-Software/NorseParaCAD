#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The plain numbers of the Sculpt tab, without a window: the colour of a stretch, the circle of
//! the brush, the touches laid along a drag, the stretched areas, the command a touch gives and
//! the numbers typed in boxes. Expectations are worked out here. (F14.2.)

use serde_json::json;
use sf_gui::sculptui::{Brush, BrushSettings, Falloff, StretchMode};
use sf_gui::sculptview::{
    Sampler, circle_points, creased, drag_depth_share, grab_touch, heat_colour, join_grab, spacing,
    touch, triangle_heat, view_plane_point,
};
use sf_gui::sculptwin::{parse_number, stretched_areas};

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
}

#[test]
fn the_heat_colour_runs_from_cold_blue_through_green_and_yellow_to_hot_red() {
    let top = 2.0;
    let cold = heat_colour(1.0, top);
    let warm = heat_colour(1.5, top);
    let hot = heat_colour(2.0, top);
    // blue at 1, red at the top
    assert!(cold[2] > 200 && cold[0] < 80, "{cold:?}");
    assert!(hot[0] > 200 && hot[2] < 80, "{hot:?}");
    // in between it is neither: yellow-green has a lot of green
    assert!(warm[1] > 150 && warm[1] > warm[2], "{warm:?}");
    // squeezed (below 1) is as cold as 1, and beyond the top is as hot as the top
    assert_eq!(heat_colour(0.5, top), cold);
    assert_eq!(heat_colour(5.0, top), hot);
    // red rises and blue falls the whole way
    let mut last = heat_colour(1.0, top);
    for i in 1..=20 {
        let c = heat_colour(1.0 + f64::from(i) / 20.0, top);
        assert!(c[0] as i32 >= last[0] as i32 - 90 && c != last);
        last = c;
    }
    assert!(heat_colour(1.0, top)[0] < heat_colour(2.0, top)[0]);
    assert!(heat_colour(1.0, top)[2] > heat_colour(2.0, top)[2]);
    // the colour depends on where the top is: 1.5 is hot when the top is 1.5, warm at 2
    assert_eq!(heat_colour(1.5, 1.5), hot);
    assert_ne!(heat_colour(1.5, 1.5), warm);
    // a top at 1 or below gives cold, not a division by zero
    assert_eq!(heat_colour(1.7, 1.0), cold);
}

#[test]
fn the_brush_circle_is_a_ring_of_the_radius_in_the_plane_across_the_normal() {
    for normal in [
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0],
        [0.3, -0.4, 0.8],
        [0.0, 2.0, 0.0],
    ] {
        let centre = [10.0, -5.0, 3.0];
        let ring = circle_points(centre, normal, 7.5, 32);
        assert_eq!(ring.len(), 32);
        let nl = (normal[0].powi(2) + normal[1].powi(2) + normal[2].powi(2)).sqrt();
        for p in &ring {
            assert!((dist(*p, centre) - 7.5).abs() < 1e-9);
            let along: f64 = (0..3).map(|k| (p[k] - centre[k]) * normal[k] / nl).sum();
            assert!(along.abs() < 1e-9, "in the plane: {along}");
        }
        // the points go all the way round: the mean is the centre
        for k in 0..3 {
            let mean = ring.iter().map(|p| p[k]).sum::<f64>() / 32.0;
            assert!((mean - centre[k]).abs() < 1e-9);
        }
        // neighbours are equally far apart (2 r sin(pi / n))
        let want = 2.0 * 7.5 * (std::f64::consts::PI / 32.0).sin();
        for i in 0..32 {
            assert!((dist(ring[i], ring[(i + 1) % 32]) - want).abs() < 1e-9);
        }
    }
}

#[test]
fn touches_are_laid_a_fixed_distance_apart_however_the_pointer_moves() {
    let mut s = Sampler::default();
    assert!(!s.active());
    // the first touch is where the pointer went down
    assert_eq!(s.start([1.0, 2.0, 3.0]), vec![[1.0, 2.0, 3.0]]);
    assert!(s.active());
    // 10 mm along x with a spacing of 3: touches at 3, 6, 9
    let t = s.push([11.0, 2.0, 3.0], 3.0);
    let xs: Vec<f64> = t.iter().map(|p| p[0]).collect();
    assert_eq!(xs.len(), 3);
    for (got, want) in xs.iter().zip([4.0, 7.0, 10.0]) {
        assert!((got - want).abs() < 1e-9, "{xs:?}");
    }
    // the 1 mm that is left over counts towards the next: 2 mm more makes the next touch at 13
    let t = s.push([13.0, 2.0, 3.0], 3.0);
    assert_eq!(t.len(), 1);
    assert!((t[0][0] - 13.0).abs() < 1e-9, "{t:?}");
    // a move too short for a touch gives none, and they add up
    assert!(s.push([14.0, 2.0, 3.0], 3.0).is_empty());
    assert!(s.push([15.0, 2.0, 3.0], 3.0).is_empty());
    let t = s.push([16.0, 2.0, 3.0], 3.0);
    assert_eq!(t.len(), 1);
    assert!((t[0][0] - 16.0).abs() < 1e-9);
    // the same path in many small steps gives the same touches as in one big step
    let mut a = Sampler::default();
    let mut b = Sampler::default();
    a.start([0.0; 3]);
    b.start([0.0; 3]);
    let one = a.push([30.0, 40.0, 0.0], 5.0);
    let mut many = Vec::new();
    for i in 1..=50 {
        many.extend(b.push([0.6 * f64::from(i), 0.8 * f64::from(i), 0.0], 5.0));
    }
    assert_eq!(one.len(), 10, "50 mm at 5 mm");
    assert_eq!(one.len(), many.len());
    for (p, q) in one.iter().zip(&many) {
        assert!(dist(*p, *q) < 1e-9);
    }
    for w in one.windows(2) {
        assert!((dist(w[0], w[1]) - 5.0).abs() < 1e-9);
    }
    // stopped, it has nothing
    a.stop();
    assert!(!a.active());
    assert_eq!(a.push([1.0, 1.0, 1.0], 1.0).len(), 1, "a new start");
}

#[test]
fn stretched_areas_are_the_hot_points_joined_by_triangle_edges_biggest_first() {
    // two strips of a grid, a cold column between them: 5 columns x 2 rows of points
    let mut points = Vec::new();
    for x in 0..5 {
        for y in 0..2 {
            points.push([f64::from(x) * 10.0, f64::from(y) * 10.0, 0.0]);
        }
    }
    let idx = |x: u32, y: u32| x * 2 + y;
    let mut tris = Vec::new();
    for x in 0..4 {
        tris.push([idx(x, 0), idx(x + 1, 0), idx(x, 1)]);
        tris.push([idx(x + 1, 0), idx(x + 1, 1), idx(x, 1)]);
    }
    let mut ratio = vec![1.0; 10];
    // columns 0 and 1 are hot (1.4 and 1.8), column 2 cold, column 4 hot (1.3)
    for y in 0..2 {
        ratio[idx(0, y) as usize] = 1.4;
        ratio[idx(1, y) as usize] = 1.8;
        ratio[idx(4, y) as usize] = 1.3;
    }
    let areas = stretched_areas(&points, &tris, &ratio, 1.2);
    assert_eq!(areas.len(), 2);
    assert_eq!(areas[0].points, 4);
    assert!((areas[0].max_ratio - 1.8).abs() < 1e-12);
    // the middle of the points of the first area: x from 0 to 10, y from 0 to 10
    assert!((areas[0].centre[0] - 5.0).abs() < 1e-9 && (areas[0].centre[1] - 5.0).abs() < 1e-9);
    // the radius reaches the farthest point
    assert!((areas[0].radius - (5.0f64.powi(2) * 2.0).sqrt()).abs() < 1e-9);
    assert_eq!(areas[1].points, 2);
    assert!((areas[1].centre[0] - 40.0).abs() < 1e-9);
    // a higher limit leaves the strip of 1.8 and drops the 1.4 column from it
    let areas = stretched_areas(&points, &tris, &ratio, 1.5);
    assert_eq!(areas.len(), 1);
    assert_eq!(areas[0].points, 2);
    // above the hottest, nothing is listed
    assert!(stretched_areas(&points, &tris, &ratio, 1.8).is_empty());
    // a cold column between two hot ones keeps them apart: two areas, not one
    let mut apart_cols = vec![1.0; 10];
    for y in 0..2 {
        apart_cols[idx(0, y) as usize] = 1.4;
        apart_cols[idx(2, y) as usize] = 1.4;
    }
    assert_eq!(stretched_areas(&points, &tris, &apart_cols, 1.2).len(), 2);
    // two hot points that no triangle joins are two areas
    let apart = stretched_areas(
        &points,
        &[],
        &(0..10)
            .map(|i| if i == 0 || i == 9 { 2.0 } else { 1.0 })
            .collect::<Vec<_>>(),
        1.5,
    );
    assert_eq!(apart.len(), 2);
}

#[test]
fn numbers_typed_in_a_box_take_a_dot_or_a_comma_and_nothing_else() {
    assert_eq!(parse_number("12"), Some(12.0));
    assert_eq!(parse_number(" 1.25 "), Some(1.25));
    assert_eq!(parse_number("1,25"), Some(1.25));
    assert_eq!(parse_number("-3"), Some(-3.0));
    for bad in ["", "wide", "1.2.3", "inf", "NaN", "12 mm"] {
        assert_eq!(parse_number(bad), None, "{bad:?}");
    }
}

fn settings() -> BrushSettings {
    BrushSettings {
        radius: 6.0,
        depth: 2.0,
        strength: 0.5,
        falloff: Falloff::Linear,
        cut_in: false,
        collide: true,
        mirror: [false; 3],
        radial: 1,
    }
}

#[test]
fn a_touch_is_the_stroke_command_with_the_settings_of_the_brush() {
    let at = [10.0, 20.0, 30.0];
    let n = [0.0, 0.0, 1.0];
    let (name, a) = touch(Brush::Draw, "L", at, None, n, &settings()).unwrap();
    assert_eq!(name, "sculpt.stroke");
    assert_eq!(a["layer"], "L");
    assert_eq!(a["at_point"], json!(at));
    assert_eq!(a["radius"], json!(6.0));
    assert_eq!(a["depth"], json!(2.0));
    assert_eq!(a["brush"]["kind"], "draw");
    assert_eq!(a["brush"]["falloff"], "linear");
    assert_eq!(a["brush"]["strength"], json!(0.5));
    assert_eq!(a["brush"]["collide"], json!(true));
    assert!(a.get("symmetry").is_none());
    // unticked "Stop at surfaces": the stroke goes through
    let mut s = settings();
    s.collide = false;
    assert_eq!(
        touch(Brush::Draw, "L", at, None, n, &s).unwrap().1["brush"]["collide"],
        json!(false)
    );
    // cut in makes the depth negative
    let mut s = settings();
    s.cut_in = true;
    assert_eq!(
        touch(Brush::Draw, "L", at, None, n, &s).unwrap().1["depth"],
        json!(-2.0)
    );
    assert_eq!(
        touch(Brush::Inflate, "L", at, None, n, &s).unwrap().1["depth"],
        json!(-2.0)
    );
    // smooth, pinch and flatten take no depth
    for (b, w) in [
        (Brush::Smooth, "smooth"),
        (Brush::Pinch, "pinch"),
        (Brush::Flatten, "flatten"),
    ] {
        let a = touch(b, "L", at, None, n, &settings()).unwrap().1;
        assert_eq!(a["brush"]["kind"], w);
        assert!(a.get("depth").is_none());
    }
    // symmetry: the planes ticked, and the radial count when it is above one
    let mut s = settings();
    s.mirror = [true, false, true];
    s.radial = 3;
    let a = touch(Brush::Draw, "L", at, None, n, &s).unwrap().1;
    assert_eq!(a["symmetry"]["mirror"], json!(["x", "z"]));
    assert_eq!(a["symmetry"]["radial"], json!(3));
    s.mirror = [false, true, false];
    s.radial = 1;
    let a = touch(Brush::Draw, "L", at, None, n, &s).unwrap().1;
    assert_eq!(a["symmetry"]["mirror"], json!(["y"]));
    assert!(a["symmetry"].get("radial").is_none());
    s.mirror = [false; 3];
    s.radial = 4;
    let a = touch(Brush::Draw, "L", at, None, n, &s).unwrap().1;
    assert_eq!(a["symmetry"]["mirror"], json!([]));
    assert_eq!(a["symmetry"]["radial"], json!(4));
}

#[test]
fn a_grab_step_holds_its_centre_and_moves_by_its_drag_and_a_mask_touch_paints_the_mask() {
    let n = [0.0, 0.0, 1.0];
    // a grab is not made of touches on the skin: it has its own step (BUG-54)
    assert!(touch(Brush::Grab, "L", [0.0; 3], None, n, &settings()).is_none());
    assert!(
        touch(
            Brush::Grab,
            "L",
            [4.0, 3.0, 5.0],
            Some([1.0; 3]),
            n,
            &settings()
        )
        .is_none()
    );
    // the step: the place on the frame it holds and the way it moves, as given (no part of the
    // way is taken out)
    let (name, a) = grab_touch("L", [2.0, 0.25, 0.5], [3.0, -2.0, 1.5], &settings());
    assert_eq!(name, "sculpt.stroke");
    assert_eq!(a["centre"], json!([2.0, 0.25, 0.5]));
    assert_eq!(a["drag"], json!([3.0, -2.0, 1.5]));
    assert_eq!(a["brush"]["kind"], "grab");
    assert_eq!(a["radius"], json!(6.0));
    assert!(
        a.get("at_point").is_none() && a.get("depth").is_none(),
        "{a}"
    );
    // the mask brush: protect (0), or free (1) with Cut in, in a hard-edged ball
    let (name, a) = touch(Brush::Mask, "L", [1.0, 2.0, 3.0], None, n, &settings()).unwrap();
    assert_eq!(name, "sculpt.mask_set");
    assert_eq!(a["action"], "set");
    assert_eq!(a["value"], json!(0.0));
    assert_eq!(a["point"], json!([1.0, 2.0, 3.0]));
    assert_eq!(a["radius"], json!(6.0));
    assert_eq!(a["falloff"], "constant");
    let mut s = settings();
    s.cut_in = true;
    assert_eq!(
        touch(Brush::Mask, "L", [1.0, 2.0, 3.0], None, n, &s)
            .unwrap()
            .1["value"],
        json!(1.0)
    );
}

#[test]
fn the_words_of_the_modes_and_brushes_are_the_commands_and_the_ribbon() {
    for (m, w, l) in [
        (StretchMode::KeepDepth, "keep_depth", "Keep depth"),
        (
            StretchMode::KeepProportions,
            "keep_proportions",
            "Keep proportions",
        ),
        (StretchMode::Free, "free", "Free"),
    ] {
        assert_eq!(m.word(), w);
        assert_eq!(m.label(), l);
        assert_eq!(StretchMode::from_word(w), m);
        // each one is explained in a sentence of its own about the sizes changing
        assert!(m.explain().contains("change the sizes"));
    }
    assert_ne!(
        StretchMode::KeepDepth.explain(),
        StretchMode::KeepProportions.explain()
    );
    assert_eq!(
        StretchMode::from_word("something else"),
        StretchMode::KeepDepth
    );
    for b in Brush::ALL {
        assert_eq!(Brush::from_label(b.label()), Some(b));
        assert_eq!(b.word(), b.label().to_lowercase());
    }
    assert_eq!(Brush::from_label("Fillet"), None);
    for f in Falloff::ALL {
        assert_eq!(f.word(), f.label().to_lowercase());
    }
}

/// Two unit squares that share the edge from (0,0,0) to (0,1,0): one lies flat in the xy plane
/// (x from 0 to 1), the other rises from the edge at `deg` degrees above it (x from 0 to -cos,
/// z from 0 to sin). Both wound so that their normals point up and away from the fold.
fn fold(deg: f64) -> (Vec<[f32; 3]>, Vec<[u32; 3]>) {
    let (c, s) = (deg.to_radians().cos() as f32, deg.to_radians().sin() as f32);
    let p = vec![
        [0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 0.0],
        [1.0, 0.0, 0.0],
        [-c, 1.0, s],
        [-c, 0.0, s],
    ];
    // flat square: normal +z; raised square: normal points away from the first one's side
    (p, vec![[0, 3, 2], [0, 2, 1], [0, 1, 4], [0, 4, 5]])
}

fn normal_at(out: &(Vec<f64>, Vec<f64>, Vec<u32>), x: f64, y: f64, z: f64, tri: usize) -> [f64; 3] {
    // the three corners of triangle `tri` are the vertices 3 tri .. 3 tri + 3
    for v in 3 * tri..3 * tri + 3 {
        let q = &out.0[3 * v..3 * v + 3];
        if (q[0] - x).abs() < 1e-6 && (q[1] - y).abs() < 1e-6 && (q[2] - z).abs() < 1e-6 {
            return [out.1[3 * v], out.1[3 * v + 1], out.1[3 * v + 2]];
        }
    }
    panic!("no corner at ({x}, {y}, {z}) in triangle {tri}");
}

#[test]
fn a_hard_edge_keeps_the_normal_of_each_side() {
    // a 90 degree fold is past the crease angle: the two squares keep their own normals
    let (p, t) = fold(90.0);
    let out = creased(&p, &t, 40.0);
    assert_eq!(out.0.len(), 4 * 3 * 3);
    assert_eq!(out.2, (0..12).collect::<Vec<u32>>());
    let flat = normal_at(&out, 0.0, 0.0, 0.0, 0);
    assert!(dist(flat, [0.0, 0.0, 1.0]) < 1e-9, "{flat:?}");
    // the raised square stands in the yz plane at x = 0: its normal is along x
    let raised = normal_at(&out, 0.0, 1.0, 0.0, 2);
    assert!(
        raised[0].abs() > 0.999 && raised[2].abs() < 1e-9,
        "{raised:?}"
    );
}

#[test]
fn a_gentle_bend_is_smoothed_across_the_edge() {
    // a 20 degree fold: the normals at the shared edge are the average of the two sides
    let (p, t) = fold(20.0);
    let out = creased(&p, &t, 40.0);
    let flat = normal_at(&out, 0.0, 0.0, 0.0, 0);
    let raised = normal_at(&out, 0.0, 0.0, 0.0, 2);
    assert!(dist(flat, raised) < 1e-9, "{flat:?} {raised:?}");
    // the squares are 20 degrees apart: the average leans 10 degrees from the flat normal
    let lean = flat[0].hypot(flat[1]).atan2(flat[2]).to_degrees();
    assert!((lean - 10.0).abs() < 1e-6, "{lean}");
    // a far corner that only its own square touches keeps the plain face normal
    let far = normal_at(&out, 1.0, 1.0, 0.0, 0);
    assert!(dist(far, [0.0, 0.0, 1.0]) < 1e-9, "{far:?}");
}

#[test]
fn the_crease_angle_decides_between_hard_and_smooth() {
    let (p, t) = fold(60.0);
    let hard = creased(&p, &t, 40.0);
    let soft = creased(&p, &t, 70.0);
    let a = normal_at(&hard, 0.0, 0.0, 0.0, 0);
    let b = normal_at(&hard, 0.0, 0.0, 0.0, 2);
    assert!(dist(a, b) > 0.5, "hard: {a:?} {b:?}");
    let a = normal_at(&soft, 0.0, 0.0, 0.0, 0);
    let b = normal_at(&soft, 0.0, 0.0, 0.0, 2);
    assert!(dist(a, b) < 1e-9, "soft: {a:?} {b:?}");
}

#[test]
fn a_flat_plane_stays_flat_and_every_normal_is_a_unit_vector() {
    let p = vec![
        [0.0, 0.0, 0.0],
        [2.0, 0.0, 0.0],
        [2.0, 3.0, 0.0],
        [0.0, 3.0, 0.0],
    ];
    let t = vec![[0, 1, 2], [0, 2, 3]];
    let out = creased(&p, &t, 40.0);
    for v in 0..6 {
        let n = &out.1[3 * v..3 * v + 3];
        assert!(dist([n[0], n[1], n[2]], [0.0, 0.0, 1.0]) < 1e-12);
    }
    // a triangle with no area gives a unit normal, not a NaN
    let out = creased(
        &[[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]],
        &[[0, 1, 2]],
        40.0,
    );
    assert!(out.1.iter().all(|x| x.is_finite()));
}

#[test]
fn a_big_triangle_counts_for_more_than_a_small_one_at_a_shared_point() {
    // triangle A: area 2, normal +z; triangle B: area 0.5, tilted 20 degrees about the x axis
    let (c, s) = (20f64.to_radians().cos(), 20f64.to_radians().sin());
    let p = vec![
        [0.0, 0.0, 0.0],
        [2.0, 0.0, 0.0],
        [0.0, 2.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, c as f32, s as f32],
    ];
    let out = creased(&p, &[[0, 1, 2], [0, 3, 4]], 40.0);
    // the face vectors are twice the areas: (0, 0, 4) and (0, -s, c); their sum, made unit
    let sum = [0.0, -s, 4.0 + c];
    let l = (sum[1] * sum[1] + sum[2] * sum[2]).sqrt();
    let want = [0.0, sum[1] / l, sum[2] / l];
    let got = normal_at(&out, 0.0, 0.0, 0.0, 0);
    assert!(dist(got, want) < 1e-6, "{got:?} {want:?}");
}

fn shell_with_a_sculpt() -> sf_gui::shell::Shell {
    use sf_gui::docs::{Doc, Kind};
    let mut d = Doc::new("Plate.sforge", Kind::Part, vec![], vec![]);
    d.id = Some("d1".to_owned());
    let mut shell = sf_gui::shell::Shell::new(vec![d]);
    shell.sculpt.current = Some("skin".to_owned());
    shell
}

#[test]
fn touches_that_wait_are_joined_in_order_into_one_strokes_command_of_at_most_5000() {
    let mut shell = shell_with_a_sculpt();
    let stroke = |k: usize| json!({"layer": "L", "at_point": [k as f64, 0.0, 0.0], "radius": 3, "depth": 0.5});
    // one touch alone stays a plain stroke, with the document and the sculpt in it
    shell.sculpt_stroke(stroke(0));
    let q = shell.sculpt.queued();
    assert_eq!(q.len(), 1);
    assert_eq!(q[0].0, "sculpt.stroke");
    assert_eq!(q[0].1["doc"], json!("d1"));
    assert_eq!(q[0].1["sculpt"], json!("skin"));
    assert_eq!(q[0].1["at_point"], json!([0.0, 0.0, 0.0]));
    // the second one joins it
    shell.sculpt_stroke(stroke(1));
    let q = shell.sculpt.queued();
    assert_eq!(q.len(), 1);
    assert_eq!(q[0].0, "sculpt.strokes");
    assert_eq!(q[0].1["doc"], json!("d1"));
    assert_eq!(q[0].1["sculpt"], json!("skin"));
    // the strokes are the touches only: nothing of the first stays outside the list
    let keys: Vec<&String> = q[0].1.as_object().unwrap().keys().collect();
    assert_eq!(keys.len(), 3, "{keys:?}");
    // up to 5000 in the order they came; the 5001st starts a new command
    for k in 2..5001 {
        shell.sculpt_stroke(stroke(k));
    }
    let q = shell.sculpt.queued();
    assert_eq!(q.len(), 2);
    let first = q[0].1["strokes"].as_array().unwrap();
    assert_eq!(first.len(), 5000);
    for (k, s) in first.iter().enumerate() {
        assert_eq!(s["at_point"][0], json!(k as f64), "touch {k}");
        assert!(s.get("doc").is_none() && s.get("sculpt").is_none());
    }
    assert_eq!(q[1].0, "sculpt.stroke");
    assert_eq!(q[1].1["at_point"][0], json!(5000.0));
}

#[test]
fn a_touch_is_not_joined_across_a_group_command_or_to_another_sculpt() {
    let mut shell = shell_with_a_sculpt();
    let stroke = json!({"layer": "L", "at_point": [1.0, 0.0, 0.0], "radius": 3, "depth": 0.5});
    shell.sculpt_stroke(stroke.clone());
    shell.sculpt_send(
        "session.end_group",
        json!({}),
        sf_gui::sculptui::Where::Brush,
    );
    shell.sculpt_stroke(stroke.clone());
    let names: Vec<&str> = shell.sculpt.queued().iter().map(|q| q.0).collect();
    assert_eq!(
        names,
        ["sculpt.stroke", "session.end_group", "sculpt.stroke"]
    );
    // another sculpt is worked on: its touch is a command of its own
    let mut shell = shell_with_a_sculpt();
    shell.sculpt_stroke(stroke.clone());
    shell.sculpt.current = Some("other".to_owned());
    shell.sculpt_stroke(stroke);
    let q = shell.sculpt.queued();
    assert_eq!(q.len(), 2);
    assert_eq!(q[1].1["sculpt"], json!("other"));
}

#[test]
fn a_triangle_is_as_hot_as_its_coolest_corner_so_a_hot_side_does_not_bleed_into_a_cold_face() {
    // the top of a long plate: two rows of corners along its long edge, the edge row shared with
    // the stretched side (heat 2) and the inner row on the unstretched top (heat 1). The
    // triangles of the top that touch the edge have two hot corners and one cold one: the old
    // blend across the triangle painted them in a gradient that ran along the long edge.
    let cols = 40usize;
    let mut heat = vec![2.0f32; cols];
    heat.extend(vec![1.0f32; cols]);
    let mut tris = Vec::new();
    for x in 0..cols - 1 {
        tris.push([x, x + 1, cols + x]);
        tris.push([x + 1, cols + x + 1, cols + x]);
    }
    let top = 2.0;
    for t in &tris {
        let own = triangle_heat(&heat, *t).unwrap();
        // the formula: the smallest of the three corners
        let want = t
            .iter()
            .map(|i| f64::from(heat[*i]))
            .fold(f64::MAX, f64::min);
        assert_eq!(own, want, "{t:?}");
        // every triangle with a corner on the cold row is painted as cold as the top is
        assert_eq!(own, 1.0, "{t:?}");
        assert_eq!(heat_colour(own, top), heat_colour(1.0, top));
    }
    // a triangle wholly inside the hot side keeps its heat, whatever the ratio
    assert_eq!(triangle_heat(&heat, [3, 4, 5]), Some(2.0));
    let mixed = [1.0f32, 1.5, 3.0];
    assert_eq!(triangle_heat(&mixed, [0, 1, 2]), Some(1.0));
    assert_eq!(triangle_heat(&mixed, [2, 1, 2]), Some(1.5));
    // a corner without a heat leaves the triangle out
    assert_eq!(triangle_heat(&mixed, [0, 1, 3]), None);
}

/// BUG-54 (and BUG-02 before it): a grab follows the pointer in the plane of the view. The
/// point under the pointer in the plane through the grabbed place is worked out here from the
/// camera's own definition: orthographic, a pixel is `view height / height` millimetres along
/// the screen's right (+X from Front) and up (+Z); in perspective it is `depth * 2 tan(fov / 2) /
/// height` at the depth of the place. (This replaces the test of the old design, which slid
/// along the face and never along X on the Right face.)
#[test]
fn the_view_plane_point_moves_with_the_pointer_by_the_screen_vector() {
    use sf_viewport::OrbitCamera;
    let (w, h) = (800.0, 600.0);
    let front = OrbitCamera {
        target: [30.0, 20.0, 15.0],
        distance: 300.0,
        towards: [0.0, -1.0, 0.0],
        up: [0.0, 0.0, 1.0],
        perspective: false,
        fov_deg: 45.0,
    };
    let mm = 2.0 * 300.0 * (22.5_f64).to_radians().tan() / h;
    let anchor = [30.0, 0.0, 15.0];
    let at = |px: f64, py: f64| view_plane_point(&front, w, h, px, py, anchor).unwrap();
    // the middle of the picture is the target's line of sight, at the depth of the anchor
    let mid = at(400.0, 300.0);
    assert!(dist(mid, [30.0, 0.0, 15.0]) < 1e-9, "{mid:?}");
    for (dx, dy, want) in [
        (40.0, 0.0, [40.0 * mm, 0.0, 0.0]),
        (-40.0, 0.0, [-40.0 * mm, 0.0, 0.0]),
        (0.0, -30.0, [0.0, 0.0, 30.0 * mm]),
    ] {
        let p = at(400.0 + dx, 300.0 + dy);
        let d = [0, 1, 2].map(|k| p[k] - mid[k]);
        assert!(dist(d, want) < 1e-9, "{dx} {dy}: {d:?} vs {want:?}");
    }
    // turned and in perspective: the eye 35 degrees round from Front and 20 up
    let (a, b) = (35.0_f64.to_radians(), 20.0_f64.to_radians());
    let towards = [a.sin() * b.cos(), -a.cos() * b.cos(), b.sin()];
    let up = {
        let u = [0, 1, 2].map(|k| [0.0, 0.0, 1.0][k] - towards[2] * towards[k]);
        let l = dist(u, [0.0; 3]);
        u.map(|c| c / l)
    };
    let cam = OrbitCamera {
        target: [30.0, 20.0, 15.0],
        distance: 250.0,
        towards,
        up,
        perspective: true,
        fov_deg: 45.0,
    };
    let f = towards.map(|c| -c);
    let right = [
        f[1] * up[2] - f[2] * up[1],
        f[2] * up[0] - f[0] * up[2],
        f[0] * up[1] - f[1] * up[0],
    ];
    let eye = [0, 1, 2].map(|k| cam.target[k] + 250.0 * towards[k]);
    let depth: f64 = (0..3).map(|k| (anchor[k] - eye[k]) * f[k]).sum();
    let mm = depth * 2.0 * (22.5_f64).to_radians().tan() / h;
    let (x0, y0, _) = cam.project(anchor, w, h).unwrap();
    let p0 = view_plane_point(&cam, w, h, x0, y0, anchor).unwrap();
    assert!(dist(p0, anchor) < 1e-9, "{p0:?}");
    let p1 = view_plane_point(&cam, w, h, x0 + 36.0, y0 - 24.0, anchor).unwrap();
    let want = [0, 1, 2].map(|k| anchor[k] + (36.0 * right[k] + 24.0 * up[k]) * mm);
    assert!(dist(p1, want) < 1e-9, "{p1:?} vs {want:?}");
}

/// Steps of one grab that wait for the session are one step by the sum of their drags; a step of
/// another grab (another centre, layer or radius) or of another brush is not joined.
#[test]
fn queued_steps_of_one_grab_are_joined_by_adding_their_drags() {
    let s = settings();
    let (_, mut back) = grab_touch("L", [0.0, 0.5, 0.5], [1.0, 0.0, 2.0], &s);
    let (_, next) = grab_touch("L", [0.0, 0.5, 0.5], [0.5, -1.0, 0.25], &s);
    assert!(join_grab(&mut back, &next));
    assert_eq!(back["drag"], json!([1.5, -1.0, 2.25]));
    let (_, other_centre) = grab_touch("L", [0.0, 0.5, 0.75], [1.0, 0.0, 0.0], &s);
    assert!(!join_grab(&mut back, &other_centre));
    let (_, other_layer) = grab_touch("M", [0.0, 0.5, 0.5], [1.0, 0.0, 0.0], &s);
    assert!(!join_grab(&mut back, &other_layer));
    let mut wider = s;
    wider.radius = 9.0;
    let (_, other_radius) = grab_touch("L", [0.0, 0.5, 0.5], [1.0, 0.0, 0.0], &wider);
    assert!(!join_grab(&mut back, &other_radius));
    let (_, draw) = touch(Brush::Draw, "L", [0.0; 3], None, [0.0, 0.0, 1.0], &s).unwrap();
    assert!(!join_grab(&mut back, &draw));
    assert_eq!(back["drag"], json!([1.5, -1.0, 2.25]), "left as it was");
}

/// BUG-58: Draw and Inflate lay the touches of a drag a tenth of the radius apart (a third
/// before, and still a third while the session is behind), and each after the first gives the
/// share of the depth that keeps the build-up per millimetre what touches a third of the radius
/// apart with the whole depth gave; the other brushes keep a third and the whole. 0.2 mm is the
/// least.
#[test]
fn draw_and_inflate_lay_touches_a_tenth_of_the_radius_apart_with_a_third_of_the_depth() {
    for b in [Brush::Draw, Brush::Inflate] {
        assert!((spacing(b, 44.0, false) - 4.4).abs() < 1e-12);
        assert!((spacing(b, 10.0, false) - 1.0).abs() < 1e-12);
        assert!((spacing(b, 1.0, false) - 0.2).abs() < 1e-12);
        // behind: a third, as before
        assert!((spacing(b, 44.0, true) - 13.2).abs() < 1e-12);
        assert!((drag_depth_share(b, 44.0, 4.4) - 1.0 / 3.0).abs() < 1e-12);
        assert!((drag_depth_share(b, 44.0, 13.2) - 1.0).abs() < 1e-12);
        // radius 1: 0.2 apart instead of 0.3
        assert!((drag_depth_share(b, 1.0, 0.2) - 0.2 / 0.3).abs() < 1e-12);
        // the depth per millimetre of the drag: as touches 0.3 r apart with the whole depth
        let r = 20.0;
        for behind in [false, true] {
            let apart = spacing(b, r, behind);
            let per_mm = drag_depth_share(b, r, apart) / apart;
            assert!((per_mm - 1.0 / (0.3 * r)).abs() < 1e-12);
        }
    }
    for b in [Brush::Smooth, Brush::Pinch, Brush::Flatten, Brush::Mask] {
        assert!((spacing(b, 10.0, false) - 3.0).abs() < 1e-12);
        assert!((drag_depth_share(b, 10.0, 3.0) - 1.0).abs() < 1e-12);
    }
}

// ---------------------------------------------------------------- the crease pass, faster

/// `creased` as it was made before it kept the triangles of each point in two flat lists and
/// the unit normals of the triangles once (a list per point, every unit worked out again in the
/// inner loop): the oracle of the tests below.
fn creased_before(
    positions: &[[f32; 3]],
    triangles: &[[u32; 3]],
    crease_degrees: f64,
) -> (Vec<f64>, Vec<f64>, Vec<u32>) {
    type V = [f64; 3];
    let sub = |a: V, b: V| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let cross = |a: V, b: V| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let dot = |a: V, b: V| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let unit = |a: V| {
        let l = dot(a, a).sqrt();
        if l < 1e-300 {
            [0.0, 0.0, 1.0]
        } else {
            [a[0] / l, a[1] / l, a[2] / l]
        }
    };
    let wide = |p: [f32; 3]| p.map(f64::from);
    let face: Vec<V> = triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| wide(positions[i as usize]));
            cross(sub(b, a), sub(c, a))
        })
        .collect();
    let mut at_vertex: Vec<Vec<usize>> = vec![Vec::new(); positions.len()];
    for (k, t) in triangles.iter().enumerate() {
        for &i in t {
            at_vertex[i as usize].push(k);
        }
    }
    let limit = crease_degrees.to_radians().cos();
    let mut out_p = Vec::new();
    let mut out_n = Vec::new();
    let mut out_i = Vec::new();
    for (k, t) in triangles.iter().enumerate() {
        let own = unit(face[k]);
        for &i in t {
            let mut sum = [0.0; 3];
            for &j in &at_vertex[i as usize] {
                if dot(unit(face[j]), own) >= limit {
                    for c in 0..3 {
                        sum[c] += face[j][c];
                    }
                }
            }
            let n = unit(sum);
            out_p.extend(positions[i as usize].map(f64::from));
            out_n.extend(n);
            out_i.push(out_i.len() as u32);
        }
    }
    (out_p, out_n, out_i)
}

/// A box-like bumpy mesh: a grid on the six faces of a cube (hard edges at the cube's edges,
/// gentle bumps on the faces), a triangle with no area, and a triangle with a corner twice.
fn bumpy_box(n: u32) -> (Vec<[f32; 3]>, Vec<[u32; 3]>) {
    let mut p: Vec<[f32; 3]> = Vec::new();
    let mut index = std::collections::HashMap::new();
    let mut at = |q: [i32; 3], p: &mut Vec<[f32; 3]>| -> u32 {
        *index.entry(q).or_insert_with(|| {
            let bump = ((q[0] * 7 + q[1] * 13 + q[2] * 3) % 5) as f32 * 0.02;
            p.push([
                q[0] as f32 + bump,
                q[1] as f32 - bump,
                q[2] as f32 + 0.5 * bump,
            ]);
            (p.len() - 1) as u32
        })
    };
    let n = n as i32;
    let mut t = Vec::new();
    for axis in 0..3 {
        for side in [0, n] {
            for i in 0..n {
                for j in 0..n {
                    let q = |a: i32, b: i32| {
                        let mut v = [0; 3];
                        v[axis] = side;
                        v[(axis + 1) % 3] = a;
                        v[(axis + 2) % 3] = b;
                        v
                    };
                    let (a, b, c, d) = (
                        at(q(i, j), &mut p),
                        at(q(i + 1, j), &mut p),
                        at(q(i + 1, j + 1), &mut p),
                        at(q(i, j + 1), &mut p),
                    );
                    if side == 0 {
                        t.push([a, c, b]);
                        t.push([a, d, c]);
                    } else {
                        t.push([a, b, c]);
                        t.push([a, c, d]);
                    }
                }
            }
        }
    }
    t.push([t[3][0], t[3][0], t[3][1]]);
    let flat = [t[5][0], t[5][1], t[5][1]];
    t.push(flat);
    (p, t)
}

#[test]
fn the_crease_pass_gives_what_it_gave_before_to_the_bit() {
    let (p, t) = bumpy_box(9);
    for degrees in [10.0, 40.0, 89.0, 120.0] {
        let now = creased(&p, &t, degrees);
        let before = creased_before(&p, &t, degrees);
        let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        assert_eq!(bits(&now.0), bits(&before.0), "{degrees}");
        assert_eq!(bits(&now.1), bits(&before.1), "{degrees}");
        assert_eq!(now.2, before.2, "{degrees}");
    }
}

#[test]
fn the_indexed_crease_pass_draws_every_corner_the_same_with_fewer_vertices() {
    use sf_gui::sculptview::creased_indexed;
    for (p, t) in [bumpy_box(9), fold(20.0), fold(90.0)] {
        for degrees in [10.0, 40.0, 120.0] {
            let all = creased(&p, &t, degrees);
            let few = creased_indexed(&p, &t, degrees);
            assert_eq!(few.2.len(), all.2.len());
            for (c, &v) in few.2.iter().enumerate() {
                let v = v as usize;
                for k in 0..3 {
                    assert_eq!(few.0[3 * v + k].to_bits(), all.0[3 * c + k].to_bits());
                    assert_eq!(few.1[3 * v + k].to_bits(), all.1[3 * c + k].to_bits());
                }
            }
            // no two vertices are the same point with the same normal
            let mut seen = std::collections::HashSet::new();
            for v in 0..few.0.len() / 3 {
                let key: Vec<u64> = (0..3)
                    .flat_map(|k| [few.0[3 * v + k].to_bits(), few.1[3 * v + k].to_bits()])
                    .collect();
                assert!(seen.insert(key), "vertex {v} twice");
            }
        }
    }
    // on the bumpy box a smooth face shares its points: far fewer vertices than corners
    let (p, t) = bumpy_box(9);
    let few = creased_indexed(&p, &t, 40.0);
    assert!(
        few.0.len() / 3 < few.2.len() / 3,
        "{} vertices",
        few.0.len() / 3
    );
}

/// Milliseconds for the crease pass of a skin of about 131k triangles, in a release build (the
/// pass before took about 20 ms per 100k triangles on the machine the budget was set on).
const CREASED_131K_MS: f64 = 15.0;

#[test]
#[ignore = "time budget: run with --release -- --ignored"]
fn the_crease_pass_on_131k_triangles_is_quick() {
    for n in [105, 204] {
        let (p, t) = bumpy_box(n);
        let time = |f: &dyn Fn() -> usize| {
            let mut ms = Vec::new();
            let mut out = 0;
            for _ in 0..5 {
                let s = std::time::Instant::now();
                out = f();
                ms.push(s.elapsed().as_secs_f64() * 1000.0);
            }
            ms.sort_by(|a, b| a.total_cmp(b));
            (ms[2], out)
        };
        let (before, vb) = time(&|| creased_before(&p, &t, 40.0).0.len() / 3);
        let (now, vn) = time(&|| creased(&p, &t, 40.0).0.len() / 3);
        let (indexed, vi) = time(&|| sf_gui::sculptview::creased_indexed(&p, &t, 40.0).0.len() / 3);
        println!(
            "{} triangles: creased before {before:.2} ms ({vb} vertices), now {now:.2} ms ({vn}), indexed {indexed:.2} ms ({vi} vertices)",
            t.len()
        );
        if n == 105 && !cfg!(debug_assertions) {
            assert!(indexed <= CREASED_131K_MS, "{indexed:.2} ms");
        }
    }
}

#[test]
fn the_kept_crease_pass_follows_moved_points_to_the_pass_made_in_full() {
    use sf_gui::sculptview::{KeptCrease, creased_indexed};
    let (mut p, t) = bumpy_box(12);
    let t = std::sync::Arc::new(t);
    let mut kept = KeptCrease::new(&p, &t, 40.0);
    let mut seed = 0x5eed_u64;
    let mut next = move || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 33) as f64) / f64::from(1u32 << 31)
    };
    for round in 0..40 {
        // a dab: the points near a place move along a direction; some rounds fold an edge hard
        // (the corners there split another way), one moves nothing, one moves almost all
        let centre = [next() * 12.0, next() * 12.0, next() * 12.0];
        let push = if round % 7 == 3 { 3.0 } else { 0.15 };
        let reach = if round == 20 { 100.0 } else { 2.5 };
        if round != 10 {
            for q in &mut p {
                let d = (0..3)
                    .map(|k| (f64::from(q[k]) - centre[k]).powi(2))
                    .sum::<f64>()
                    .sqrt();
                if d < reach {
                    let w = (1.0 - d / reach) as f32;
                    q[0] += w * push as f32 * 0.3;
                    q[1] -= w * push as f32 * 0.5;
                    q[2] += w * push as f32;
                }
            }
        }
        assert!(kept.follow(&p, &t, 40.0), "round {round}");
        let full = creased_indexed(&p, &t, 40.0);
        let bits = |x: &[f64]| x.iter().map(|c| c.to_bits()).collect::<Vec<_>>();
        assert_eq!(bits(&kept.out.0), bits(&full.0), "positions, round {round}");
        assert_eq!(bits(&kept.out.1), bits(&full.1), "normals, round {round}");
        assert_eq!(kept.out.2, full.2, "corners, round {round}");
    }
    // other triangles: not followed
    let other = std::sync::Arc::new(t[1..].to_vec());
    assert!(!kept.follow(&p, &other, 40.0));
}
