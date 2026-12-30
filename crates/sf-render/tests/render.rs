#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The renderer checked by looking at its pixels: how much a known shape covers,
//! which way the axes run in each view, what hides what, and that the same scene
//! always gives the same bytes.

use sf_render::{
    Camera, Image, Label, MAX_SIDE, Marker, Options, Polyline, Projection, Scene, StandardView,
    Triangle, encode_png, fit_camera, render, standard_direction,
};

const WHITE: [u8; 3] = [255, 255, 255];

fn flat(w: u32, h: u32) -> Options {
    Options {
        width: w,
        height: h,
        background: WHITE,
        gradient: false,
        background_bottom: None,
        supersample: 1,
        label_scale: 1,
    }
}

fn quad(corners: [[f64; 3]; 4], normal: [f64; 3], colour: [u8; 3]) -> Vec<Triangle> {
    let t = |a: usize, b: usize, c: usize| Triangle {
        p: [corners[a], corners[b], corners[c]],
        n: [normal; 3],
        colour,
    };
    vec![t(0, 1, 2), t(0, 2, 3)]
}

/// An axis-aligned square in the plane z = `z`.
fn square(cx: f64, cy: f64, half: f64, z: f64, colour: [u8; 3]) -> Vec<Triangle> {
    quad(
        [
            [cx - half, cy - half, z],
            [cx + half, cy - half, z],
            [cx + half, cy + half, z],
            [cx - half, cy + half, z],
        ],
        [0.0, 0.0, 1.0],
        colour,
    )
}

/// A box with its faces wound outward.
fn cuboid(lo: [f64; 3], hi: [f64; 3], colour: [u8; 3]) -> Vec<Triangle> {
    let c =
        |x: usize, y: usize, z: usize| [[lo[0], hi[0]][x], [lo[1], hi[1]][y], [lo[2], hi[2]][z]];
    let mut t = Vec::new();
    t.extend(quad(
        [c(0, 0, 1), c(1, 0, 1), c(1, 1, 1), c(0, 1, 1)],
        [0.0, 0.0, 1.0],
        colour,
    ));
    t.extend(quad(
        [c(0, 1, 0), c(1, 1, 0), c(1, 0, 0), c(0, 0, 0)],
        [0.0, 0.0, -1.0],
        colour,
    ));
    t.extend(quad(
        [c(0, 0, 0), c(1, 0, 0), c(1, 0, 1), c(0, 0, 1)],
        [0.0, -1.0, 0.0],
        colour,
    ));
    t.extend(quad(
        [c(1, 1, 0), c(0, 1, 0), c(0, 1, 1), c(1, 1, 1)],
        [0.0, 1.0, 0.0],
        colour,
    ));
    t.extend(quad(
        [c(1, 0, 0), c(1, 1, 0), c(1, 1, 1), c(1, 0, 1)],
        [1.0, 0.0, 0.0],
        colour,
    ));
    t.extend(quad(
        [c(0, 1, 0), c(0, 0, 0), c(0, 0, 1), c(0, 1, 1)],
        [-1.0, 0.0, 0.0],
        colour,
    ));
    t
}

fn scene_of(triangles: Vec<Triangle>) -> Scene {
    Scene {
        triangles,
        ..Scene::default()
    }
}

fn camera_for(scene: &Scene, view: StandardView, w: u32, h: u32, margin: f64) -> Camera {
    let (dir, up) = standard_direction(view);
    fit_camera(
        scene.bounds().unwrap(),
        dir,
        up,
        Projection::Orthographic,
        f64::from(w) / f64::from(h),
        margin,
    )
}

fn differs(p: [u8; 3]) -> bool {
    p != WHITE
}

fn covered(img: &Image) -> usize {
    (0..img.height)
        .flat_map(|y| (0..img.width).map(move |x| (x, y)))
        .filter(|&(x, y)| differs(img.pixel(x, y)))
        .count()
}

/// The middle of the pixels that are this colour, or None.
fn centroid_of(img: &Image, want: impl Fn([u8; 3]) -> bool) -> Option<(f64, f64)> {
    let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
    for y in 0..img.height {
        for x in 0..img.width {
            if want(img.pixel(x, y)) {
                sx += f64::from(x) + 0.5;
                sy += f64::from(y) + 0.5;
                n += 1.0;
            }
        }
    }
    (n > 0.0).then(|| (sx / n, sy / n))
}

fn reddish(p: [u8; 3]) -> bool {
    p[0] > 120 && p[1] < 90 && p[2] < 90
}
fn bluish(p: [u8; 3]) -> bool {
    p[2] > 120 && p[0] < 90 && p[1] < 90
}

// ----------------------------------------------------------------- geometry

