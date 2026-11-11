#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Textured, glossy and see-through surfaces, on the software Vulkan device. The expected
//! colours are worked out here, from the way a pattern is laid on the world (a tile of the
//! given size, moved, turned), not taken from the shader: a texel's centre is placed in the
//! world by construction, and the picture must show that texel's colour there.

mod common;

use std::collections::BTreeMap;
use std::sync::Arc;

use common::*;
use sf_kernel::mesh::FaceMesh;
use sf_render::{Camera, StandardView, StandardView::*};
use sf_viewport::{Body, Projection, Surface, TextureImage};

const SIZE: (u32, u32) = (400, 300);
const RED: [u8; 3] = [255, 0, 0];
const GREEN: [u8; 3] = [0, 255, 0];
const BLUE: [u8; 3] = [0, 0, 255];
const YELLOW: [u8; 3] = [255, 255, 0];
/// Row 0 first: red green / blue yellow.
const CHECKER: [[u8; 3]; 4] = [RED, GREEN, BLUE, YELLOW];

fn checker(id: u64) -> Arc<TextureImage> {
    Arc::new(TextureImage {
        id,
        width: 2,
        height: 2,
        rgba: CHECKER
            .iter()
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
    })
}

fn textured(projection: Projection, scale: f64, rotation: f64, offset: [f64; 2]) -> Surface {
    Surface {
        texture: Some(checker(1)),
        projection,
        scale_mm: scale,
        rotation_deg: rotation,
        offset_mm: offset,
        ..Surface::default()
    }
}

/// A flat square of the given half size at height `z`, with the given normal at its corners.
fn quad(id: u32, half: f64, z: f64, normal: [f64; 3], colour: [u8; 3]) -> Body {
    let c = [[-half, -half], [half, -half], [half, half], [-half, half]];
    Body {
        id,
        name: format!("quad{id}"),
        colour,
        revision: 1,
        faces: vec![Some(FaceMesh {
            deflection: 0.0,
            positions: c.iter().flat_map(|p| [p[0], p[1], z]).collect(),
            normals: [normal; 4].concat(),
            indices: vec![0, 1, 2, 0, 2, 3],
        })],
        edges: vec![],
        surface: None,
        face_surfaces: BTreeMap::new(),
    }
}

/// One device for all the tests of this file, never torn down: making and dropping many
/// software devices at once on several threads has crashed the driver.
fn shared() -> &'static sf_viewport::Gpu {
    static GPU: std::sync::OnceLock<sf_viewport::Gpu> = std::sync::OnceLock::new();
    GPU.get_or_init(software)
}

fn cube() -> Body {
    sf_kernel::init();
    let shape = sf_kernel::box_shape(60.0, 60.0, 60.0, [0.0; 3], false).unwrap();
    Body::from_shape(0, "cube", [255, 255, 255], 1, &shape).unwrap()
}

fn render(bodies: &[Body], view: StandardView) -> (Vec<[u8; 3]>, Camera) {
    let (_, cam) = camera_for(bodies, view, false, SIZE);
    (render_with(bodies, &cam), cam)
}

fn render_with(bodies: &[Body], cam: &Camera) -> Vec<[u8; 3]> {
    let gpu = shared();
    let mut vp = viewport(gpu);
    vp.set_show_edges(false);
    vp.sync(bodies);
    gpu_picture(&mut vp, cam, SIZE)
}

fn whitened(bodies: &[Body]) -> Vec<Body> {
    bodies
        .iter()
        .map(|b| Body {
            colour: WHITE,
            surface: None,
            face_surfaces: BTreeMap::new(),
            ..b.clone()
        })
        .collect()
}

fn at(pic: &[[u8; 3]], cam: &Camera, p: [f64; 3]) -> [u8; 3] {
    let (x, y, _) = Projector::new(cam, SIZE).project(p).unwrap();
    pic[(y as u32 * SIZE.0 + x as u32) as usize]
}

fn near(a: [u8; 3], b: [u8; 3], tol: i32) -> bool {
    (0..3).all(|k| (i32::from(a[k]) - i32::from(b[k])).abs() <= tol)
}

/// What a lit texel looks like: its colour times how much light the white picture shows.
fn lit(texel: [u8; 3], white: [u8; 3]) -> [u8; 3] {
    [0, 1, 2].map(|k| (f64::from(texel[k]) * f64::from(white[k]) / 255.0).round() as u8)
}

