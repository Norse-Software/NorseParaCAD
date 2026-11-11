#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The lights of F15.1a in the tracer: far-away lights beside the key and the fill, lamps with
//! a place (point and spot, soft shadows) and exposure, each checked against the formula the
//! module documents, worked out here.

use sf_render::{
    Background, Camera, Ground, Light, Lights, Material, PointLight, Projection, TraceOptions,
    TraceScene, render_trace,
};

type V3 = [f64; 3];

const W: u32 = 64;
const H: u32 = 48;
const GREY: f64 = 200.0 / 255.0;

fn top_camera() -> Camera {
    Camera {
        eye: [0.0, 0.0, 200.0],
        target: [0.0; 3],
        up: [0.0, 1.0, 0.0],
        projection: Projection::Orthographic,
        ortho_height: 48.0,
        near: 0.0,
        far: 1.0,
    }
}

/// The pixel the point (x, y) of the floor is in: 1 mm a pixel, X right, Y up, (0, 0) in the
/// middle.
fn pixel(x: f64, y: f64) -> (u32, u32) {
    ((x + 32.0).floor() as u32, (24.0 - y).floor() as u32)
}

/// A floor of grey 200 from -40 to 40 (normal up), and a box on it if asked for.
fn scene(with_box: bool) -> TraceScene {
    let mut s = TraceScene::default();
    let m = s.add_material(Material::plain([200; 3]));
    let pos = [
        -40.0, -40.0, 0.0, 40.0, -40.0, 0.0, 40.0, 40.0, 0.0, -40.0, 40.0, 0.0,
    ];
    s.add_mesh(&pos, &[0.0, 0.0, 1.0].repeat(4), &[0, 1, 2, 0, 2, 3], m);
    if with_box {
        // a box 4 mm square and 10 high at the middle: faces without normals
        let (lo, hi) = ([-2.0, -2.0, 0.0], [2.0, 2.0, 10.0]);
        let c = |x: usize, y: usize, z: usize| {
            [[lo[0], hi[0]][x], [lo[1], hi[1]][y], [lo[2], hi[2]][z]]
        };
        for q in [
            [c(0, 0, 1), c(1, 0, 1), c(1, 1, 1), c(0, 1, 1)],
            [c(0, 0, 0), c(1, 0, 0), c(1, 0, 1), c(0, 0, 1)],
            [c(1, 1, 0), c(0, 1, 0), c(0, 1, 1), c(1, 1, 1)],
            [c(1, 0, 0), c(1, 1, 0), c(1, 1, 1), c(1, 0, 1)],
            [c(0, 1, 0), c(0, 0, 0), c(0, 0, 1), c(0, 1, 1)],
        ] {
            let pos: Vec<f64> = q.iter().flatten().copied().collect();
            s.add_mesh(&pos, &[], &[0, 1, 2, 0, 2, 3], m);
        }
    }
    s
}

/// No key, no fill, no ambient light: only what a test adds.
fn dark() -> Lights {
    let off = Light {
        direction: [0.0, 0.0, 1.0],
        colour: [0.0; 3],
        radius_deg: 0.0,
        shadows: false,
    };
    Lights {
        key: off,
        fill: off,
        ambient: [0.0; 3],
    }
}

fn exact() -> TraceOptions {
    TraceOptions {
        samples: 1,
        shadow_samples: 1,
        ao_samples: 0,
        threads: 2,
        lights: dark(),
        background: Background::Colour([0, 0, 0]),
        ..TraceOptions::new(W, H)
    }
}

fn sun(direction: V3, e: f64) -> Light {
    Light {
        direction,
        colour: [e; 3],
        radius_deg: 0.0,
        shadows: true,
    }
}

fn lamp(position: V3, e: f64) -> PointLight {
    PointLight {
        position,
        colour: [e; 3],
        radius: 0.0,
        spot: None,
        shadows: true,
    }
}

fn unit(v: V3) -> V3 {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    v.map(|c| c / n)
}

fn grey_at(o: &TraceOptions, s: &TraceScene, x: f64, y: f64) -> f64 {
    let (img, _) = render_trace(s, &top_camera(), o).unwrap();
    let (px, py) = pixel(x, y);
    let p = img.pixel(px, py);
    assert_eq!(p[0], p[1]);
    f64::from(p[0])
}

/// The byte of a floor point lit by `e` (the colour 200 times the light, rounded).
fn byte(e: f64) -> f64 {
    (GREY * e * 255.0).round()
}