#[test]
fn a_square_covers_the_share_of_the_image_its_size_says() {
    // 10 x 10 seen from above with room all round: the picture shows 20 mm top to
    // bottom, so the square covers half the width and half the height
    let scene = scene_of(square(0.0, 0.0, 5.0, 0.0, [200, 60, 60]));
    let cam = camera_for(&scene, StandardView::Top, 100, 100, 2.0);
    let img = render(&scene, &cam, &flat(100, 100)).unwrap();
    let n = covered(&img);
    assert!((n as i64 - 2500).abs() <= 60, "{n} pixels");
    let (cx, cy) = centroid_of(&img, differs).unwrap();
    assert!(
        (cx - 50.0).abs() < 1.0 && (cy - 50.0).abs() < 1.0,
        "centred: {cx} {cy}"
    );
}

#[test]
fn a_wide_image_shows_more_to_the_sides() {
    let scene = scene_of(square(0.0, 0.0, 5.0, 0.0, [200, 60, 60]));
    let cam = camera_for(&scene, StandardView::Top, 200, 100, 2.0);
    let img = render(&scene, &cam, &flat(200, 100)).unwrap();
    // still 20 mm top to bottom, so still 50 pixels either way, in a picture twice as wide
    let n = covered(&img);
    assert!((n as i64 - 2500).abs() <= 60, "{n}");
}

#[test]
fn the_axes_run_the_way_each_standard_view_says() {
    // a red square on the +X side and a blue one on the +Y side of a grey base, at the
    // heights each view needs to tell them apart
    let mut t = square(0.0, 0.0, 12.0, 0.0, [150, 150, 150]);
    t.extend(cuboid([8.0, -2.0, 0.0], [12.0, 2.0, 4.0], [210, 30, 30])); // +X
    t.extend(cuboid([-2.0, 8.0, 0.0], [2.0, 12.0, 4.0], [30, 30, 210])); // +Y
    t.extend(cuboid([-2.0, -2.0, 6.0], [2.0, 2.0, 12.0], [30, 210, 30])); // +Z
    let scene = scene_of(t);
    let at = |view: StandardView, f: fn([u8; 3]) -> bool| {
        let cam = camera_for(&scene, view, 200, 200, 1.2);
        let img = render(&scene, &cam, &flat(200, 200)).unwrap();
        centroid_of(&img, f)
    };
    // top: X to the right, Y up the picture
    let (rx, ry) = at(StandardView::Top, reddish).unwrap();
    let (bx, by) = at(StandardView::Top, bluish).unwrap();
    assert!(
        rx > 130.0 && (ry - 100.0).abs() < 8.0,
        "top: red at {rx} {ry}"
    );
    assert!(
        by < 70.0 && (bx - 100.0).abs() < 8.0,
        "top: blue at {bx} {by}"
    );
    // front (from the -Y side): X to the right, Z up
    let (rx, _) = at(StandardView::Front, reddish).unwrap();
    assert!(rx > 130.0, "front: red at {rx}");
    // right (from the +X side): Y to the right
    let (bx, _) = at(StandardView::Right, bluish).unwrap();
    assert!(bx > 130.0, "right: blue at {bx}");
    // left (from -X): Y to the left
    let (bx, _) = at(StandardView::Left, bluish).unwrap();
    assert!(bx < 70.0, "left: blue at {bx}");
    // back (from +Y): X to the left
    let (rx, _) = at(StandardView::Back, reddish).unwrap();
    assert!(rx < 70.0, "back: red at {rx}");
    // bottom (from below): X to the right, Y down the picture. The blue box above the base
    // is hidden from underneath, so this view gets one hanging below it
    let mut under = square(0.0, 0.0, 12.0, 0.0, [150, 150, 150]);
    under.extend(cuboid([8.0, -2.0, -4.0], [12.0, 2.0, 0.0], [210, 30, 30]));
    under.extend(cuboid([-2.0, 8.0, -4.0], [2.0, 12.0, 0.0], [30, 30, 210]));
    let under = scene_of(under);
    let cam = camera_for(&under, StandardView::Bottom, 200, 200, 1.2);
    let img = render(&under, &cam, &flat(200, 200)).unwrap();
    let (rx, _) = centroid_of(&img, reddish).unwrap();
    let (_, by) = centroid_of(&img, bluish).unwrap();
    assert!(rx > 130.0, "bottom: red at {rx}");
    assert!(by > 130.0, "bottom: blue (+Y) is down the picture: {by}");
    // iso: the eye is at front right above, so +X is to the right and up is up
    let (rx, _) = at(StandardView::Iso, reddish).unwrap();
    assert!(rx > 100.0, "iso: red at {rx}");
}

