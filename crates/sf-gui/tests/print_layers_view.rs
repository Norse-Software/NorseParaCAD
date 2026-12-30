#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The layer preview really drawn: the window gets a drawing device on the processor (the
//! software Vulkan, as `print_cuts_view.rs`), the 3D view is drawn exactly as in the program at
//! its default framing (the bed in the picture), and the pixels are read back. A box 40 x 30 x 20
//! at (100, 128) in red, the layer in front at height 10 (layer 50):
//!
//! * the cut face is a light patch at z = 10: its size on the screen is the area of the box's
//!   footprint projected by the camera (shoelace of the four corners), within 10 %;
//! * the ghost is drawn above the layer and not below: the pixels that differ between the picture
//!   with the ghost and without it all lie inside the projection of the box above z = 10, and
//!   there are many of them; at the top layer there is nothing above, so the two pictures are the
//!   same;
//! * the model below the layer is solid (a point on the side under the cut is the red of the
//!   body, the same with and without the ghost);
//! * the bed stays in the picture.
//!
//! One test in this file: two software devices in one process can crash.

use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(90), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args)
}

struct Shot {
    w: u32,
    h: u32,
    px: Vec<u8>,
}

impl Shot {
    fn rgb(&self, x: u32, y: u32) -> [i32; 3] {
        let k = ((y * self.w + x) * 4) as usize;
        [0, 1, 2].map(|c| i32::from(self.px[k + c]))
    }
}

fn shot(h: &mut Harness<'static, App>) -> Shot {
    let (w, hh, px) = h
        .state_mut()
        .shell
        .view_rgba(0)
        .expect("the view is on the card");
    Shot { w, h: hh, px }
}

fn screen(h: &Harness<'static, App>, s: &Shot, p: [f64; 3]) -> (f64, f64) {
    let d = &h.state().shell.docs[0];
    let (x, y, _) = d.camera.project(p, f64::from(s.w), f64::from(s.h)).unwrap();
    (x, y)
}

fn shoelace(p: &[(f64, f64)]) -> f64 {
    let n = p.len();
    0.5 * (0..n)
        .map(|i| p[i].0 * p[(i + 1) % n].1 - p[(i + 1) % n].0 * p[i].1)
        .sum::<f64>()
        .abs()
}

fn inside(poly: &[(f64, f64)], q: (f64, f64)) -> bool {
    let n = poly.len();
    let mut c = false;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a.1 > q.1) != (b.1 > q.1) && q.0 < a.0 + (q.1 - a.1) / (b.1 - a.1) * (b.0 - a.0) {
            c = !c;
        }
    }
    c
}

/// The convex hull of points (monotone chain).
fn hull(mut p: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    p.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let cross = |o: (f64, f64), a: (f64, f64), b: (f64, f64)| {
        (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
    };
    let mut lower: Vec<(f64, f64)> = Vec::new();
    for &q in &p {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], q) <= 0.0 {
            lower.pop();
        }
        lower.push(q);
    }
    let mut upper: Vec<(f64, f64)> = Vec::new();
    for &q in p.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], q) <= 0.0 {
            upper.pop();
        }
        upper.push(q);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

fn corners(z0: f64, z1: f64) -> Vec<[f64; 3]> {
    let mut v = Vec::new();
    for z in [z0, z1] {
        for (x, y) in [(80.0, 113.0), (120.0, 113.0), (120.0, 143.0), (80.0, 143.0)] {
            v.push([x, y, z]);
        }
    }
    v
}

fn toggle_ghost(h: &mut Harness<'static, App>) {
    h.get_by_role_and_label(Role::CheckBox, "Layer ghost")
        .scroll_to_me();
    h.run_steps(3);
    h.get_by_role_and_label(Role::CheckBox, "Layer ghost")
        .click();
    h.run_steps(3);
}

/// With `SHOT_DIR` set, the pictures are written there (PPM) to be looked at.
fn save(shots: &[(&str, &Shot)]) {
    let Ok(dir) = std::env::var("SHOT_DIR") else {
        return;
    };
    for (n, sh) in shots {
        let mut ppm = format!("P6 {} {} 255\n", sh.w, sh.h).into_bytes();
        for p in sh.px.chunks(4) {
            ppm.extend(&p[..3]);
        }
        std::fs::write(format!("{dir}/{n}.ppm"), ppm).unwrap();
    }
}

fn differing(a: &Shot, b: &Shot) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    for y in 0..a.h {
        for x in 0..a.w {
            let (p, q) = (a.rgb(x, y), b.rgb(x, y));
            if (0..3).map(|c| (p[c] - q[c]).abs()).sum::<i32>() > 12 {
                out.push((x, y));
            }
        }
    }
    out
}