/// The centres of the texels of the checker laid on a plane: a tile is `scale` across, the
/// pattern is turned counter-clockwise by `rot` degrees about `offset` and moved there. Each
/// centre comes with the colour the texel there has, and its place in the plane's (u, v).
fn texel_centres(scale: f64, rot: f64, offset: [f64; 2]) -> Vec<([f64; 2], [u8; 3])> {
    let (s, c) = rot.to_radians().sin_cos();
    let mut out = Vec::new();
    for j in -8i32..8 {
        for i in -8i32..8 {
            // the centre of texel (i, j) of the endless pattern, in the pattern's own frame
            let (px, py) = (
                (f64::from(i) + 0.5) * scale / 2.0,
                (f64::from(j) + 0.5) * scale / 2.0,
            );
            let uv = [offset[0] + c * px - s * py, offset[1] + s * px + c * py];
            let colour = CHECKER[(j.rem_euclid(2) * 2 + i.rem_euclid(2)) as usize];
            out.push((uv, colour));
        }
    }
    out
}

/// Check the picture at every texel centre that falls inside `[lo, hi]` in both plane
/// coordinates; `place` takes a plane point to a world point on the face seen. Returns how
/// many were checked.
fn check_pattern(
    bodies: &[Body],
    view: StandardView,
    centres: &[([f64; 2], [u8; 3])],
    lo: f64,
    hi: f64,
    place: impl Fn([f64; 2]) -> [f64; 3],
    label: &str,
) -> usize {
    let (pic, cam) = render(bodies, view);
    let (white, _) = render(&whitened(bodies), view);
    let mut n = 0;
    for (uv, texel) in centres {
        // in the face, away from its border
        let w = place(*uv);
        if uv_out(&w, lo, hi, view) {
            continue;
        }
        let want = lit(*texel, at(&white, &cam, w));
        let got = at(&pic, &cam, w);
        assert!(
            near(got, want, 9),
            "{label}: at {w:?} the picture has {got:?}, the texel there is {want:?}"
        );
        n += 1;
    }
    n
}

fn uv_out(w: &[f64; 3], lo: f64, hi: f64, view: StandardView) -> bool {
    let (a, b) = match view {
        Top => (w[0], w[1]),
        Front => (w[0], w[2]),
        _ => (w[1], w[2]),
    };
    a < lo || a > hi || b < lo || b > hi
}

#[test]
fn a_tile_has_the_size_and_place_and_turn_the_surface_gives_it() {
    // a flat quad seen from above: the plane is the world's X and Y
    let cases: [(&str, Surface, f64, f64, [f64; 2]); 5] = [
        (
            "plain",
            textured(Projection::Box, 20.0, 0.0, [0.0; 2]),
            20.0,
            0.0,
            [0.0; 2],
        ),
        (
            "smaller tile",
            textured(Projection::Box, 16.0, 0.0, [0.0; 2]),
            16.0,
            0.0,
            [0.0; 2],
        ),
        (
            "moved",
            textured(Projection::Box, 20.0, 0.0, [7.0, -3.0]),
            20.0,
            0.0,
            [7.0, -3.0],
        ),
        (
            "turned 30",
            textured(Projection::Box, 20.0, 30.0, [0.0; 2]),
            20.0,
            30.0,
            [0.0; 2],
        ),
        (
            "turned 90 and moved",
            textured(Projection::Planar, 20.0, 90.0, [5.0, 4.0]),
            20.0,
            90.0,
            [5.0, 4.0],
        ),
    ];
    for (label, surface, scale, rot, offset) in cases {
        let mut body = quad(0, 40.0, 0.0, [0.0, 0.0, 1.0], WHITE);
        body.surface = Some(surface);
        // the quad is 80 across; stay 6 inside it. The tile of the smaller size is still
        // 20 or more texels' worth of pixels wide, so no texel is mixed with its neighbour.
        let centres = texel_centres(scale, rot, offset);
        let n = check_pattern(
            &[body],
            Top,
            &centres,
            -34.0,
            34.0,
            |uv| [uv[0], uv[1], 0.0],
            label,
        );
        assert!(n >= 20, "{label}: only {n} texels checked");
    }
}