#[test]
fn every_standard_view_fits_the_whole_model_in_the_picture() {
    let b = (-30.0, 50.0);
    let corners = |lo: [f64; 3], hi: [f64; 3]| -> Vec<[f64; 3]> {
        let mut v = Vec::new();
        for x in [lo[0], hi[0]] {
            for y in [lo[1], hi[1]] {
                for z in [lo[2], hi[2]] {
                    v.push([x, y, z]);
                }
            }
        }
        v
    };
    let (lo, hi) = ([b.0, b.0 / 2.0, 0.0], [b.1, b.1 / 3.0, 25.0]);
    let pts = corners(lo, hi);
    // every corner as a one-pixel marker; none may fall outside the picture
    let scene = Scene {
        markers: pts
            .iter()
            .map(|p| Marker {
                at: *p,
                colour: [255, 0, 0],
                radius: 1.0,
            })
            .collect(),
        ..Scene::default()
    };
    for view in [
        StandardView::Iso,
        StandardView::Front,
        StandardView::Back,
        StandardView::Left,
        StandardView::Right,
        StandardView::Top,
        StandardView::Bottom,
    ] {
        let (dir, up) = standard_direction(view);
        for projection in [
            Projection::Orthographic,
            Projection::Perspective { fov_deg: 35.0 },
        ] {
            let cam = fit_camera(scene.bounds().unwrap(), dir, up, projection, 1.5, 1.1);
            let img = render(&scene, &cam, &flat(300, 200)).unwrap();
            let n = (0..img.height)
                .flat_map(|y| (0..img.width).map(move |x| (x, y)))
                .filter(|&(x, y)| reddish(img.pixel(x, y)))
                .count();
            assert!(
                n >= 8,
                "{view:?} {projection:?}: only {n} corner pixels in the picture"
            );
            let on_edge = (0..img.width)
                .any(|x| differs(img.pixel(x, 0)) || differs(img.pixel(x, img.height - 1)))
                || (0..img.height)
                    .any(|y| differs(img.pixel(0, y)) || differs(img.pixel(img.width - 1, y)));
            assert!(
                !on_edge,
                "{view:?} {projection:?}: the model touches the picture's edge"
            );
        }
    }
}

#[test]
fn what_is_in_front_hides_what_is_behind_whatever_order_they_were_given() {
    let near = square(0.0, 0.0, 5.0, 5.0, [30, 200, 30]);
    let far = square(0.0, 0.0, 8.0, 0.0, [200, 30, 30]);
    let pixel_at_centre = |first: &[Triangle], second: &[Triangle]| {
        let mut t = first.to_vec();
        t.extend_from_slice(second);
        let scene = scene_of(t);
        let cam = camera_for(&scene, StandardView::Top, 100, 100, 1.5);
        render(&scene, &cam, &flat(100, 100)).unwrap().pixel(50, 50)
    };
    let a = pixel_at_centre(&near, &far);
    let b = pixel_at_centre(&far, &near);
    assert_eq!(a, b);
    assert!(a[1] > a[0], "the nearer, green one is seen: {a:?}");
}

#[test]
fn a_perspective_view_makes_far_things_smaller() {
    let size = |z: f64| {
        let scene = scene_of(square(0.0, 0.0, 5.0, z, [200, 60, 60]));
        let cam = Camera {
            eye: [0.0, 0.0, 100.0],
            target: [0.0, 0.0, 0.0],
            up: [0.0, 1.0, 0.0],
            projection: Projection::Perspective { fov_deg: 40.0 },
            ortho_height: 1.0,
            near: 1.0,
            far: 500.0,
        };
        covered(&render(&scene, &cam, &flat(200, 200)).unwrap())
    };
    let (near, far) = (size(50.0), size(-100.0));
    assert!(near as f64 > far as f64 * 2.0, "{near} against {far}");
    // the same two in an orthographic view are the same size
    let ortho = |z: f64| {
        let scene = scene_of(square(0.0, 0.0, 5.0, z, [200, 60, 60]));
        let cam = Camera {
            eye: [0.0, 0.0, 100.0],
            target: [0.0; 3],
            up: [0.0, 1.0, 0.0],
            projection: Projection::Orthographic,
            ortho_height: 40.0,
            near: 1.0,
            far: 500.0,
        };
        covered(&render(&scene, &cam, &flat(200, 200)).unwrap())
    };
    assert_eq!(ortho(50.0), ortho(-100.0));
}

// ----------------------------------------------------------------- light

