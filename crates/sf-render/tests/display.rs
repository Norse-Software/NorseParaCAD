#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The dressing of the view (wave 5, agent 5.5): the shadow of a point on the floor from the
//! light's direction, the mirror image, the projection of a point with a known field of view,
//! the generated sky, and small pictures read pixel by pixel. Expected numbers are worked out
//! by hand in the comments, not by the code under test.

use sf_render::display::{
    DisplaySettings, Sky, distance_to_cover, extras, fov_to_cover, generated_sky, light_towards,
    mirror_point, project, render_dressed, shadow_point,
};
use sf_render::{Camera, Marker, Options, Projection, Scene, Triangle};

fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn cam(eye: [f64; 3], projection: Projection, ortho_height: f64) -> Camera {
    Camera {
        eye,
        target: [0.0; 3],
        up: [0.0, 0.0, 1.0],
        projection,
        ortho_height,
        near: 0.1,
        far: 1000.0,
    }
}

#[test]
fn a_point_throws_its_shadow_the_height_over_tan_of_the_elevation_away() {
    // Light from +X (azimuth 90) at 45 degrees: a point 10 up has its shadow 10 / tan 45 = 10
    // towards -X, level with the floor.
    let l = light_towards(90.0, 45.0);
    let s = shadow_point([0.0, 0.0, 10.0], l, 0.0).unwrap();
    assert!(
        near(s[0], -10.0, 1e-9) && near(s[1], 0.0, 1e-9) && near(s[2], 0.0, 1e-12),
        "{s:?}"
    );
    // Light from +Y (azimuth 0) at 30 degrees, floor at z = 2: a point at z = 7 (5 up)
    // has its shadow 5 / tan 30 = 8.660254 towards -Y.
    let l = light_towards(0.0, 30.0);
    let s = shadow_point([1.0, 4.0, 7.0], l, 2.0).unwrap();
    assert!(near(s[0], 1.0, 1e-9), "{s:?}");
    assert!(near(s[1], 4.0 - 8.660254, 1e-5), "{s:?}");
    assert!(near(s[2], 2.0, 1e-12));
    // a point on the floor is its own shadow; a light on the horizon throws none
    let on = shadow_point([3.0, 4.0, 2.0], l, 2.0).unwrap();
    assert!(near(on[0], 3.0, 1e-9) && near(on[1], 4.0, 1e-9));
    assert!(shadow_point([0.0, 0.0, 5.0], light_towards(10.0, 0.0), 0.0).is_none());
}

#[test]
fn the_mirror_image_is_as_far_below_the_floor_as_the_point_is_above() {
    assert_eq!(mirror_point([1.0, 2.0, 3.0], 1.0), [1.0, 2.0, -1.0]);
    assert_eq!(mirror_point([1.0, 2.0, -4.0], 0.0), [1.0, 2.0, 4.0]);
}

#[test]
fn a_point_lands_where_the_field_of_view_says() {
    // Eye 10 in front (at -Y), looking at the origin, Z up. A point 3 to the right and 2 up,
    // in the plane of the target (depth 10), picture 1.5 times as wide as tall.
    // Field of view 90: tan 45 = 1: x = 3 / (10 * 1 * 1.5) = 0.2, y = 2 / (10 * 1) = 0.2.
    let c = cam(
        [0.0, -10.0, 0.0],
        Projection::Perspective { fov_deg: 90.0 },
        1.0,
    );
    let p = project(&c, [3.0, 0.0, 2.0], 1.5).unwrap();
    assert!(near(p[0], 0.2, 1e-12) && near(p[1], 0.2, 1e-12), "{p:?}");
    // Field of view 60: tan 30 = 0.57735: x = 3 / (10 * 0.57735 * 1.5) = 0.34641.
    let c = cam(
        [0.0, -10.0, 0.0],
        Projection::Perspective { fov_deg: 60.0 },
        1.0,
    );
    let p = project(&c, [3.0, 0.0, 0.0], 1.5).unwrap();
    assert!(near(p[0], 0.34641, 1e-5), "{p:?}");
    // farther away (depth 20) the same point is half as far from the middle
    let q = project(&c, [3.0, 10.0, 0.0], 1.5).unwrap();
    assert!(near(q[0], p[0] / 2.0, 1e-9), "{q:?}");
    // a parallel view of height 20: x = 3 / (10 * 1.5) = 0.2 at any depth
    let o = cam([0.0, -10.0, 0.0], Projection::Orthographic, 20.0);
    for y in [0.0, 50.0] {
        let p = project(&o, [3.0, y, 0.0], 1.5).unwrap();
        assert!(near(p[0], 0.2, 1e-12) && near(p[1], 0.0, 1e-12), "{p:?}");
    }
    // behind the eye there is no place
    assert!(project(&c, [0.0, -20.0, 0.0], 1.0).is_none());
}