fn close(got: f64, want: f64, what: &str) {
    assert!(
        (got - want).abs() <= 1.0,
        "{what}: got {got}, expected {want}"
    );
}

#[test]
fn a_far_away_light_beside_the_key_lights_by_lambert() {
    let s = scene(false);
    let l = unit([0.6, 0.0, 0.8]);
    let one = TraceOptions {
        suns: vec![sun(l, 0.5)],
        ..exact()
    };
    // the floor's normal is up: E (n . L) = 0.5 * 0.8
    close(
        grey_at(&one, &s, 10.5, 3.5),
        byte(0.5 * 0.8),
        "one far-away light",
    );
    // two of them add up
    let two = TraceOptions {
        suns: vec![sun(l, 0.5), sun(unit([0.0, 0.0, 1.0]), 0.25)],
        ..exact()
    };
    close(
        grey_at(&two, &s, 10.5, 3.5),
        byte(0.5 * 0.8 + 0.25),
        "two far-away lights",
    );
    // one that shines from below the floor's own side gives nothing
    let below = TraceOptions {
        suns: vec![sun(unit([0.0, 0.0, -1.0]), 0.9)],
        ..exact()
    };
    assert_eq!(grey_at(&below, &s, 10.5, 3.5), 0.0);
    // its own colour per channel
    let coloured = TraceOptions {
        suns: vec![Light {
            colour: [0.5, 0.25, 0.0],
            ..sun([0.0, 0.0, 1.0], 0.0)
        }],
        ..exact()
    };
    let (img, _) = render_trace(&s, &top_camera(), &coloured).unwrap();
    let (px, py) = pixel(3.5, 3.5);
    let p = img.pixel(px, py);
    assert_eq!(p[2], 0);
    close(f64::from(p[0]), byte(0.5), "red");
    close(f64::from(p[1]), byte(0.25), "green");
}

#[test]
fn a_far_away_light_is_shut_out_by_a_box_unless_it_casts_no_shadows() {
    let s = scene(true);
    // a light from +x at 45 degrees: the box (10 high) shades the floor from x = -12 to -2
    let l = unit([1.0, 0.0, 1.0]);
    let mut o = TraceOptions {
        suns: vec![sun(l, 0.8)],
        ..exact()
    };
    assert_eq!(grey_at(&o, &s, -7.5, 0.5), 0.0, "in the shadow");
    close(
        grey_at(&o, &s, -14.5, 0.5),
        byte(0.8 * l[2]),
        "beyond the shadow",
    );
    close(
        grey_at(&o, &s, 7.5, 0.5),
        byte(0.8 * l[2]),
        "on the lit side",
    );
    o.suns[0].shadows = false;
    close(
        grey_at(&o, &s, -7.5, 0.5),
        byte(0.8 * l[2]),
        "a light with no shadows",
    );
    o.suns[0].shadows = true;
    o.shadows = false;
    close(grey_at(&o, &s, -7.5, 0.5), byte(0.8 * l[2]), "shadows off");
    // a wide light makes a part-lit edge at x = -12
    o.shadows = true;
    o.shadow_samples = 128;
    o.suns[0].radius_deg = 6.0;
    let edge = grey_at(&o, &s, -11.5, 0.5);
    assert!(edge > 5.0 && edge < byte(0.8 * l[2]) - 5.0, "edge {edge}");
}