#[test]
fn the_pattern_differs_between_settings_so_the_check_above_means_something() {
    // the same quad with two different offsets gives different pictures
    let mk = |off: [f64; 2]| {
        let mut b = quad(0, 40.0, 0.0, [0.0, 0.0, 1.0], WHITE);
        b.surface = Some(textured(Projection::Planar, 20.0, 0.0, off));
        render(&[b], Top).0
    };
    assert_ne!(mk([0.0, 0.0]), mk([10.0, 0.0]));
    assert_ne!(mk([0.0, 0.0]), mk([0.0, 10.0]));
}

#[test]
fn on_a_box_every_face_has_the_same_tile_size() {
    let mut body = cube();
    body.surface = Some(textured(Projection::Box, 20.0, 0.0, [0.0; 2]));
    let bodies = [body];
    // top: (x, y); front (seen from -Y): (x, z); right (seen from +X): (y, z)
    let top = check_pattern(
        &bodies,
        Top,
        &texel_centres(20.0, 0.0, [0.0; 2]),
        4.0,
        56.0,
        |uv| [uv[0], uv[1], 60.0],
        "top",
    );
    let front = check_pattern(
        &bodies,
        Front,
        &texel_centres(20.0, 0.0, [0.0; 2]),
        4.0,
        56.0,
        |uv| [uv[0], 0.0, uv[1]],
        "front",
    );
    let right = check_pattern(
        &bodies,
        Right,
        &texel_centres(20.0, 0.0, [0.0; 2]),
        4.0,
        56.0,
        |uv| [60.0, uv[0], uv[1]],
        "right",
    );
    assert!(
        top >= 20 && front >= 20 && right >= 20,
        "{top} {front} {right}"
    );
}

#[test]
fn planar_projection_runs_straight_down_through_a_wall() {
    // seen from the front, the wall's colour depends on x only: up the wall the pattern is
    // the same as at the foot
    let mut body = cube();
    body.surface = Some(textured(Projection::Planar, 20.0, 0.0, [0.0; 2]));
    let (pic, cam) = render(&[body], Front);
    for x in [5.0, 15.0, 25.0, 35.0, 45.0, 55.0] {
        let low = at(&pic, &cam, [x, 0.0, 10.0]);
        let high = at(&pic, &cam, [x, 0.0, 50.0]);
        assert!(near(low, high, 4), "x {x}: {low:?} against {high:?}");
    }
    // and across the wall it does change
    assert!(!near(
        at(&pic, &cam, [5.0, 0.0, 30.0]),
        at(&pic, &cam, [15.0, 0.0, 30.0]),
        30
    ));
}

#[test]
fn a_cylinder_wraps_the_pattern_round_its_axis() {
    sf_kernel::init();
    // two radii: the length along the circle is the arc, which depends on the radius
    for r in [20.0, 12.0] {
        let shape = sf_kernel::cylinder(r, 40.0, [0.0; 3], [0.0, 0.0, 1.0]).unwrap();
        let mut body = Body::from_shape(0, "can", WHITE, 1, &shape).unwrap();
        let scale = 20.0;
        body.surface = Some(textured(Projection::Cylindrical, scale, 0.0, [0.0; 2]));
        let bodies = [body];
        let (pic, cam) = render(&bodies, Front);
        let (white, _) = render(&whitened(&bodies), Front);
        let mut n = 0;
        // along the circle the pattern runs by arc length from the X axis; the front of the
        // can is at -90 degrees
        for i in -5i32..=-2 {
            for j in 0..4i32 {
                let u = (f64::from(i) + 0.5) * scale / 2.0;
                let v = (f64::from(j) + 0.5) * scale / 2.0;
                let angle = u / r;
                let w = [r * angle.cos(), r * angle.sin(), v];
                // the half of the can facing the front, and not edge-on
                if w[1] >= -r * 0.5 {
                    continue;
                }
                let texel = CHECKER[(j.rem_euclid(2) * 2 + i.rem_euclid(2)) as usize];
                let want = lit(texel, at(&white, &cam, w));
                let got = at(&pic, &cam, w);
                assert!(
                    near(got, want, 9),
                    "r {r}, {w:?}: the picture has {got:?}, the texel there is {want:?}"
                );
                n += 1;
            }
        }
        assert!(n >= 8, "r {r}: only {n} points checked");
    }
}