#[test]
fn surfaces_facing_the_eye_are_brighter_and_both_sides_of_a_sheet_are_lit() {
    let colour_of = |normal: [f64; 3]| {
        let scene = scene_of(quad(
            [
                [-5.0, -5.0, 0.0],
                [5.0, -5.0, 0.0],
                [5.0, 5.0, 0.0],
                [-5.0, 5.0, 0.0],
            ],
            normal,
            [200, 200, 200],
        ));
        let cam = camera_for(&scene, StandardView::Top, 50, 50, 1.5);
        render(&scene, &cam, &flat(50, 50)).unwrap().pixel(25, 25)
    };
    let facing = colour_of([0.0, 0.0, 1.0]);
    let grazing = colour_of([1.0, 0.0, 0.0]);
    let tilted = colour_of(normalise([0.5, 0.0, 1.0]));
    assert!(facing[0] > grazing[0], "{facing:?} {grazing:?}");
    assert!(
        facing[0] >= tilted[0] && tilted[0] > grazing[0],
        "{facing:?} {tilted:?} {grazing:?}"
    );
    assert_eq!(
        colour_of([0.0, 0.0, -1.0]),
        facing,
        "a sheet seen from behind is lit like one seen from the front"
    );
    assert!(grazing[0] > 40, "nothing goes black: {grazing:?}");
}

fn normalise(v: [f64; 3]) -> [f64; 3] {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    [v[0] / n, v[1] / n, v[2] / n]
}

#[test]
fn a_box_seen_from_a_corner_shows_three_faces_in_three_shades() {
    let scene = scene_of(cuboid([0.0; 3], [20.0, 20.0, 20.0], [180, 180, 180]));
    let cam = camera_for(&scene, StandardView::Iso, 200, 200, 1.3);
    let img = render(&scene, &cam, &flat(200, 200)).unwrap();
    let mut shades: Vec<[u8; 3]> = Vec::new();
    for y in 0..img.height {
        for x in 0..img.width {
            let p = img.pixel(x, y);
            if differs(p) && !shades.contains(&p) {
                shades.push(p);
            }
        }
    }
    assert_eq!(shades.len(), 3, "{shades:?}");
    let top = fit_top(&scene);
    assert_eq!(top, 1, "from straight above only the top face shows");
}

fn fit_top(scene: &Scene) -> usize {
    let cam = camera_for(scene, StandardView::Top, 100, 100, 1.3);
    let img = render(scene, &cam, &flat(100, 100)).unwrap();
    let mut shades: Vec<[u8; 3]> = Vec::new();
    for y in 0..img.height {
        for x in 0..img.width {
            let p = img.pixel(x, y);
            if differs(p) && !shades.contains(&p) {
                shades.push(p);
            }
        }
    }
    shades.len()
}

// ----------------------------------------------------------------- lines, dots, numbers

#[test]
fn lines_are_hidden_behind_surfaces_and_seen_in_front_of_them() {
    let line = |z: f64| Polyline {
        points: vec![[-9.0, 0.0, z], [9.0, 0.0, z]],
        colour: [0, 0, 255],
        width: 2.0,
    };
    let make = |z_line: f64| {
        let mut scene = scene_of(square(0.0, 0.0, 5.0, 0.0, [200, 200, 200]));
        scene.lines.push(line(z_line));
        let cam = camera_for(&scene, StandardView::Top, 200, 100, 1.2);
        render(&scene, &cam, &flat(200, 100)).unwrap()
    };
    let in_front = make(3.0);
    let behind = make(-3.0);
    let blue = |img: &Image, x: u32| bluish(img.pixel(x, 50)) || bluish(img.pixel(x, 49));
    assert!(
        blue(&in_front, 100),
        "a line in front of the square is seen across it"
    );
    assert!(
        !blue(&behind, 100),
        "a line behind the square is hidden where the square is"
    );
    assert!(
        blue(&behind, 40) && blue(&behind, 160),
        "and seen where the square is not"
    );
}

#[test]
fn a_line_lying_on_a_surface_is_seen_on_it() {
    // the edges of a model lie exactly in its faces and must not be hidden by them
    let mut scene = scene_of(square(0.0, 0.0, 5.0, 0.0, [200, 200, 200]));
    scene.lines.push(Polyline {
        points: vec![[-5.0, 0.0, 0.0], [5.0, 0.0, 0.0]],
        colour: [0, 0, 255],
        width: 2.0,
    });
    let cam = camera_for(&scene, StandardView::Top, 200, 100, 1.4);
    let img = render(&scene, &cam, &flat(200, 100)).unwrap();
    // the square is 10 mm of a 14 mm picture, so it spans pixels 64 to 136 of 200
    assert!((70..130).all(|x| bluish(img.pixel(x, 50)) || bluish(img.pixel(x, 49))));
}