#[test]
fn a_lamp_lights_by_the_inverse_square_and_the_cosine() {
    let s = scene(false);
    // the lamp 20 up over (10.5, 3.5); E is the light 1 unit away: floor E cos / r^2
    let at = [10.5, 3.5, 20.0];
    let o = TraceOptions {
        point_lights: vec![lamp(at, 400.0)],
        ..exact()
    };
    close(
        grey_at(&o, &s, 10.5, 3.5),
        byte(400.0 / 400.0),
        "under the lamp",
    );
    // 15 mm to the side: r^2 = 20^2 + 15^2 = 625, cos = 20 / 25
    close(
        grey_at(&o, &s, 25.5, 3.5),
        byte(400.0 / 625.0 * 0.8),
        "to the side",
    );
    // twice as far (40 up): a quarter
    let far = TraceOptions {
        point_lights: vec![lamp([10.5, 3.5, 40.0], 400.0)],
        ..exact()
    };
    close(grey_at(&far, &s, 10.5, 3.5), byte(0.25), "twice as high");
    // its colour per channel
    let red = TraceOptions {
        point_lights: vec![PointLight {
            colour: [400.0, 0.0, 0.0],
            ..lamp(at, 0.0)
        }],
        ..exact()
    };
    let (img, _) = render_trace(&s, &top_camera(), &red).unwrap();
    let (px, py) = pixel(10.5, 3.5);
    let p = img.pixel(px, py);
    assert_eq!((p[1], p[2]), (0, 0));
    close(f64::from(p[0]), byte(1.0), "red lamp");
    // under the floor: nothing, and what it would give is not taken from the light of a sun
    let under = TraceOptions {
        point_lights: vec![lamp([10.5, 3.5, -20.0], 400.0)],
        ..exact()
    };
    assert_eq!(grey_at(&under, &s, 10.5, 3.5), 0.0);
    let with_sun = TraceOptions {
        suns: vec![sun([0.0, 0.0, 1.0], 0.5)],
        ..under
    };
    close(
        grey_at(&with_sun, &s, 10.5, 3.5),
        byte(0.5),
        "a sun and a lamp under the floor",
    );
    // (with shadows on, the floor hides the lamp from itself; with them off the sign of the
    // cosine is all that keeps it out)
    let no_shadows = TraceOptions {
        shadows: false,
        ..with_sun
    };
    close(
        grey_at(&no_shadows, &s, 10.5, 3.5),
        byte(0.5),
        "the same with no shadows",
    );
    // the lamp's own place, exactly on a surface, does not blow up
    let on = TraceOptions {
        point_lights: vec![lamp([10.5, 3.5, 0.0], 400.0)],
        ..exact()
    };
    let _ = grey_at(&on, &s, 10.5, 3.5);
}

#[test]
fn a_spot_shines_inside_its_cone_only() {
    let s = scene(false);
    // 40 up, shining down, a cone of 40 degrees across: full inside 16 degrees off the axis
    // (80 % of the half angle), nothing from 20 degrees
    let spot = |cone: f64, dir: V3| PointLight {
        spot: Some((dir, cone)),
        ..lamp([0.5, 0.5, 40.0], 1600.0)
    };
    let o = TraceOptions {
        point_lights: vec![spot(40.0, [0.0, 0.0, -3.0])],
        ..exact()
    };
    // 10 mm off the axis is 14.0 degrees: inside the full part; r^2 = 40^2 + 10^2
    let r2: f64 = 1700.0;
    close(
        grey_at(&o, &s, 10.5, 0.5),
        byte(1600.0 / r2 * 40.0 / r2.sqrt()),
        "inside the cone",
    );
    // 20 mm off is 26.6 degrees: outside
    assert_eq!(grey_at(&o, &s, 20.5, 0.5), 0.0, "outside the cone");
    // 13 mm off is 18 degrees: between 16 and 20, so lit but less than a point lamp
    let point = TraceOptions {
        point_lights: vec![lamp([0.5, 0.5, 40.0], 1600.0)],
        ..exact()
    };
    let between = grey_at(&o, &s, 13.5, 0.5);
    assert!(
        between > 0.0 && between < grey_at(&point, &s, 13.5, 0.5) - 3.0,
        "{between}"
    );
    // a wider cone reaches further
    let wide = TraceOptions {
        point_lights: vec![spot(120.0, [0.0, 0.0, -1.0])],
        ..exact()
    };
    assert!(grey_at(&wide, &s, 20.5, 0.5) > 0.0);
    // shining sideways it lights the floor under it not at all
    let side = TraceOptions {
        point_lights: vec![spot(40.0, [1.0, 0.0, 0.0])],
        ..exact()
    };
    assert_eq!(grey_at(&side, &s, 0.5, 0.5), 0.0);
}

