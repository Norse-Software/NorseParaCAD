#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The camera a person moves, checked against its own definition and with the projection
//! written out in the test: what turning, sliding, zooming and fitting must do to where
//! things are on the screen.

mod common;

use common::Projector;
use sf_render::StandardView;
use sf_viewport::OrbitCamera;

const SIZE: (u32, u32) = (800, 600);

fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn cameras() -> Vec<OrbitCamera> {
    let mut v = Vec::new();
    for perspective in [true, false] {
        let mut c = OrbitCamera {
            perspective,
            target: [120.0, -40.0, 15.0],
            distance: 300.0,
            ..OrbitCamera::default()
        };
        c.set_angles(0.7, 0.4);
        v.push(c);
    }
    v
}

#[test]
fn the_eye_is_where_yaw_pitch_and_distance_say() {
    let mut c = OrbitCamera {
        target: [1.0, 2.0, 3.0],
        distance: 10.0,
        ..OrbitCamera::default()
    };
    c.set_angles(std::f64::consts::FRAC_PI_2, 0.0);
    let e = c.eye();
    assert!(
        near(e[0], 1.0, 1e-9) && near(e[1], 12.0, 1e-9) && near(e[2], 3.0, 1e-9),
        "{e:?}"
    );
    c.set_angles(std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_6);
    let e = c.eye();
    let d = ((e[0] - 1.0).powi(2) + (e[1] - 2.0).powi(2) + (e[2] - 3.0).powi(2)).sqrt();
    assert!(near(d, 10.0, 1e-9));
    assert!(
        near(e[2], 3.0 + 5.0, 1e-9),
        "height is distance * sin(pitch): {e:?}"
    );
}

#[test]
fn a_standard_view_looks_from_where_the_cpu_renderers_standard_view_does() {
    for view in [
        StandardView::Iso,
        StandardView::Front,
        StandardView::Back,
        StandardView::Left,
        StandardView::Right,
        StandardView::Top,
        StandardView::Bottom,
    ] {
        let mut c = OrbitCamera::default();
        c.look_from(view);
        let (dir, up) = sf_render::standard_direction(view);
        let d = c.towards_eye();
        for i in 0..3 {
            assert!(
                near(d[i], dir[i], 1e-12),
                "{view:?} direction {d:?} vs {dir:?}"
            );
            // the camera keeps its up square to the line of sight: the standard up with what
            // points along the line taken out
            let along: f64 = (0..3).map(|j| up[j] * dir[j]).sum();
            let sq: Vec<f64> = (0..3).map(|j| up[j] - along * dir[j]).collect();
            let n = sq.iter().map(|v| v * v).sum::<f64>().sqrt();
            assert!(near(c.up[i], sq[i] / n, 1e-12), "{view:?} up");
        }
        // and the camera it gives has the CPU renderer's own basis
        let ours = c.camera(1.0, 100.0).basis();
        let mut theirs = c.camera(1.0, 100.0);
        theirs.up = up;
        let t = theirs.basis();
        for k in 0..3 {
            for i in 0..3 {
                let (a, b) = match k {
                    0 => (ours.0[i], t.0[i]),
                    1 => (ours.1[i], t.1[i]),
                    _ => (ours.2[i], t.2[i]),
                };
                assert!(near(a, b, 1e-12));
            }
        }
    }
}

#[test]
fn the_front_view_has_x_to_the_right_and_z_up_on_the_screen() {
    let mut c = OrbitCamera::default();
    c.look_from(StandardView::Front);
    let (r, u) = c.screen_axes();
    assert!(
        near(r[0], 1.0, 1e-12) && near(u[2], 1.0, 1e-12),
        "{r:?} {u:?}"
    );
}