#[test]
fn the_field_of_view_that_covers_a_height_at_a_distance() {
    // 20 tall at 10 away: the half angle has tan = 1, so 2 x 45 = 90 degrees
    assert!(near(fov_to_cover(20.0, 10.0), 90.0, 1e-9));
    assert!(near(distance_to_cover(20.0, 90.0), 10.0, 1e-9));
    // 2 tall at 1 away is 90 too; 10 tall at 5 away likewise
    assert!(near(fov_to_cover(10.0, 5.0), 90.0, 1e-9));
    // 20 tall at 17.3205 away: tan(half) = 10 / 17.3205 = 0.57735, so 60 degrees
    assert!(near(fov_to_cover(20.0, 17.320508), 60.0, 1e-5));
}

fn white() -> Options {
    Options {
        width: 300,
        height: 200,
        background: [255, 255, 255],
        gradient: false,
        background_bottom: None,
        supersample: 1,
        label_scale: 1,
    }
}

/// The middle of the pixels that are not white.
fn centre_of_ink(rgb: &[u8], w: usize, h: usize) -> (f64, f64) {
    let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 3;
            if rgb[i..i + 3] != [255, 255, 255] {
                sx += x as f64 + 0.5;
                sy += y as f64 + 0.5;
                n += 1.0;
            }
        }
    }
    assert!(n > 0.0, "nothing drawn");
    (sx / n, sy / n)
}

#[test]
fn the_picture_puts_a_marker_where_the_projection_says() {
    // 300 x 200 (aspect 1.5), field of view 90, point (3, 0, 2) seen from 10 in front:
    // x = 0.2, y = 0.2 -> column (0.2 + 1) / 2 x 300 = 180, row (1 - 0.2) / 2 x 200 = 80.
    let c = cam(
        [0.0, -10.0, 0.0],
        Projection::Perspective { fov_deg: 90.0 },
        1.0,
    );
    let mut scene = Scene::default();
    scene.markers.push(Marker {
        at: [3.0, 0.0, 2.0],
        colour: [200, 0, 0],
        radius: 3.0,
    });
    let image = sf_render::render(&scene, &c, &white()).unwrap();
    let (cx, cy) = centre_of_ink(&image.rgb, 300, 200);
    assert!(near(cx, 180.0, 1.0) && near(cy, 80.0, 1.0), "({cx}, {cy})");
    // field of view 60, the point (3, 0, 0): x = 0.34641 -> column (1.34641 / 2) x 300 = 201.96
    let c = cam(
        [0.0, -10.0, 0.0],
        Projection::Perspective { fov_deg: 60.0 },
        1.0,
    );
    scene.markers[0].at = [3.0, 0.0, 0.0];
    let image = sf_render::render(&scene, &c, &white()).unwrap();
    let (cx, cy) = centre_of_ink(&image.rgb, 300, 200);
    assert!(
        near(cx, 201.96, 1.0) && near(cy, 100.0, 1.0),
        "({cx}, {cy})"
    );
    // a parallel view of height 20: x = 0.2 whatever the field of view -> column 180
    let o = cam([0.0, -10.0, 0.0], Projection::Orthographic, 20.0);
    scene.markers[0].at = [3.0, 0.0, 0.0];
    let image = sf_render::render(&scene, &o, &white()).unwrap();
    let (cx, _) = centre_of_ink(&image.rgb, 300, 200);
    assert!(near(cx, 180.0, 1.0), "{cx}");
}