#[test]
fn a_lamp_is_shut_out_by_what_is_between_but_not_by_what_is_behind_it() {
    let s = scene(true);
    // the lamp 30 up at (-10, 0): the box (to z = 10, 4 mm square at the middle) lies between
    // it and the floor at x from 2.. : the line from the lamp over the box top corner (-2, 0,
    // 10) reaches the floor at x = -10 + 8 * 30 / 20 = 2
    let lamp_at = [-9.5, 0.5, 30.0];
    let o = TraceOptions {
        point_lights: vec![lamp(lamp_at, 900.0)],
        ..exact()
    };
    assert_eq!(grey_at(&o, &s, 4.5, 0.5), 0.0, "behind the box");
    assert!(grey_at(&o, &s, -20.5, 0.5) > 5.0, "the open floor");
    // a lamp 2 mm up at x = 20.5, to the right of the box (x from -2 to 2, 10 high): the floor
    // at x = 30.5 sees it, and the box lies beyond it on the same line (the line from the floor
    // through the lamp is at 5.7 mm where it crosses x = 2, under the box top), so a shadow ray
    // that did not stop at the lamp would be shut out by the box
    let low = TraceOptions {
        point_lights: vec![lamp([20.5, 0.5, 2.0], 900.0)],
        ..exact()
    };
    assert!(
        grey_at(&low, &s, 30.5, 0.5) > 5.0,
        "the box lies beyond the lamp"
    );
    // and the same with a lamp that has a size, so its shadow rays go to points of its disc
    let mut big = low.clone();
    big.point_lights[0].radius = 1.0;
    big.shadow_samples = 16;
    // all of the lamp is seen from there: as bright as with no shadows at all
    let mut free = big.clone();
    free.shadows = false;
    let (with, without) = (grey_at(&big, &s, 30.5, 0.5), grey_at(&free, &s, 30.5, 0.5));
    assert!(
        without > 5.0 && (with - without).abs() <= 2.0,
        "{with} against {without}"
    );
    // shadows off for the lamps' sake
    let off = TraceOptions {
        shadows: false,
        ..o.clone()
    };
    assert!(grey_at(&off, &s, 4.5, 0.5) > 5.0);
    let mut nos = o.clone();
    nos.point_lights[0].shadows = false;
    assert!(grey_at(&nos, &s, 4.5, 0.5) > 5.0);
    // a big lamp makes the edge of the shadow part lit: the line over the box's far top corner
    // (2, 0, 10) reaches the floor at x = 2 + 10 * 11.5 / 20 = 7.75, the hard edge
    let mut soft = o;
    soft.point_lights[0].radius = 4.0;
    soft.shadow_samples = 128;
    let edge = grey_at(&soft, &s, 7.5, 0.5);
    let lit = grey_at(&soft, &s, 12.5, 0.5);
    assert!(edge > 0.0 && edge < lit - 3.0, "edge {edge}, lit {lit}");
}

#[test]
fn exposure_multiplies_the_colour_by_two_to_the_stops_and_leaves_alpha() {
    let s = scene(false);
    let base = TraceOptions {
        suns: vec![sun([0.0, 0.0, 1.0], 0.2)],
        ..exact()
    };
    let b0 = grey_at(&base, &s, 3.5, 3.5);
    close(b0, byte(0.2), "no exposure");
    for (stops, factor) in [(1.0, 2.0), (-1.0, 0.5), (2.0, 4.0), (0.5, 2f64.sqrt())] {
        let o = TraceOptions {
            exposure: stops,
            ..base.clone()
        };
        close(
            grey_at(&o, &s, 3.5, 3.5),
            byte(0.2 * factor),
            &format!("{stops} stops"),
        );
    }
    // cut at white
    let o = TraceOptions {
        exposure: 4.0,
        ..base.clone()
    };
    assert_eq!(grey_at(&o, &s, 3.5, 3.5), 255.0);
    // a plain background is multiplied too (looking past the floor), and the alpha of a
    // transparent one is not
    let cam = Camera {
        eye: [100.0, 100.0, 200.0],
        target: [100.0, 100.0, 0.0],
        ..top_camera()
    };
    let bg = TraceOptions {
        exposure: 1.0,
        background: Background::Colour([100, 50, 10]),
        ..base.clone()
    };
    let (img, _) = render_trace(&s, &cam, &bg).unwrap();
    assert_eq!(img.pixel(5, 5)[..3], [200, 100, 20]);
    let tr = TraceOptions {
        exposure: 3.0,
        background: Background::Transparent,
        ..base
    };
    let (img, _) = render_trace(&s, &cam, &tr).unwrap();
    assert_eq!(img.pixel(5, 5), [0, 0, 0, 0]);
}