#[test]
fn markers_and_numbers_are_drawn_on_top() {
    let mut scene = Scene::default();
    scene.markers.push(Marker {
        at: [0.0, 0.0, 0.0],
        colour: [255, 0, 0],
        radius: 4.0,
    });
    scene.markers.push(Marker {
        at: [10.0, 10.0, 0.0],
        colour: [255, 0, 0],
        radius: 1.0,
    });
    let cam = camera_for(&scene, StandardView::Top, 100, 100, 1.5);
    let img = render(&scene, &cam, &flat(100, 100)).unwrap();
    let dots = (0..100)
        .flat_map(|y| (0..100).map(move |x| (x, y)))
        .filter(|&(x, y)| reddish(img.pixel(x, y)))
        .count();
    assert!(dots >= 45, "a disc of radius 4 plus a small one: {dots}");

    let numbers = |text: &str| {
        let mut s = Scene::default();
        s.markers.push(Marker {
            at: [0.0, 0.0, 0.0],
            colour: [255, 255, 255],
            radius: 0.5,
        });
        s.markers.push(Marker {
            at: [20.0, 20.0, 0.0],
            colour: [255, 255, 255],
            radius: 0.5,
        });
        s.labels.push(Label {
            at: [0.0, 0.0, 0.0],
            text: text.to_owned(),
            colour: [0, 0, 255],
            depth_test: false,
        });
        let cam = camera_for(&s, StandardView::Top, 100, 100, 1.5);
        render(&s, &cam, &flat(100, 100)).unwrap()
    };
    let one = numbers("1");
    let seventy_one = numbers("71");
    let count = |img: &Image| {
        (0..100)
            .flat_map(|y| (0..100).map(move |x| (x, y)))
            .filter(|&(x, y)| bluish(img.pixel(x, y)))
            .count()
    };
    assert!(count(&one) > 5);
    assert!(
        count(&seventy_one) > count(&one),
        "two digits take more than one"
    );
    // each digit is its own picture
    let digits: Vec<Vec<u8>> = "0123456789"
        .chars()
        .map(|c| numbers(&c.to_string()).rgb)
        .collect();
    for i in 0..10 {
        for j in i + 1..10 {
            assert_ne!(digits[i], digits[j], "{i} and {j} look the same");
        }
    }
    // text with nothing the font has draws nothing
    assert_eq!(count(&numbers("xyz")), 0);
}

// ----------------------------------------------------------------- the picture itself

#[test]
fn smoothing_gives_edges_in_between_shades_and_turning_it_off_does_not() {
    let t = vec![Triangle {
        p: [[-8.0, -8.0, 0.0], [8.0, -6.0, 0.0], [-2.0, 9.0, 0.0]],
        n: [[0.0, 0.0, 1.0]; 3],
        colour: [20, 20, 20],
    }];
    let scene = scene_of(t);
    let cam = camera_for(&scene, StandardView::Top, 80, 80, 1.3);
    let shades = |ss: u32| {
        let img = render(
            &scene,
            &cam,
            &Options {
                supersample: ss,
                ..flat(80, 80)
            },
        )
        .unwrap();
        let mut set: Vec<[u8; 3]> = Vec::new();
        for y in 0..80 {
            for x in 0..80 {
                let p = img.pixel(x, y);
                if !set.contains(&p) {
                    set.push(p);
                }
            }
        }
        set.len()
    };
    assert_eq!(shades(1), 2, "background and fill, nothing between");
    assert!(shades(2) > 4, "edges take shades in between");
}

#[test]
fn the_same_scene_always_gives_the_same_bytes_and_a_valid_png() {
    let mut scene = scene_of(cuboid([0.0; 3], [20.0, 10.0, 5.0], [150, 170, 200]));
    scene.lines.push(Polyline {
        points: vec![[0.0, 0.0, 5.0], [20.0, 10.0, 5.0]],
        colour: [10, 10, 10],
        width: 1.0,
    });
    scene.labels.push(Label {
        at: [0.0, 0.0, 5.0],
        text: "42".to_owned(),
        colour: [200, 0, 0],
        depth_test: false,
    });
    let cam = camera_for(&scene, StandardView::Iso, 160, 120, 1.2);
    let opts = Options {
        width: 160,
        height: 120,
        ..Options::default()
    };
    let a = render(&scene, &cam, &opts).unwrap();
    let b = render(&scene, &cam, &opts).unwrap();
    assert_eq!(a, b);
    let bytes = encode_png(&a).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    let decoder = png::Decoder::new(std::io::Cursor::new(&bytes));
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!((info.width, info.height), (160, 120));
    assert_eq!(
        &buf[..info.buffer_size()],
        &a.rgb[..],
        "the PNG holds exactly the pixels"
    );
}