#[test]
fn one_face_can_look_different_from_the_rest() {
    let mut body = cube();
    body.surface = Some(textured(Projection::Box, 20.0, 0.0, [0.0; 2]));
    // the face seen from above
    let top_face = body
        .ray_face([30.0, 30.0, 100.0], [0.0, 0.0, -1.0])
        .unwrap()
        .0;
    let plain = [body.clone()];
    body.face_surfaces.insert(
        top_face,
        Surface {
            colour: Some([0, 0, 255]),
            ..Surface::default()
        },
    );
    let over = [body];
    let p = [5.0, 5.0, 60.0]; // a red texel on the plain cube
    let (a, cam) = render(&plain, Top);
    let (b, _) = render(&over, Top);
    let (white, _) = render(&whitened(&plain), Top);
    assert!(near(at(&a, &cam, p), lit(RED, at(&white, &cam, p)), 7));
    // with the override: the same blue wherever on that face
    for q in [[5.0, 5.0, 60.0], [35.0, 50.0, 60.0], [50.0, 10.0, 60.0]] {
        assert!(
            near(at(&b, &cam, q), lit(BLUE, at(&white, &cam, q)), 4),
            "{q:?}: {:?}",
            at(&b, &cam, q)
        );
    }
    // another face keeps the body's surface: the same picture as without the override
    let (fa, fcam) = render(&plain, Front);
    let (fb, _) = render(&over, Front);
    assert_eq!(fa, fb);
    let _ = fcam;
}

#[test]
fn half_opacity_over_white_is_the_half_way_colour_and_over_a_body_the_mix_of_the_two() {
    let colour = [200, 100, 40];
    let solid = quad(0, 30.0, 0.0, [0.0, 0.0, 1.0], colour);
    let mut glass = solid.clone();
    glass.surface = Some(Surface {
        opacity: 0.5,
        ..Surface::default()
    });
    let (pa, cam) = render(std::slice::from_ref(&solid), Top);
    let pb = render_with(std::slice::from_ref(&glass), &cam);
    let c = [0.0, 0.0, 0.0];
    let (s, g) = (at(&pa, &cam, c), at(&pb, &cam, c));
    let half = [0, 1, 2].map(|k| ((f64::from(s[k]) + 255.0) / 2.0).round() as u8);
    assert!(near(g, half, 2), "{g:?} against {half:?}");
    assert_ne!(s, g);

    // in front of a green body that the lower id draws first: the mix of the two lit colours
    let behind = quad(1, 30.0, -10.0, [0.0, 0.0, 1.0], [40, 200, 100]);
    let (pc, cam) = render(&[glass.clone(), behind.clone()], Top);
    let pa = render_with(std::slice::from_ref(&solid), &cam);
    let pd = render_with(std::slice::from_ref(&behind), &cam);
    let (t, bg) = (at(&pa, &cam, c), at(&pd, &cam, c));
    let mix = [0, 1, 2].map(|k| ((f64::from(t[k]) + f64::from(bg[k])) / 2.0).round() as u8);
    assert!(
        near(at(&pc, &cam, c), mix, 3),
        "{:?} against {mix:?}",
        at(&pc, &cam, c)
    );
    // and the same when the green one is drawn first by its number
    let mut late = glass;
    late.id = 5;
    let pe = render_with(&[late, behind], &cam);
    assert!(near(at(&pe, &cam, c), mix, 3));
}

/// The direction of the highlight for the CPU renderer's key light seen along the view: the
/// normal at which a surface faces both the light and the eye equally.
fn mirror_normal(cam: &Camera) -> [f64; 3] {
    let (r, u, f) = cam.basis();
    let norm = |v: [f64; 3]| {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        v.map(|x| x / l)
    };
    // the light comes from in front of the eye, above and to the left
    let key = norm([0, 1, 2].map(|i| -0.8 * f[i] + 0.5 * u[i] - 0.3 * r[i]));
    // half way between the way to the light and the way to the eye
    norm([0, 1, 2].map(|i| key[i] - f[i]))
}