fn cuboid(lo: [f64; 3], hi: [f64; 3], colour: [u8; 3]) -> Vec<Triangle> {
    let c = |x: usize, y: usize, z: usize| {
        [
            if x == 0 { lo[0] } else { hi[0] },
            if y == 0 { lo[1] } else { hi[1] },
            if z == 0 { lo[2] } else { hi[2] },
        ]
    };
    let mut out = Vec::new();
    let mut face = |a: [f64; 3], b: [f64; 3], cc: [f64; 3], d: [f64; 3], n: [f64; 3]| {
        for t in [[a, b, cc], [a, cc, d]] {
            out.push(Triangle {
                p: t,
                n: [n; 3],
                colour,
            });
        }
    };
    face(
        c(0, 0, 1),
        c(1, 0, 1),
        c(1, 1, 1),
        c(0, 1, 1),
        [0.0, 0.0, 1.0],
    );
    face(
        c(0, 0, 0),
        c(0, 1, 0),
        c(1, 1, 0),
        c(1, 0, 0),
        [0.0, 0.0, -1.0],
    );
    face(
        c(0, 0, 0),
        c(1, 0, 0),
        c(1, 0, 1),
        c(0, 0, 1),
        [0.0, -1.0, 0.0],
    );
    face(
        c(0, 1, 0),
        c(0, 1, 1),
        c(1, 1, 1),
        c(1, 1, 0),
        [0.0, 1.0, 0.0],
    );
    face(
        c(0, 0, 0),
        c(0, 0, 1),
        c(0, 1, 1),
        c(0, 1, 0),
        [-1.0, 0.0, 0.0],
    );
    face(
        c(1, 0, 0),
        c(1, 1, 0),
        c(1, 1, 1),
        c(1, 0, 1),
        [1.0, 0.0, 0.0],
    );
    out
}

fn cube_scene() -> Scene {
    Scene {
        triangles: cuboid([0.0; 3], [10.0; 3], [200, 40, 40]),
        ..Scene::default()
    }
}

#[test]
fn the_shadow_of_a_cube_lies_where_the_light_puts_it() {
    let scene = cube_scene();
    let bounds = scene.bounds().unwrap();
    // Light from +X at 45 degrees: the top (z = 10) is thrown 10 towards -X, so the shadow
    // covers x from -10 to 10 over y 0 to 10, a hair above the floor at z = 0.
    let s = DisplaySettings {
        shadows: true,
        light_azimuth_deg: 90.0,
        light_elevation_deg: 45.0,
        ..DisplaySettings::default()
    };
    let e = extras(&scene.triangles, bounds, &s);
    assert!(!e.shadow.is_empty());
    let pts: Vec<[f64; 3]> = e.shadow.iter().flat_map(|t| t.p).collect();
    let min = |k: usize| pts.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min);
    let max = |k: usize| pts.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max);
    assert!(near(min(0), -10.0, 1e-9) && near(max(0), 10.0, 1e-9));
    assert!(near(min(1), 0.0, 1e-9) && near(max(1), 10.0, 1e-9));
    assert!(
        pts.iter().all(|p| p[2] > 0.0 && p[2] < 0.01),
        "just above the floor"
    );
    // the floor is at the lowest point of the model, the mirror image under it
    assert_eq!(e.floor_z, 0.0);
    let r = DisplaySettings {
        reflection: 0.5,
        ..DisplaySettings::default()
    };
    let e = extras(&scene.triangles, bounds, &r);
    let zs: Vec<f64> = e.mirror.iter().flat_map(|t| t.p.map(|p| p[2])).collect();
    assert!(
        zs.iter().all(|z| (-10.0 - 1e-9..=1e-9).contains(z)),
        "{zs:?}"
    );
    assert!(zs.iter().any(|z| near(*z, -10.0, 1e-9)));
    // nothing asked, nothing added
    let none = extras(&scene.triangles, bounds, &DisplaySettings::default());
    assert!(none.floor.is_empty() && none.shadow.is_empty() && none.mirror.is_empty());
}

fn px(rgb: &[u8], w: usize, col: usize, row: usize) -> [f64; 3] {
    let i = (row * w + col) * 3;
    [0, 1, 2].map(|k| f64::from(rgb[i + k]))
}