#[test]
fn the_background_gradient_darkens_downwards_and_flat_stays_flat() {
    let scene = Scene::default();
    let cam = Camera {
        eye: [0.0, 0.0, 10.0],
        target: [0.0; 3],
        up: [0.0, 1.0, 0.0],
        projection: Projection::Orthographic,
        ortho_height: 10.0,
        near: 1.0,
        far: 20.0,
    };
    let g = render(
        &scene,
        &cam,
        &Options {
            width: 20,
            height: 40,
            gradient: true,
            ..Options::default()
        },
    )
    .unwrap();
    assert!(g.pixel(5, 0)[0] > g.pixel(5, 39)[0]);
    let f = render(&scene, &cam, &flat(20, 40)).unwrap();
    assert_eq!(f.pixel(5, 0), f.pixel(5, 39));
}

#[test]
fn the_background_can_run_from_a_top_colour_to_a_bottom_one() {
    let scene = Scene::default();
    let cam = Camera {
        eye: [0.0, 0.0, 10.0],
        target: [0.0; 3],
        up: [0.0, 1.0, 0.0],
        projection: Projection::Orthographic,
        ortho_height: 10.0,
        near: 1.0,
        far: 20.0,
    };
    let opts = Options {
        width: 20,
        height: 41,
        background: [200, 100, 0],
        background_bottom: Some([0, 100, 200]),
        supersample: 1,
        ..Options::default()
    };
    let g = render(&scene, &cam, &opts).unwrap();
    assert_eq!(g.pixel(5, 0), [200, 100, 0]);
    assert_eq!(g.pixel(5, 40), [0, 100, 200]);
    assert_eq!(g.pixel(5, 20), [100, 100, 100]);
    let f = render(
        &scene,
        &cam,
        &Options {
            gradient: false,
            ..opts
        },
    )
    .unwrap();
    assert_eq!(f.pixel(5, 40), [200, 100, 0]);
}

#[test]
fn impossible_sizes_are_refused() {
    let scene = scene_of(square(0.0, 0.0, 1.0, 0.0, [1, 2, 3]));
    let cam = camera_for(&scene, StandardView::Top, 10, 10, 1.5);
    for (w, h, ss) in [
        (0, 10, 1),
        (10, 0, 1),
        (MAX_SIDE + 1, 10, 1),
        (10, MAX_SIDE + 1, 1),
        (10, 10, 0),
        (10, 10, 5),
        (MAX_SIDE, MAX_SIDE, 4),
    ] {
        let e = render(
            &scene,
            &cam,
            &Options {
                width: w,
                height: h,
                supersample: ss,
                ..Options::default()
            },
        );
        assert!(e.is_err(), "{w} x {h} at {ss}");
    }
    assert!(
        render(
            &scene,
            &cam,
            &Options {
                width: MAX_SIDE,
                height: 8,
                supersample: 2,
                ..Options::default()
            }
        )
        .is_ok()
    );
}

#[test]
fn an_empty_scene_has_no_bounds_and_markers_count() {
    assert!(Scene::default().bounds().is_none());
    let s = Scene {
        markers: vec![Marker {
            at: [1.0, 2.0, 3.0],
            colour: [0; 3],
            radius: 1.0,
        }],
        ..Scene::default()
    };
    assert_eq!(s.bounds(), Some(([1.0, 2.0, 3.0], [1.0, 2.0, 3.0])));
}

#[test]
fn the_field_of_view_is_the_angle_from_top_to_bottom_of_the_picture() {
    // at 100 mm a 40 degree view shows 2 * 100 * tan(20) = 72.8 mm top to bottom, so a
    // 10 mm square covers (10 / 72.8)^2 of a square picture
    let scene = scene_of(square(0.0, 0.0, 5.0, 0.0, [200, 60, 60]));
    let cam = Camera {
        eye: [0.0, 0.0, 100.0],
        target: [0.0; 3],
        up: [0.0, 1.0, 0.0],
        projection: Projection::Perspective { fov_deg: 40.0 },
        ortho_height: 1.0,
        near: 1.0,
        far: 500.0,
    };
    // a big picture, so that counting whole pixels along the edges costs under 1 per cent
    let n = covered(&render(&scene, &cam, &flat(1600, 1600)).unwrap()) as f64;
    let height = 2.0 * 100.0 * 20.0_f64.to_radians().tan();
    let want = (10.0 / height).powi(2) * 1600.0 * 1600.0;
    assert!(
        (n - want).abs() / want < 0.01,
        "{n} pixels, {want} expected"
    );
}

