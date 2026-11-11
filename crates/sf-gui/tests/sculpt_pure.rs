#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The plain numbers of the Sculpt tab, without a window: the colour of a stretch, the circle of
//! the brush, the touches laid along a drag, the stretched areas, the command a touch gives and
//! the numbers typed in boxes. Expectations are worked out here. (F14.2.)

use serde_json::json;
use sf_gui::sculptui::{Brush, BrushSettings, Falloff, StretchMode};
use sf_gui::sculptview::{Sampler, circle_points, creased, heat_colour, touch, triangle_heat};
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
    assert!(a.get("symmetry").is_none());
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
fn a_grab_pulls_along_the_surface_from_the_last_touch_and_a_mask_touch_paints_the_mask() {
    let n = [0.0, 0.0, 1.0];
    // the first touch of a grab has nothing to pull from
    assert!(touch(Brush::Grab, "L", [0.0; 3], None, n, &settings()).is_none());
    // the way from the last touch to this one, without the part that goes through the surface
    let (name, a) = touch(
        Brush::Grab,
        "L",
        [4.0, 3.0, 5.0],
        Some([1.0, 1.0, 1.0]),
        n,
        &settings(),
    )
    .unwrap();
    assert_eq!(name, "sculpt.stroke");
    assert_eq!(a["at_point"], json!([1.0, 1.0, 1.0]));
    assert_eq!(a["drag"], json!([3.0, 2.0, 0.0]));
    assert_eq!(a["brush"]["kind"], "grab");
    // a tilted normal removes the part along it (the normal need not be a unit vector)
    let a = touch(
        Brush::Grab,
        "L",
        [2.0, 0.0, 0.0],
        Some([0.0, 0.0, 0.0]),
        [2.0, 0.0, 0.0],
        &settings(),
    )
    .unwrap()
    .1;
    let d: Vec<f64> = a["drag"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect();
    assert!(d.iter().all(|x| x.abs() < 1e-12), "{d:?}");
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

/// BUG-02: "Grab pulls along the wrong axis". With the camera at Front turned towards
/// Right, the pointer is dragged to the right over the Right face (+X). What the grab does is
/// worked out here from the camera and the face, not by the code under test.
///
/// Finding: the grab does not map the pointer's screen movement to the world at all. It takes the
/// two places of the skin under the pointer and pulls along the surface between them, without the
/// part through the surface (the design that `a_grab_pulls_along_the_surface...` and the mouse
/// test `grab_pulls_the_bump_along...` assert). On the Right face the surface runs along Y and Z,
/// so a drag to the right on the screen pulls along Y (towards Back), and never along X. The
/// screen axis is expected (camera right, which has an X part in this view) is what a grab in the
/// view plane would do; that is another design, not a mix-up of axes.
#[test]
fn on_the_right_face_a_drag_to_the_right_slides_along_the_face_and_never_along_x() {
    use sf_viewport::OrbitCamera;
    // Front is the eye at -Y; turned 35 degrees towards Right it is at (sin 35, -cos 35, 0)
    let a = 35.0_f64.to_radians();
    let mut cam = OrbitCamera {
        perspective: false,
        ..OrbitCamera::default()
    };
    cam.towards = [a.sin(), -a.cos(), 0.0];
    cam.up = [0.0, 0.0, 1.0];
    cam.target = [100.0, 0.0, 100.0];
    cam.distance = 600.0;
    let (w, h) = (800.0, 600.0);
    let (right, _up) = cam.screen_axes();
    // the camera's right is mostly +X, with a part along +Y
    assert!(right[0] > 0.8 && right[1] > 0.4, "{right:?}");
    // the face x = 100 under the pointer at two places, 80 px apart on the screen
    let hit = |px: f64, py: f64| {
        let (o, d) = cam.ray(px, py, w, h);
        let t = (100.0 - o[0]) / d[0];
        [100.0, o[1] + t * d[1], o[2] + t * d[2]]
    };
    let (from, at) = (hit(360.0, 300.0), hit(440.0, 300.0));
    let (name, a) = touch(
        Brush::Grab,
        "L",
        at,
        Some(from),
        [1.0, 0.0, 0.0],
        &settings(),
    )
    .unwrap();
    assert_eq!(name, "sculpt.stroke");
    let drag: Vec<f64> = a["drag"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect();
    // along the face: nothing along X, a move along Y (the face is seen at an angle, so the
    // way across it is longer than the way across the screen would be)
    assert!(drag[0].abs() < 1e-12, "{drag:?}");
    assert!(drag[1].abs() > 10.0, "{drag:?}");
    // the same 80 px in the plane of the view is along the camera's right, with an X part
    let view_plane = [0, 1, 2].map(|k| right[k] * 80.0 * cam.view_height() / h);
    assert!(view_plane[0] > 10.0, "{view_plane:?}");
}