#[test]
fn gloss_lights_up_the_place_that_mirrors_the_light_into_the_eye() {
    let (_, cam) = camera_for(
        &[quad(0, 20.0, 0.0, [0.0, 0.0, 1.0], WHITE)],
        Top,
        false,
        SIZE,
    );
    let h = mirror_normal(&cam);
    let dark = [20, 10, 5];
    let mk = |normal: [f64; 3], gloss: f32, metallic: f32| {
        let mut b = quad(0, 20.0, 0.0, normal, dark);
        b.surface = Some(Surface {
            gloss,
            metallic,
            ..Surface::default()
        });
        at(&render(&[b], Top).0, &cam, [0.0, 0.0, 0.0])
    };
    let matt = mk(h, 0.0, 0.0);
    assert!(near(matt, [18, 9, 5], 8) || matt[0] > 10, "{matt:?}");
    // at the mirror normal a gloss of one half adds half of white to every channel
    let glossy = mk(h, 0.5, 0.0);
    for k in 0..3 {
        let add = f64::from(glossy[k]) - f64::from(matt[k]);
        assert!(
            (add - 127.5).abs() <= 3.0,
            "channel {k}: {matt:?} -> {glossy:?}"
        );
    }
    // a metal's highlight has the colour of the metal: a half of the base colour is added
    let metal = mk(h, 0.5, 1.0);
    for k in 0..3 {
        let add = f64::from(metal[k]) - f64::from(matt[k]);
        let want = f64::from(dark[k]) * 0.5;
        assert!(
            (add - want).abs() <= 2.0,
            "channel {k}: {matt:?} -> {metal:?}"
        );
    }
    // a surface that faces the eye is not at the mirror normal: a few levels only
    let facing = mk([0.0, 0.0, 1.0], 0.5, 0.0);
    let facing_matt = mk([0.0, 0.0, 1.0], 0.0, 0.0);
    for k in 0..3 {
        let add = i32::from(facing[k]) - i32::from(facing_matt[k]);
        assert!(
            (0..=12).contains(&add),
            "channel {k}: {facing_matt:?} -> {facing:?}"
        );
    }
    // a higher gloss gives a stronger highlight at the mirror normal
    let sharp = mk(h, 1.0, 0.0);
    assert!(sharp[0] > glossy[0]);
}

#[test]
fn a_body_with_no_surface_looks_as_it_always_did() {
    let gpu = shared();
    let bodies = solids().remove(0).1;
    let mut vp = viewport(gpu);
    vp.sync(&bodies);
    let (_, cam) = camera_for(&bodies, Iso, true, SIZE);
    let before = gpu_picture(&mut vp, &cam, SIZE);
    assert!(before.iter().any(|p| *p != WHITE));

    // the plain surface is the body's colour, matt and solid: the very same picture
    let mut plain = bodies.clone();
    plain[0].surface = Some(Surface::default());
    let mut vp2 = viewport(gpu);
    vp2.sync(&plain);
    assert_eq!(gpu_picture(&mut vp2, &cam, SIZE), before);

    // a surface colour is a colour of the body
    let mut named = bodies.clone();
    named[0].colour = [10, 10, 10];
    named[0].surface = Some(Surface {
        colour: Some(PALETTE[0]),
        ..Surface::default()
    });
    let mut vp3 = viewport(gpu);
    vp3.sync(&named);
    assert_eq!(gpu_picture(&mut vp3, &cam, SIZE), before);
}

#[test]
fn a_changed_surface_alone_is_redrawn_without_sending_the_body_again() {
    let gpu = shared();
    let mut vp = viewport(gpu);
    vp.set_show_edges(false);
    let mut body = quad(0, 40.0, 0.0, [0.0, 0.0, 1.0], [200, 120, 60]);
    let first = vp.sync(std::slice::from_ref(&body));
    assert_eq!(first.added, vec![0]);
    let (_, cam) = camera_for(std::slice::from_ref(&body), Top, false, SIZE);
    let a = gpu_picture(&mut vp, &cam, SIZE);
    let uploads = (vp.stats.body_uploads, vp.stats.bytes_uploaded);

    body.surface = Some(textured(Projection::Planar, 20.0, 0.0, [0.0; 2]));
    let report = vp.sync(std::slice::from_ref(&body));
    assert_eq!(report.restyled, vec![0]);
    assert!(report.replaced.is_empty() && report.added.is_empty() && report.unchanged.is_empty());
    assert_eq!((vp.stats.body_uploads, vp.stats.bytes_uploaded), uploads);
    let b = gpu_picture(&mut vp, &cam, SIZE);
    assert_ne!(a, b);
    assert_eq!(vp.texture_count(), 1);
    assert_eq!(vp.stats.texture_uploads, 1);

    // the same again: nothing to do
    let report = vp.sync(std::slice::from_ref(&body));
    assert_eq!(report.unchanged, vec![0]);

    // only the offset: a different picture, and the texture is not sent again
    body.surface.as_mut().unwrap().offset_mm = [10.0, 0.0];
    assert_eq!(vp.sync(std::slice::from_ref(&body)).restyled, vec![0]);
    let c = gpu_picture(&mut vp, &cam, SIZE);
    assert_ne!(b, c);
    assert_eq!(vp.stats.texture_uploads, 1);
    assert_eq!(vp.stats.body_uploads, uploads.0);

    // back to nothing: the first picture again, and the texture is dropped
    body.surface = None;
    assert_eq!(vp.sync(std::slice::from_ref(&body)).restyled, vec![0]);
    assert_eq!(gpu_picture(&mut vp, &cam, SIZE), a);
    assert_eq!(vp.texture_count(), 0);
}