#[test]
fn a_wide_line_on_a_slightly_sloping_surface_is_seen_across_its_whole_width() {
    // the surface falls away by 3 degrees from side to side, so the edges of a wide line
    // lie a hair behind or in front of the surface they are drawn on
    let slope = 0.05;
    let mut scene = scene_of(quad(
        [
            [-5.0, -5.0, -5.0 * slope],
            [5.0, -5.0, 5.0 * slope],
            [5.0, 5.0, 5.0 * slope],
            [-5.0, 5.0, -5.0 * slope],
        ],
        [-slope, 0.0, 1.0],
        [200, 200, 200],
    ));
    scene.lines.push(Polyline {
        points: vec![[0.0, -4.0, 0.0], [0.0, 4.0, 0.0]],
        colour: [0, 0, 255],
        width: 4.0,
    });
    let cam = camera_for(&scene, StandardView::Top, 200, 200, 1.4);
    let img = render(&scene, &cam, &flat(200, 200)).unwrap();
    for y in 70..130 {
        assert!(
            (98..102).all(|x| bluish(img.pixel(x, y))),
            "row {y}: {:?}",
            (96..104).map(|x| img.pixel(x, y)).collect::<Vec<_>>()
        );
    }
}

#[test]
fn line_width_is_in_pixels() {
    let width_of = |w: f64| {
        let mut scene = Scene::default();
        scene.lines.push(Polyline {
            points: vec![[-5.0, 0.0, 0.0], [5.0, 0.0, 0.0]],
            colour: [0, 0, 255],
            width: w,
        });
        scene.markers.push(Marker {
            at: [0.0, 6.0, 0.0],
            colour: [255, 255, 255],
            radius: 0.1,
        });
        scene.markers.push(Marker {
            at: [0.0, -6.0, 0.0],
            colour: [255, 255, 255],
            radius: 0.1,
        });
        let cam = camera_for(&scene, StandardView::Top, 200, 200, 1.2);
        let img = render(&scene, &cam, &flat(200, 200)).unwrap();
        (0..200).filter(|&y| bluish(img.pixel(100, y))).count()
    };
    let (thin, thick) = (width_of(1.0), width_of(5.0));
    assert!((1..=2).contains(&thin), "{thin}");
    assert!((5..=6).contains(&thick), "{thick}");
}

#[test]
fn something_behind_the_eye_is_left_out_not_drawn_wrongly() {
    let eye = Camera {
        eye: [0.0, 0.0, 10.0],
        target: [0.0, 0.0, 0.0],
        up: [0.0, 1.0, 0.0],
        projection: Projection::Perspective { fov_deg: 40.0 },
        ortho_height: 1.0,
        near: 1.0,
        far: 200.0,
    };
    let tri = |c: [f64; 3]| Triangle {
        p: [[-1000.0, -1000.0, 0.0], [1000.0, -1000.0, 0.0], c],
        n: [[0.0, 0.0, 1.0]; 3],
        colour: [200, 60, 60],
    };
    // one corner is 10 mm behind the eye, on its axis. Wrongly projected it would land
    // in the middle of the picture and the triangle would fan out from there
    let behind = render(
        &scene_of(vec![tri([0.0, 0.0, 20.0])]),
        &eye,
        &flat(100, 100),
    )
    .unwrap();
    assert_eq!(
        covered(&behind),
        0,
        "a triangle with a corner behind the eye is not drawn"
    );
    let ahead = render(&scene_of(vec![tri([0.0, 0.0, 5.0])]), &eye, &flat(100, 100)).unwrap();
    assert!(
        covered(&ahead) > 0,
        "the same with the corner in front of it is"
    );
}

#[test]
fn a_number_is_set_on_a_light_patch_and_digits_are_spaced() {
    let label = |text: &str| {
        let mut s = Scene::default();
        s.markers.push(Marker {
            at: [0.0, 0.0, 0.0],
            colour: [0, 0, 0],
            radius: 0.5,
        });
        s.markers.push(Marker {
            at: [30.0, 30.0, 0.0],
            colour: [0, 0, 0],
            radius: 0.5,
        });
        s.labels.push(Label {
            at: [0.0, 0.0, 0.0],
            text: text.to_owned(),
            colour: [0, 0, 255],
            depth_test: false,
        });
        let cam = camera_for(&s, StandardView::Top, 120, 120, 1.5);
        render(
            &s,
            &cam,
            &Options {
                background: [0, 0, 0],
                ..flat(120, 120)
            },
        )
        .unwrap()
    };
    let img = label("11");
    let light = (0..120)
        .flat_map(|y| (0..120).map(move |x| (x, y)))
        .filter(|&(x, y)| img.pixel(x, y) == [246, 246, 246])
        .count();
    assert!(light > 30, "a light patch behind the digits: {light}");
    // the width of what is written: 3 pixels for a 1, and 3 + gap + 3 for two
    let span = |img: &Image| {
        let xs: Vec<u32> = (0..120)
            .flat_map(|y| (0..120).map(move |x| (x, y)))
            .filter(|&(x, y)| bluish(img.pixel(x, y)))
            .map(|(x, _)| x)
            .collect();
        (
            xs.iter().min().copied().unwrap(),
            xs.iter().max().copied().unwrap(),
        )
    };
    let (a, b) = span(&label("1"));
    assert_eq!(b - a + 1, 3);
    let (a, b) = span(&label("11"));
    assert_eq!(b - a + 1, 7, "3 + 1 + 3");
}