#[test]
fn the_cut_face_has_the_projected_footprint_and_the_ghost_is_above_the_layer_and_not_below() {
    let Some(render) = sf_gui::shell::software_render_state() else {
        panic!("no software Vulkan device (lavapipe): install vulkan-swrast; this test needs it");
    };
    let project = std::env::temp_dir().join(format!("sf-print-layers-view-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.render = Some(render);
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    call(
        &h,
        "print.place",
        // (not at the middle of the bed: the view's build-volume corner line, a blue
        // line down the middle of the picture, ran through the cut face and cost it pixels)
        json!({"body": "Solid1", "at": [100, 128]}),
    );
    call(
        &h,
        "print.set_colour",
        json!({"body": "Solid1", "slot": 1, "colour": "#D62828"}),
    );
    h.state_mut().shell.settings_open = true;
    h.run_steps(3);
    h.state_mut().shell.show_print = false; // the tab is on by default: start from off
    h.get_by_role_and_label(Role::CheckBox, "Show Print (preview)")
        .click();
    h.run_steps(3);
    h.state_mut().shell.settings_open = false;
    h.run_steps(3);
    h.get_by_label("Print").click();
    h.run_steps(3);
    h.state_mut().shell.print_focus("Layers", None);
    h.run_steps(4);
    // the Print tab shows the plate and the bed by itself
    settle(&mut h, "the plate", |a| a.shell.docs[0].on_plate());
    h.run_steps(5);
    h.get_by_role_and_label(Role::CheckBox, "Layer preview")
        .click();
    settle(&mut h, "the layers", |a| {
        a.shell.print_layers().is_some_and(|l| l.count() == 100)
    });
    h.run_steps(8);
    assert!(h.state().shell.docs[0].bed_shown(), "the bed stays");
    // closer to the box: the Print tab frames the whole build volume under its strip and clear
    // of the navigation cube (6e3d58a), and the box is then too small in it to count the solid
    // side under the layer; a camera set by hand is not framed again
    {
        let cam = &mut h.state_mut().shell.docs[0].camera;
        cam.target = [100.0, 128.0, 10.0];
        cam.distance *= 0.4;
    }
    h.run_steps(5);

    // ---- the layer at height 10 -----------------------------------------------------------
    h.state_mut().shell.print_layers_goto(50);
    h.run_steps(8);
    assert_eq!(h.state().shell.print_layers().unwrap().layer, 50);
    let with_ghost = shot(&mut h);
    toggle_ghost(&mut h);
    h.run_steps(8);
    assert!(h.state().shell.print_layers().unwrap().ghost_off);
    let plain = shot(&mut h);
    save(&[("ghost", &with_ghost), ("plain", &plain)]);
    assert_eq!((plain.w, plain.h), (with_ghost.w, with_ghost.h));

    // the cut face: the projected footprint at z = 10
    let quad: Vec<(f64, f64)> = corners(10.0, 10.0)[..4]
        .iter()
        .map(|&p| screen(&h, &plain, p))
        .collect();
    let want = shoelace(&quad);
    assert!(want > 400.0, "the footprint is seen: {want} px");
    let mid = (
        quad.iter().map(|p| p.0).sum::<f64>() / 4.0,
        quad.iter().map(|p| p.1).sum::<f64>() / 4.0,
    );
    let face = plain.rgb(mid.0.round() as u32, mid.1.round() as u32);
    // light: lighter than the red of the body (a pure #D62828 is dark in green and blue)
    assert!(
        face[1] > 90 && face[2] > 90,
        "the cut face is light: {face:?}"
    );
    let mut n = 0usize;
    let mut outside = 0usize;
    for y in 0..plain.h {
        for x in 0..plain.w {
            let c = plain.rgb(x, y);
            if (0..3).all(|k| (c[k] - face[k]).abs() <= 18) {
                n += 1;
                if !inside(&quad, (f64::from(x) + 0.5, f64::from(y) + 0.5))
                    && !quad.iter().any(|q| {
                        (q.0 - f64::from(x)).abs() < 2.5 && (q.1 - f64::from(y)).abs() < 2.5
                    })
                {
                    // allow the antialiased rim: within 1.5 px of an edge
                    outside += 1;
                }
            }
        }
    }
    let ratio = n as f64 / want;
    assert!(
        (0.9..=1.1).contains(&ratio),
        "{n} light pixels against {want:.0} projected: ratio {ratio:.3}"
    );
    assert!(
        (outside as f64) < 0.06 * want,
        "{outside} light pixels outside the footprint"
    );

    // the model below is solid: red on the side, the same with and without the ghost
    let lower = hull(
        corners(0.0, 10.0)
            .iter()
            .map(|&p| screen(&h, &plain, p))
            .collect(),
    );
    let upper = hull(
        corners(10.0, 20.0)
            .iter()
            .map(|&p| screen(&h, &plain, p))
            .collect(),
    );
    let diff = differing(&with_ghost, &plain);
    assert!(
        diff.len() > 150,
        "the ghost is seen: {} pixels differ",
        diff.len()
    );
    let margin = 3.0;
    let out_of_upper = diff
        .iter()
        .filter(|&&(x, y)| {
            let q = (f64::from(x) + 0.5, f64::from(y) + 0.5);
            !inside(&upper, q)
                && ![(margin, 0.0), (-margin, 0.0), (0.0, margin), (0.0, -margin)]
                    .iter()
                    .any(|d| inside(&upper, (q.0 + d.0, q.1 + d.1)))
        })
        .count();
    assert_eq!(
        out_of_upper,
        0,
        "the ghost reaches below the layer: {out_of_upper} of {} pixels",
        diff.len()
    );
    // a pixel in the lower box and outside the upper one is the solid body, ghost or not
    let mut seen_solid = 0;
    for y in 0..plain.h {
        for x in 0..plain.w {
            let q = (f64::from(x) + 0.5, f64::from(y) + 0.5);
            let clear = [(4.0, 0.0), (-4.0, 0.0), (0.0, 4.0), (0.0, -4.0), (0.0, 0.0)]
                .iter()
                .all(|d| !inside(&upper, (q.0 + d.0, q.1 + d.1)));
            let deep = [(4.0, 0.0), (-4.0, 0.0), (0.0, 4.0), (0.0, -4.0)]
                .iter()
                .all(|d| inside(&lower, (q.0 + d.0, q.1 + d.1)));
            if clear && deep {
                let (a, b) = (plain.rgb(x, y), with_ghost.rgb(x, y));
                assert_eq!(a, b, "pixel {x},{y} under the layer changed with the ghost");
                // red body: red well over green (the build volume's blue edge runs over the
                // box at the middle of the picture, so not every pixel is the body's)
                if a[0] > a[1] + 40 {
                    seen_solid += 1;
                }
            }
        }
    }
    assert!(
        seen_solid > 200,
        "{seen_solid} red body pixels under the layer"
    );

    // ---- the top layer has nothing above it: the ghost changes nothing ---------------------------------
    toggle_ghost(&mut h);
    h.run_steps(4);
    h.state_mut().shell.print_layers_goto(100);
    h.run_steps(8);
    let top_with = shot(&mut h);
    toggle_ghost(&mut h);
    h.run_steps(8);
    let top_without = shot(&mut h);
    save(&[("top-ghost", &top_with), ("top-plain", &top_without)]);
    // the top layer's picture is steady: the cut face and the solid top face are not both drawn
    // at the same height (z-fighting shows as a mix of light and red triangles)
    for (what, s) in [("with ghost", &top_with), ("plain", &top_without)] {
        let pts: Vec<(f64, f64)> = corners(20.0, 20.0)
            .into_iter()
            .map(|c| screen(&h, s, c))
            .collect();
        let poly = hull(pts);
        let n = poly.len() as f64;
        let (cx, cy) = (
            poly.iter().map(|p| p.0).sum::<f64>() / n,
            poly.iter().map(|p| p.1).sum::<f64>() / n,
        );
        let small: Vec<(f64, f64)> = poly
            .iter()
            .map(|p| (cx + 0.8 * (p.0 - cx), cy + 0.8 * (p.1 - cy)))
            .collect();
        let mut v: Vec<[i32; 3]> = Vec::new();
        for y in 0..s.h {
            for x in 0..s.w {
                if inside(&small, (f64::from(x) + 0.5, f64::from(y) + 0.5)) {
                    v.push(s.rgb(x, y));
                }
            }
        }
        assert!(
            v.len() > 500,
            "{what}: only {} pixels of the top face",
            v.len()
        );
        for c in 0..3 {
            let m = v.iter().map(|p| f64::from(p[c])).sum::<f64>() / v.len() as f64;
            let var = v.iter().map(|p| (f64::from(p[c]) - m).powi(2)).sum::<f64>() / v.len() as f64;
            assert!(
                var < 4.0,
                "{what}: the top layer's face is not steady (channel {c}: variance {var:.1}, z-fighting)"
            );
        }
        // and it is the light cut face, not the red body
        let m0 = v.iter().map(|p| f64::from(p[0])).sum::<f64>() / v.len() as f64;
        let m1 = v.iter().map(|p| f64::from(p[1])).sum::<f64>() / v.len() as f64;
        assert!(
            m1 > 100.0 && m0 - m1 < 120.0,
            "{what}: the face is not the light cut face ({m0:.0},{m1:.0})"
        );
    }
    let same = differing(&top_with, &top_without);
    assert!(
        same.len() < 20,
        "nothing above the top layer: {} pixels differ",
        same.len()
    );
    // layer 1: nearly everything is above it
    toggle_ghost(&mut h);
    h.run_steps(4);
    h.state_mut().shell.print_layers_goto(1);
    h.run_steps(8);
    let low_with = shot(&mut h);
    toggle_ghost(&mut h);
    h.run_steps(8);
    let low_without = shot(&mut h);
    let d1 = differing(&low_with, &low_without);
    assert!(
        d1.len() > diff.len(),
        "more ghost at layer 1: {} against {}",
        d1.len(),
        diff.len()
    );
}