#[test]
fn a_texture_is_sent_once_however_many_bodies_use_it_and_kept_while_one_does() {
    let gpu = shared();
    let mut vp = viewport(gpu);
    let make = |id: u32| {
        let mut b = quad(id, 10.0, 0.0, [0.0, 0.0, 1.0], WHITE);
        b.surface = Some(textured(Projection::Planar, 20.0, 0.0, [0.0; 2]));
        b
    };
    vp.sync(&[make(0), make(1), make(2)]);
    assert_eq!((vp.texture_count(), vp.stats.texture_uploads), (1, 1));
    vp.sync(&[make(1), make(2)]);
    assert_eq!(vp.texture_count(), 1);
    vp.sync(&[make(2)]);
    assert_eq!(vp.texture_count(), 1);
    vp.sync(&[]);
    assert_eq!(vp.texture_count(), 0);
    // a second image is another texture
    let mut other = make(3);
    other.surface.as_mut().unwrap().texture = Some(checker(2));
    vp.sync(&[make(0), other]);
    assert_eq!((vp.texture_count(), vp.stats.texture_uploads), (2, 3));
    assert!(vp.remove(3));
    assert_eq!(vp.texture_count(), 1);
}

#[test]
fn a_texture_whose_bytes_do_not_fit_its_size_is_left_out_not_a_crash() {
    let mut b = quad(0, 30.0, 0.0, [0.0, 0.0, 1.0], [200, 100, 40]);
    b.surface = Some(Surface {
        texture: Some(Arc::new(TextureImage {
            id: 9,
            width: 4,
            height: 4,
            rgba: vec![255; 10],
        })),
        ..Surface::default()
    });
    let plain = quad(0, 30.0, 0.0, [0.0, 0.0, 1.0], [200, 100, 40]);
    let (a, _) = render(&[b], Top);
    let (c, _) = render(&[plain], Top);
    assert_eq!(a, c);
}

#[test]
fn a_big_texture_seen_from_far_away_is_smoothed_not_picked_texel_by_texel() {
    // a 64 x 64 checker of one-texel squares, 6.4 mm to the tile: a texel is 0.1 mm, about a
    // third of a pixel here, so a pixel is the average of many texels and is grey
    let mut rgba = Vec::new();
    for y in 0..64u32 {
        for x in 0..64u32 {
            let v = if (x + y) % 2 == 0 { 255 } else { 0 };
            rgba.extend_from_slice(&[v, v, v, 255]);
        }
    }
    let mut b = quad(0, 60.0, 0.0, [0.0, 0.0, 1.0], WHITE);
    b.surface = Some(Surface {
        texture: Some(Arc::new(TextureImage {
            id: 4,
            width: 64,
            height: 64,
            rgba,
        })),
        scale_mm: 6.4,
        ..Surface::default()
    });
    let bodies = [b];
    let (pic, cam) = render(&bodies, Top);
    let (white, _) = render(&whitened(&bodies), Top);
    for p in [[0.0, 0.0, 0.0], [20.3, -11.7, 0.0], [-30.1, 25.2, 0.0]] {
        let got = at(&pic, &cam, p);
        let full = at(&white, &cam, p);
        let half = full[0] / 2;
        assert!(
            (i32::from(got[0]) - i32::from(half)).abs() <= 20,
            "{p:?}: {got:?} against about {half}"
        );
    }
}