#[test]
fn edge_pixels_are_the_rounded_average_of_what_they_cover() {
    // a square whose right edge cuts the pixel column 50 in half: two of its four samples
    for base in [
        [200, 60, 60],
        [100, 100, 100],
        [202, 64, 62],
        [90, 40, 20],
        [180, 180, 12],
    ] {
        let scene = scene_of(square(-25.0, 0.0, 25.5 + 0.0, 0.0, base));
        // 1 pixel to the millimetre: 100 wide, the square spans pixels 0..51
        let cam = Camera {
            eye: [0.0, 0.0, 10.0],
            target: [0.0; 3],
            up: [0.0, 1.0, 0.0],
            projection: Projection::Orthographic,
            ortho_height: 100.0,
            near: 1.0,
            far: 20.0,
        };
        let img = render(
            &scene,
            &cam,
            &Options {
                supersample: 2,
                ..flat(100, 100)
            },
        )
        .unwrap();
        let (inside, edge) = (img.pixel(25, 50), img.pixel(50, 50));
        assert_ne!(inside, WHITE);
        for k in 0..3 {
            let want = ((2 * u32::from(inside[k]) + 2 * 255 + 2) / 4) as u8;
            assert_eq!(
                edge[k], want,
                "{base:?} channel {k}: inside {inside:?} edge {edge:?}"
            );
        }
    }
}

#[test]
fn a_number_can_be_left_out_when_something_is_in_front_of_what_it_names() {
    // a big square at z = 0 with a point on it, and one behind it at z = -5
    let blue = |img: &Image| {
        (0..img.height)
            .flat_map(|y| (0..img.width).map(move |x| (x, y)))
            .filter(|&(x, y)| bluish(img.pixel(x, y)))
            .count()
    };
    let draw = |z: f64, depth_test: bool| {
        let mut scene = scene_of(square(0.0, 0.0, 20.0, 0.0, [200, 200, 200]));
        scene.labels.push(Label {
            at: [0.0, 0.0, z],
            text: "8".to_owned(),
            colour: [0, 0, 255],
            depth_test,
        });
        let cam = camera_for(&scene, StandardView::Top, 100, 100, 1.5);
        render(&scene, &cam, &flat(100, 100)).unwrap()
    };
    assert!(blue(&draw(5.0, true)) > 5, "in front of the square: drawn");
    assert!(blue(&draw(0.0, true)) > 5, "on the square itself: drawn");
    assert_eq!(blue(&draw(-5.0, true)), 0, "behind it: left out");
    assert!(
        blue(&draw(-5.0, false)) > 5,
        "unless it is to be drawn on top of everything"
    );
    // a point outside the picture has nothing to be checked against, and is left out
    let mut scene = scene_of(square(0.0, 0.0, 20.0, 0.0, [200, 200, 200]));
    scene.labels.push(Label {
        at: [500.0, 0.0, 5.0],
        text: "8".to_owned(),
        colour: [0, 0, 255],
        depth_test: true,
    });
    // and so is a point just outside the edge, whose number would reach into the picture
    let edge = |depth_test: bool| {
        let mut scene = scene_of(square(0.0, 0.0, 20.0, 0.0, [200, 200, 200]));
        scene.labels.push(Label {
            at: [-31.0, 0.0, 5.0],
            text: "8".to_owned(),
            colour: [0, 0, 255],
            depth_test,
        });
        let cam = camera_for(
            &scene_of(square(0.0, 0.0, 20.0, 0.0, [1, 1, 1])),
            StandardView::Top,
            100,
            100,
            1.5,
        );
        blue(&render(&scene, &cam, &flat(100, 100)).unwrap())
    };
    assert!(
        edge(false) > 0,
        "without the check it reaches into the picture"
    );
    assert_eq!(edge(true), 0);
    let cam = camera_for(
        &scene_of(square(0.0, 0.0, 20.0, 0.0, [1, 1, 1])),
        StandardView::Top,
        100,
        100,
        1.5,
    );
    assert_eq!(blue(&render(&scene, &cam, &flat(100, 100)).unwrap()), 0);
}