#[test]
fn a_top_view_shows_the_shadow_darker_than_the_floor_beside_it() {
    let scene = cube_scene();
    // straight down on (0, 5): 120 x 120 pixels, 60 tall, so 2 pixels to the millimetre
    let c = Camera {
        eye: [0.0, 5.0, 100.0],
        target: [0.0, 5.0, 0.0],
        up: [0.0, 1.0, 0.0],
        projection: Projection::Orthographic,
        ortho_height: 60.0,
        near: 1.0,
        far: 300.0,
    };
    let opts = Options {
        width: 120,
        height: 120,
        ..white()
    };
    let on = DisplaySettings {
        shadows: true,
        floor: true,
        shadow_strength: 0.5,
        light_azimuth_deg: 90.0,
        light_elevation_deg: 45.0,
        ..DisplaySettings::default()
    };
    let (img, _) = render_dressed(&scene, &c, &opts, &on).unwrap();
    // x = -5 (inside the shadow, x -10 to 0) is column 60 + (-5) x 2 = 50; x = -14 (floor
    // only: the floor reaches 16 each way) is column 32; y = 5 is row 60.
    let shadow = px(&img.rgb, 120, 50, 60);
    let floor = px(&img.rgb, 120, 32, 60);
    for k in 0..3 {
        assert!(floor[k] > 150.0, "the floor is light: {floor:?}");
        let ratio = shadow[k] / floor[k];
        assert!(
            near(ratio, 0.5, 0.03),
            "channel {k}: shadow {shadow:?} floor {floor:?}"
        );
    }
    // the top of the cube (x = 5, column 70) is the cube's red, not the floor
    let top = px(&img.rgb, 120, 70, 60);
    assert!(top[0] > top[1] + 60.0, "{top:?}");
    // the floor on the lit side (x = 14, column 88) is the same as on the other
    let lit = px(&img.rgb, 120, 88, 60);
    for k in 0..3 {
        assert!(near(lit[k], floor[k], 1.5), "{lit:?} {floor:?}");
    }
    // with the shadow off the same pixel is plain floor
    let off = DisplaySettings {
        shadows: false,
        ..on
    };
    let (img, _) = render_dressed(&scene, &c, &opts, &off).unwrap();
    let plain = px(&img.rgb, 120, 50, 60);
    for k in 0..3 {
        assert!(near(plain[k], floor[k], 1.5), "{plain:?} {floor:?}");
    }
    // a plain view is exactly what `render` gives
    let (img, e) = render_dressed(&scene, &c, &opts, &DisplaySettings::default()).unwrap();
    assert_eq!(img, sf_render::render(&scene, &c, &opts).unwrap());
    assert!(e.floor.is_empty());
}