#[test]
fn a_changed_face_surface_alone_is_redrawn_without_sending_the_body_again() {
    let gpu = shared();
    let mut vp = viewport(gpu);
    vp.set_show_edges(false);
    let mut body = cube();
    body.colour = [200, 120, 60];
    vp.sync(std::slice::from_ref(&body));
    let (_, cam) = camera_for(std::slice::from_ref(&body), Top, false, SIZE);
    let a = gpu_picture(&mut vp, &cam, SIZE);
    let uploads = vp.stats.body_uploads;

    let top = body
        .ray_face([30.0, 30.0, 100.0], [0.0, 0.0, -1.0])
        .unwrap()
        .0;
    body.face_surfaces.insert(
        top,
        Surface {
            colour: Some([10, 20, 250]),
            ..Surface::default()
        },
    );
    assert_eq!(vp.sync(std::slice::from_ref(&body)).restyled, vec![0]);
    let b = gpu_picture(&mut vp, &cam, SIZE);
    assert_ne!(a, b);
    assert_eq!(vp.stats.body_uploads, uploads);

    // another face number for the same surface is another change
    body.face_surfaces.clear();
    assert_eq!(vp.sync(std::slice::from_ref(&body)).restyled, vec![0]);
    assert_eq!(gpu_picture(&mut vp, &cam, SIZE), a);
}

#[test]
fn a_texture_shows_its_own_colours_whatever_the_colour_of_the_body_and_a_surface_colour_tints_it() {
    let mut body = quad(0, 30.0, 0.0, [0.0, 0.0, 1.0], [200, 120, 60]);
    body.surface = Some(textured(Projection::Planar, 20.0, 0.0, [0.0; 2]));
    // the middle of the texel (0, 0) of the tile, which is red
    let p = [5.0, 5.0, 0.0];
    let (pic, cam) = render(std::slice::from_ref(&body), Top);
    let (white, _) = render(&whitened(std::slice::from_ref(&body)), Top);
    assert!(near(at(&pic, &cam, p), lit(RED, at(&white, &cam, p)), 7));
    // a tint of half red keeps the red texel's red channel at half and the texel at (1, 0)
    // green stays green only as far as the tint has green: none
    body.surface.as_mut().unwrap().colour = Some([128, 0, 0]);
    let pic = render_with(std::slice::from_ref(&body), &cam);
    let tinted = lit([128, 0, 0], at(&white, &cam, p));
    assert!(near(at(&pic, &cam, p), tinted, 7));
    let green_texel = [15.0, 5.0, 0.0];
    assert!(near(at(&pic, &cam, green_texel), [0, 0, 0], 4));
}

#[test]
fn the_end_of_a_cylinder_is_laid_flat_when_the_pattern_goes_round() {
    sf_kernel::init();
    let shape = sf_kernel::cylinder(20.0, 40.0, [0.0; 3], [0.0, 0.0, 1.0]).unwrap();
    let mut body = Body::from_shape(0, "can", WHITE, 1, &shape).unwrap();
    body.surface = Some(textured(Projection::Cylindrical, 20.0, 0.0, [0.0; 2]));
    let (pic, cam) = render(std::slice::from_ref(&body), Top);
    let (white, _) = render(&whitened(std::slice::from_ref(&body)), Top);
    // the lid at z = 40 has the flat pattern of (x, y): a texel is 10 across
    for p in [
        [5.0, 5.0, 40.0],
        [-5.0, 5.0, 40.0],
        [5.0, -5.0, 40.0],
        [-5.0, -5.0, 40.0],
    ] {
        let got = at(&pic, &cam, p);
        let flat = |x: f64, y: f64| {
            let col = ((x / 10.0).floor() as i32).rem_euclid(2);
            let row = ((y / 10.0).floor() as i32).rem_euclid(2);
            CHECKER[(row * 2 + col) as usize]
        };
        let expected = lit(flat(p[0], p[1]), at(&white, &cam, p));
        assert!(
            near(got, expected, 7),
            "{p:?}: {got:?} against {expected:?}"
        );
    }
}