#[test]
fn turning_by_the_mouse_moves_yaw_and_pitch_by_the_pixels_and_stops_short_of_the_pole() {
    let mut c = OrbitCamera::default();
    let (y0, p0) = (c.yaw(), c.pitch());
    let (t0, d0) = (c.target, c.distance);
    c.orbit(100.0, -50.0, 0.01);
    assert!(
        near(c.yaw(), y0 - 1.0, 1e-12),
        "dragging right turns the eye to the left"
    );
    assert!(near(c.pitch(), p0 - 0.5, 1e-12));
    assert_eq!((c.target, c.distance), (t0, d0));
    c.orbit(0.0, 1e6, 0.01);
    assert!(near(c.pitch(), 89.0_f64.to_radians(), 1e-12));
    c.orbit(0.0, -1e6, 0.01);
    assert!(near(c.pitch(), -89.0_f64.to_radians(), 1e-12));
    // turning by hand leaves a standard view's own up behind
    c.look_from(StandardView::Bottom);
    c.orbit(1.0, 0.0, 0.01);
    let t = c.towards;
    let sq: Vec<f64> = (0..3).map(|j| [0.0, 0.0, 1.0][j] - t[2] * t[j]).collect();
    let n = sq.iter().map(|v| v * v).sum::<f64>().sqrt();
    for (u, q) in c.up.iter().zip(&sq) {
        assert!(near(*u, q / n, 1e-12), "Z is up again: {:?}", c.up);
    }
}

#[test]
fn sliding_moves_the_model_with_the_pointer() {
    for c in cameras() {
        let mut moved = c;
        moved.pan(37.0, -21.0, f64::from(SIZE.1));
        let cam_before = c.camera(10.0, 2000.0);
        let cam_after = moved.camera(10.0, 2000.0);
        // the point that was at the middle of the picture is now 37 pixels right and 21 up
        // (screen y grows downward) of the middle
        let p0 = Projector::new(&cam_before, SIZE).project(c.target).unwrap();
        let p1 = Projector::new(&cam_after, SIZE).project(c.target).unwrap();
        assert!(near(p0.0, 400.0, 1e-6) && near(p0.1, 300.0, 1e-6));
        assert!(near(p1.0, 437.0, 1e-6), "{c:?}: x {}", p1.0);
        assert!(near(p1.1, 279.0, 1e-6), "{c:?}: y {}", p1.1);
        assert!(near(moved.distance, c.distance, 0.0));
    }
}

#[test]
fn zooming_keeps_the_point_under_the_pointer_where_it_is() {
    for c in cameras() {
        for (px, py, factor) in [
            (600.0, 200.0, 0.8),
            (100.0, 500.0, 1.25),
            (400.0, 300.0, 0.5),
        ] {
            let ndc = [px / 400.0 - 1.0, 1.0 - py / 300.0];
            // the point of the target plane under the pointer, found from the ray
            let (o, d) = c.ray(px, py, f64::from(SIZE.0), f64::from(SIZE.1));
            let (_, _, f) = c.camera(1.0, 2.0).basis();
            let depth_to_target = (0..3).map(|i| (c.target[i] - o[i]) * f[i]).sum::<f64>();
            let along = depth_to_target / (0..3).map(|i| d[i] * f[i]).sum::<f64>();
            let p = [0, 1, 2].map(|i| o[i] + d[i] * along);
            let mut z = c;
            z.zoom_at(factor, ndc, f64::from(SIZE.0) / f64::from(SIZE.1));
            assert!(near(z.distance, c.distance * factor, 1e-9));
            let cam = z.camera(10.0, 2000.0);
            let at = Projector::new(&cam, SIZE).project(p).unwrap();
            assert!(
                near(at.0, px, 1e-6) && near(at.1, py, 1e-6),
                "{c:?} ({px},{py}): now at ({}, {})",
                at.0,
                at.1
            );
        }
    }
}

#[test]
fn a_ray_through_a_pixel_comes_back_to_that_pixel() {
    for c in cameras() {
        let cam = c.camera(10.0, 2000.0);
        let proj = Projector::new(&cam, SIZE);
        for (px, py) in [(0.5, 0.5), (400.0, 300.0), (799.5, 10.0), (123.4, 456.7)] {
            let (o, d) = c.ray(px, py, f64::from(SIZE.0), f64::from(SIZE.1));
            for t in [50.0, 300.0, 700.0] {
                let p = [0, 1, 2].map(|i| o[i] + d[i] * t);
                let q = proj.project(p).unwrap();
                assert!(
                    near(q.0, px, 1e-6) && near(q.1, py, 1e-6),
                    "{c:?}: ({px},{py}) -> ({},{})",
                    q.0,
                    q.1
                );
            }
        }
    }
}