#[test]
fn bad_lights_are_refused_in_plain_words() {
    let s = scene(false);
    let refused = |o: TraceOptions, words: &[&str]| {
        let e = render_trace(&s, &top_camera(), &o).unwrap_err().to_string();
        for w in words {
            assert!(e.contains(w), "`{e}` must say `{w}`");
        }
    };
    let ok = lamp([0.0, 0.0, 10.0], 1.0);
    refused(
        TraceOptions {
            exposure: 17.0,
            ..exact()
        },
        &["exposure", "-16 to 16"],
    );
    refused(
        TraceOptions {
            exposure: f64::NAN,
            ..exact()
        },
        &["exposure"],
    );
    refused(
        TraceOptions {
            point_lights: vec![ok; 17],
            ..exact()
        },
        &["at most 16", "17"],
    );
    refused(
        TraceOptions {
            suns: vec![sun([0.0, 0.0, 1.0], 1.0); 9],
            ..exact()
        },
        &["at most 8", "9"],
    );
    refused(
        TraceOptions {
            point_lights: vec![lamp([f64::NAN, 0.0, 1.0], 1.0)],
            ..exact()
        },
        &["point light 0"],
    );
    refused(
        TraceOptions {
            point_lights: vec![ok, lamp([0.0, 0.0, 1.0], -1.0)],
            ..exact()
        },
        &["point light 1"],
    );
    refused(
        TraceOptions {
            point_lights: vec![PointLight { radius: -1.0, ..ok }],
            ..exact()
        },
        &["point light 0", "radius"],
    );
    refused(
        TraceOptions {
            point_lights: vec![PointLight {
                spot: Some(([0.0, 0.0, -1.0], 0.0)),
                ..ok
            }],
            ..exact()
        },
        &["spot 0", "cone"],
    );
    refused(
        TraceOptions {
            point_lights: vec![PointLight {
                spot: Some(([0.0; 3], 30.0)),
                ..ok
            }],
            ..exact()
        },
        &["spot 0"],
    );
    refused(
        TraceOptions {
            suns: vec![Light {
                colour: [f64::INFINITY, 0.0, 0.0],
                ..sun([0.0, 0.0, 1.0], 1.0)
            }],
            ..exact()
        },
        &["far-away light 0"],
    );
    // 16 lamps and 8 far-away lights are the limits and are accepted
    let fine = TraceOptions {
        point_lights: vec![ok; 16],
        suns: vec![sun([0.0, 0.0, 1.0], 0.1); 8],
        ..exact()
    };
    render_trace(&s, &top_camera(), &fine).unwrap();
}

#[test]
fn lamps_and_far_away_lights_cast_shadows_on_a_ground_that_only_catches_them() {
    // only the box, with a ground under it and a white background: the ground draws the
    // background times k = mean(lit) / mean(lit with nothing in the way) (the module text), where
    // lit = ambient + diffuse. With ambient 0.2 and a light that gives E on the open ground,
    // the shadow is k = 0.2 / (0.2 + E).
    let mut s = scene(true);
    s.triangles.drain(..2);
    let cam = top_camera();
    let base = TraceOptions {
        background: Background::Colour([255; 3]),
        ground: Some(Ground {
            z: 0.0,
            colour: [200; 3],
        }),
        lights: Lights {
            ambient: [0.2; 3],
            ..dark()
        },
        ..exact()
    };
    let l = unit([1.0, 0.0, 1.0]);
    let sunlit = TraceOptions {
        suns: vec![sun(l, 0.8)],
        ..base.clone()
    };
    let e = 0.8 * l[2];
    let want = 255.0 * 0.2 / (0.2 + e);
    let (img, _) = render_trace(&s, &cam, &sunlit).unwrap();
    let (x, y) = pixel(-7.5, 0.5);
    close(
        f64::from(img.pixel(x, y)[0]),
        want.round(),
        "far-away light's shadow",
    );
    let (x, y) = pixel(-14.5, 0.5);
    assert_eq!(
        img.pixel(x, y)[0],
        255,
        "the open ground shows the background"
    );
    // a lamp 30 up at (-9.5, 0.5): the floor at x = 4.5 is behind the box; its light there
    // would be E = 900 cos / r^2 with r^2 = 14^2 + 30^2 = 1096 and cos = 30 / sqrt(1096)
    let lit = TraceOptions {
        point_lights: vec![lamp([-9.5, 0.5, 30.0], 900.0)],
        ..base
    };
    let r2: f64 = 14.0 * 14.0 + 30.0 * 30.0;
    let e = 900.0 / r2 * 30.0 / r2.sqrt();
    let (img, _) = render_trace(&s, &cam, &lit).unwrap();
    let (x, y) = pixel(4.5, 0.5);
    close(
        f64::from(img.pixel(x, y)[0]),
        (255.0 * 0.2 / (0.2 + e)).round(),
        "lamp's shadow",
    );
}