/// A flat square at height 0 cut into `n` by `n` cells of uneven size, so that its triangles and
/// those of a plain two-triangle square over the same place cross each other everywhere.
fn uneven_grid(id: u32, half: f64, n: usize, colour: [u8; 3]) -> Body {
    let at = |i: usize| -half + 2.0 * half * (i as f64 / n as f64).powf(1.37);
    let mut positions = Vec::new();
    for j in 0..=n {
        for i in 0..=n {
            positions.extend([at(i), at(j), 0.0]);
        }
    }
    let mut indices = Vec::new();
    let v = |i: usize, j: usize| (j * (n + 1) + i) as u32;
    for j in 0..n {
        for i in 0..n {
            indices.extend([v(i, j), v(i + 1, j), v(i + 1, j + 1)]);
            indices.extend([v(i, j), v(i + 1, j + 1), v(i, j + 1)]);
        }
    }
    let count = (n + 1) * (n + 1);
    Body {
        id,
        name: format!("grid{id}"),
        colour,
        revision: 1,
        faces: vec![Some(FaceMesh {
            deflection: 0.0,
            positions,
            normals: [[0.0, 0.0, 1.0]; 1].repeat(count).concat(),
            indices,
        })],
        edges: vec![],
        surface: None,
        face_surfaces: BTreeMap::new(),
    }
}

#[test]
fn a_see_through_face_lying_on_a_solid_face_shows_one_steady_mix_without_speckle() {
    // the parting face of a split mould: the see-through half lies exactly on the solid half,
    // with other triangles. The see-through face must be drawn over the solid one everywhere
    // (the same mix in every pixel), not only where its depth happens to come out a little less.
    let half = 30.0;
    let solid = uneven_grid(0, half, 23, [40, 200, 100]);
    let mut glass = quad(1, half, 0.0, [0.0, 0.0, 1.0], [200, 100, 40]);
    // the other diagonal from the grid's
    glass.faces[0].as_mut().unwrap().indices = vec![0, 1, 3, 1, 2, 3];
    let opaque_glass = glass.clone();
    glass.surface = Some(Surface {
        opacity: 0.5,
        ..Surface::default()
    });
    let both = [solid.clone(), glass];
    for (view, perspective) in [(Iso, false), (Iso, true), (Right, true), (Front, false)] {
        // (a view along the face sees no face: tip the side views a little)
        let (mut orbit, _) = camera_for(&both, view, perspective, SIZE);
        if matches!(view, Right | Front) {
            orbit.orbit(0.0, 1.0, 0.5);
        }
        let bounds = sf_viewport::bounds_of(&both).unwrap();
        orbit.fit(bounds, f64::from(SIZE.0) / f64::from(SIZE.1), 1.1);
        let cam = orbit.camera_for(Some(bounds));
        let pic = render_with(&both, &cam);
        let t = at(
            &render_with(std::slice::from_ref(&opaque_glass), &cam),
            &cam,
            [0.0; 3],
        );
        let bg = at(
            &render_with(std::slice::from_ref(&solid), &cam),
            &cam,
            [0.0; 3],
        );
        let mix = [0, 1, 2].map(|k| ((f64::from(t[k]) + f64::from(bg[k])) / 2.0).round() as u8);
        // every pixel well inside the square
        let p = Projector::new(&cam, SIZE);
        let (mut off, mut seen, mut worst) = (0usize, 0usize, [0u8; 3]);
        let steps = 120;
        for j in 0..=steps {
            for i in 0..=steps {
                let w = |k: usize| -0.8 * half + 1.6 * half * k as f64 / steps as f64;
                let Some((x, y, _)) = p.project([w(i), w(j), 0.0]) else {
                    continue;
                };
                if x < 0.0 || y < 0.0 || x >= f64::from(SIZE.0) || y >= f64::from(SIZE.1) {
                    continue;
                }
                let got = pic[(y as u32 * SIZE.0 + x as u32) as usize];
                seen += 1;
                if !near(got, mix, 3) {
                    off += 1;
                    worst = got;
                }
            }
        }
        assert!(
            seen > 5000,
            "{view:?}: only {seen} pixels of the square seen"
        );
        assert_eq!(
            off, 0,
            "{view:?} perspective {perspective}: {off} of {seen} pixels are not the mix {mix:?} \
             (one is {worst:?}; the solid alone is {bg:?})"
        );
    }
}