#[test]
fn fitting_puts_the_whole_box_in_the_picture_and_fills_it() {
    let aspect = f64::from(SIZE.0) / f64::from(SIZE.1);
    // a box of every proportion, a wide one and a tall one among them
    for bounds in [
        ([-50.0, -20.0, 0.0], [250.0, 80.0, 120.0]),
        ([0.0, 0.0, 0.0], [900.0, 30.0, 30.0]),
        ([0.0, 0.0, 0.0], [30.0, 30.0, 900.0]),
    ] {
        for perspective in [true, false] {
            for view in [
                StandardView::Iso,
                StandardView::Front,
                StandardView::Top,
                StandardView::Right,
            ] {
                let mut c = OrbitCamera {
                    perspective,
                    ..OrbitCamera::default()
                };
                c.look_from(view);
                c.fit(bounds, aspect, 1.1);
                let cam = c.camera_for(Some(bounds));
                let proj = Projector::new(&cam, SIZE);
                let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
                for x in [bounds.0[0], bounds.1[0]] {
                    for y in [bounds.0[1], bounds.1[1]] {
                        for z in [bounds.0[2], bounds.1[2]] {
                            let p = proj.project([x, y, z]).unwrap();
                            assert!(
                                p.2 >= cam.near && p.2 <= cam.far,
                                "{view:?}: depth {} outside {}..{}",
                                p.2,
                                cam.near,
                                cam.far
                            );
                            x0 = x0.min(p.0);
                            x1 = x1.max(p.0);
                            y0 = y0.min(p.1);
                            y1 = y1.max(p.1);
                        }
                    }
                }
                let tag = format!("{view:?} perspective={perspective} {bounds:?}");
                assert!(
                    x0 >= 0.0 && y0 >= 0.0 && x1 <= f64::from(SIZE.0) && y1 <= f64::from(SIZE.1),
                    "{tag}: {x0} {x1} {y0} {y1}"
                );
                let fill = ((x1 - x0) / f64::from(SIZE.0)).max((y1 - y0) / f64::from(SIZE.1));
                assert!(fill > 0.8, "{tag}: fills only {fill}");
                // centred
                assert!(
                    near((x0 + x1) / 2.0, 400.0, 40.0) && near((y0 + y1) / 2.0, 300.0, 40.0),
                    "{tag}"
                );
            }
        }
    }
}

#[test]
fn a_point_goes_to_the_pixel_a_ray_through_that_pixel_passes_it_at() {
    for c in cameras() {
        for p in [
            [120.0, -40.0, 15.0],
            [200.0, 10.0, -30.0],
            [60.0, -90.0, 80.0],
        ] {
            let (x, y, z) = c.project(p, f64::from(SIZE.0), f64::from(SIZE.1)).unwrap();
            assert!(z > 0.0);
            let (o, d) = c.ray(x, y, f64::from(SIZE.0), f64::from(SIZE.1));
            // the point is on the ray: its offset from the ray's line is nothing
            let rel = [0, 1, 2].map(|i| p[i] - o[i]);
            let along = rel[0] * d[0] + rel[1] * d[1] + rel[2] * d[2];
            let off = (0..3)
                .map(|i| (rel[i] - along * d[i]).powi(2))
                .sum::<f64>()
                .sqrt();
            assert!(off < 1e-6, "{c:?} {p:?}: {off}");
            // and the pixel agrees with the test's own projection
            let cam = c.camera(1.0, 2000.0);
            let q = Projector::new(&cam, SIZE).project(p).unwrap();
            assert!(near(q.0, x, 1e-6) && near(q.1, y, 1e-6));
        }
    }
    // behind the eye there is nothing to draw
    let mut c = OrbitCamera {
        perspective: true,
        ..OrbitCamera::default()
    };
    c.target = [0.0; 3];
    let behind = [c.eye()[0] * 3.0, c.eye()[1] * 3.0, c.eye()[2] * 3.0];
    assert!(c.project(behind, 800.0, 600.0).is_none());
}