#[test]
fn the_floor_shows_the_model_where_it_is_reflected() {
    let scene = cube_scene();
    // from the front (-Y) and 30 degrees up, parallel, looking at (5, 5, 0), 100 x 100 pixels,
    // 40 tall: 2.5 pixels to the millimetre on the screen's up axis
    let dir = [0.0, -(30f64).to_radians().cos(), (30f64).to_radians().sin()];
    let target = [5.0, 5.0, 0.0];
    let c = Camera {
        eye: [
            target[0] + dir[0] * 100.0,
            target[1] + dir[1] * 100.0,
            target[2] + dir[2] * 100.0,
        ],
        target,
        up: [0.0, 0.0, 1.0],
        projection: Projection::Orthographic,
        ortho_height: 40.0,
        near: 1.0,
        far: 300.0,
    };
    let opts = Options {
        width: 100,
        height: 100,
        ..white()
    };
    // the point (5, 0, -1) of the mirror image (the front face just below the floor) is where
    // the screen shows it: column and row from the projection of the point
    let at = |p: [f64; 3]| {
        let n = project(&c, p, 1.0).unwrap();
        (
            ((n[0] + 1.0) / 2.0 * 100.0) as usize,
            ((1.0 - n[1]) / 2.0 * 100.0) as usize,
        )
    };
    let (col, row) = at([5.0, 0.0, -1.0]);
    let base = DisplaySettings {
        floor: true,
        ..DisplaySettings::default()
    };
    let (flat, _) = render_dressed(&scene, &c, &opts, &base).unwrap();
    let floor = px(&flat.rgb, 100, col, row);
    assert!(floor[1] > 150.0, "a light floor there: {floor:?}");
    let full = DisplaySettings {
        reflection: 1.0,
        ..base
    };
    let (mirror, e) = render_dressed(&scene, &c, &opts, &full).unwrap();
    assert!(!e.mirror.is_empty());
    let m = px(&mirror.rgb, 100, col, row);
    // the cube is red: the floor there turns red when it is a mirror
    assert!(m[0] > m[1] + 60.0 && m[1] < 120.0, "{m:?}");
    // half a mirror is halfway, channel by channel
    let half = DisplaySettings {
        reflection: 0.5,
        ..base
    };
    let (h, _) = render_dressed(&scene, &c, &opts, &half).unwrap();
    let hm = px(&h.rgb, 100, col, row);
    for k in 0..3 {
        assert!(
            near(hm[k], (floor[k] + m[k]) / 2.0, 1.5),
            "channel {k}: {hm:?}"
        );
    }
    // far to the side the floor is unchanged
    let far = px(&mirror.rgb, 100, 3, row);
    let far0 = px(&flat.rgb, 100, 3, row);
    assert_eq!(far, far0);
}

#[test]
fn the_generated_sky_has_the_colours_it_is_given() {
    // Clear day, strength 1, 16 rows: the top row's centre is 0.5 / 16 x 180 = 5.625 degrees
    // from straight up, cos = 0.995185; red = 0.92 + (0.52 - 0.92) x 0.995185 = 0.521926
    let h = generated_sky(Sky::Day, [255, 255, 255], None, 1.0, 16).unwrap();
    assert_eq!((h.width(), h.height()), (32, 16));
    let t = h.texel(7, 0);
    assert!(near(f64::from(t[0]), 0.521926, 1e-4), "{t:?}");
    // blue: 0.95 + (0.86 - 0.95) x 0.995185 = 0.860433
    assert!(near(f64::from(t[2]), 0.860433, 1e-4), "{t:?}");
    // the bottom row looks down: the floor colour at 0.6 (white: 0.6)
    let b = h.texel(7, 15);
    assert!(near(f64::from(b[1]), 0.6, 1e-6), "{b:?}");
    // strength multiplies the light
    let two = generated_sky(Sky::Day, [255, 255, 255], None, 2.0, 16).unwrap();
    assert!(near(f64::from(two.texel(7, 0)[0]), 2.0 * 0.521926, 2e-4));
    // a sun of strength 3 at azimuth 90, 45 up adds almost 3 straight at it, and nothing far off
    let sun = generated_sky(Sky::Day, [255; 3], Some((90.0, 45.0, 3.0)), 1.0, 32).unwrap();
    let none = generated_sky(Sky::Day, [255; 3], None, 1.0, 32).unwrap();
    let d = light_towards(90.0, 45.0);
    let add = sun.radiance(d)[0] - none.radiance(d)[0];
    assert!(add > 0.8 * 3.0 && add < 3.0 + 1e-6, "{add}");
    let away = light_towards(270.0, 45.0);
    assert!(near(sun.radiance(away)[0], none.radiance(away)[0], 1e-3));
    // the theme has no sky of its own to light with: the clear day's colours are used
    assert!(Sky::Theme.backdrop().is_none() && Sky::Dusk.backdrop().is_some());
}

#[test]
fn settings_are_checked_in_words() {
    assert!(DisplaySettings::default().check().is_ok());
    for bad in [
        DisplaySettings {
            fov_deg: 5.0,
            ..DisplaySettings::default()
        },
        DisplaySettings {
            reflection: 1.5,
            ..DisplaySettings::default()
        },
        DisplaySettings {
            light_elevation_deg: 0.0,
            ..DisplaySettings::default()
        },
        DisplaySettings {
            shadow_strength: f64::NAN,
            ..DisplaySettings::default()
        },
    ] {
        assert!(bad.check().is_err());
    }
}
