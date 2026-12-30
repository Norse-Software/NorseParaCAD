//! Framing a box clear of the navigation cube's corner (`OrbitCamera::fit_clear`): the box is
//! all in the picture, none of it under the corner, as big as the free part allows, and a box
//! the middle frame keeps away from the corner stays in the middle.

use sf_viewport::OrbitCamera;

type B = ([f64; 3], [f64; 3]);

const CORNER: (f64, f64) = (170.0, 170.0);

fn under_corner(c: &OrbitCamera, bx: B, w: f64, h: f64) -> bool {
    c.box_reaches(bx, w, h, [w - CORNER.0 + 0.5, 0.0, w, CORNER.1 - 0.5])
}

fn inside(b: [f64; 4], w: f64, h: f64) -> bool {
    b[0] >= -0.5 && b[1] >= -0.5 && b[2] <= w + 0.5 && b[3] <= h + 0.5
}

fn cameras() -> Vec<OrbitCamera> {
    let mut v = Vec::new();
    for perspective in [false, true] {
        let c = OrbitCamera {
            perspective,
            ..OrbitCamera::default()
        };
        v.push(c);
        let mut turned = c;
        turned.orbit(140.0, -60.0, 0.01);
        v.push(turned);
    }
    v
}

#[test]
fn a_box_that_would_run_under_the_cube_is_framed_beside_or_under_it() {
    // a wide, flat box in a squarish view: framed in the middle it reaches the top right corner
    let wide: B = ([0.0, 0.0, 0.0], [200.0, 200.0, 10.0]);
    for (w, h) in [(900.0, 800.0), (1400.0, 830.0), (600.0, 700.0)] {
        for cam in cameras() {
            let mut middle = cam;
            middle.fit_into(wide, (w, h), [0.0, 0.0, w, h], 1.1);
            let mut c = cam;
            c.fit_clear(wide, (w, h), 0.0, Some(CORNER), 1.1);
            let b = c.screen_box(wide, w, h).expect("in front of the eye");
            assert!(inside(b, w, h), "{w}x{h}: {b:?}");
            assert!(
                !under_corner(&c, wide, w, h),
                "{w}x{h}: {b:?} under the cube"
            );
            let m = middle.screen_box(wide, w, h).unwrap();
            if under_corner(&middle, wide, w, h) {
                // it had to move: still a good size (the smaller free part costs at most the
                // corner's share of the view)
                let size = (b[2] - b[0]).max(b[3] - b[1]);
                let was = (m[2] - m[0]).max(m[3] - m[1]);
                assert!(size > 0.5 * was, "{w}x{h}: {size} of {was}");
            } else {
                assert_eq!(c, middle, "{w}x{h}: clear already, the middle frame stays");
            }
        }
    }
}

#[test]
fn a_box_clear_of_the_corner_stays_in_the_middle_and_without_a_corner_it_is_fit_into() {
    let cube: B = ([0.0; 3], [45.0; 3]);
    let (w, h) = (1600.0, 830.0);
    for cam in cameras() {
        let mut a = cam;
        a.fit_clear(cube, (w, h), 0.0, Some(CORNER), 1.25);
        let b = a.screen_box(cube, w, h).unwrap();
        assert!(!under_corner(&a, cube, w, h), "{b:?}");
        let (cx, cy) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
        assert!(
            (cx - w / 2.0).abs() < 1.0 && (cy - h / 2.0).abs() < 1.0,
            "{b:?}"
        );
        // the margin: the box takes the free height over the margin
        assert!(((b[3] - b[1]) - h / 1.25).abs() < 2.0 || ((b[2] - b[0]) - w / 1.25).abs() < 2.0);
        let mut plain = cam;
        plain.fit_into(cube, (w, h), [0.0, 0.0, w, h], 1.25);
        let mut none = cam;
        none.fit_clear(cube, (w, h), 0.0, None, 1.25);
        assert_eq!(none, plain);
    }
}

#[test]
fn a_strip_over_the_top_is_kept_free_as_well() {
    let wide: B = ([0.0, 0.0, 0.0], [200.0, 200.0, 10.0]);
    let (w, h) = (900.0, 800.0);
    for cam in cameras() {
        let mut c = cam;
        c.fit_clear(wide, (w, h), 120.0, Some(CORNER), 1.1);
        let b = c.screen_box(wide, w, h).unwrap();
        assert!(b[1] >= 119.5, "{b:?} runs under the strip");
        assert!(!under_corner(&c, wide, w, h) && inside(b, w, h), "{b:?}");
    }
}

/// Real-window run 5 (floating layout): the box is framed in the part of the picture the cards
/// at its sides and the tabs at its bottom leave free, with the margin there, not in the whole
/// picture behind them.
#[test]
fn a_box_is_framed_in_the_free_part_with_its_margin() {
    let cube: B = ([0.0; 3], [45.0; 3]);
    let (w, h) = (1600.0, 740.0);
    let free = [282.0, 0.0, 1318.0, 660.0];
    for cam in cameras() {
        let mut c = cam;
        c.fit_clear_in(cube, (w, h), free, Some(CORNER), 1.15);
        let b = c.screen_box(cube, w, h).unwrap();
        assert!(
            b[0] >= free[0] - 0.5 && b[1] >= free[1] - 0.5,
            "{b:?} not in {free:?}"
        );
        assert!(
            b[2] <= free[2] + 0.5 && b[3] <= free[3] + 0.5,
            "{b:?} not in {free:?}"
        );
        assert!(!under_corner(&c, cube, w, h), "{b:?}");
        // the margin is taken in the free part: room round the box on every side
        let (fw, fh) = (free[2] - free[0], free[3] - free[1]);
        let (bw, bh) = (b[2] - b[0], b[3] - b[1]);
        assert!(bw <= fw / 1.14 && bh <= fh / 1.14, "{b:?} fills {free:?}");
        assert!(
            bw >= fw / 1.16 - 1.0 || bh >= fh / 1.16 - 1.0,
            "{b:?} too small"
        );
        // the whole picture as the free part is `fit_clear` with no strip
        let mut whole = cam;
        whole.fit_clear_in(cube, (w, h), [0.0, 0.0, w, h], Some(CORNER), 1.15);
        let mut plain = cam;
        plain.fit_clear(cube, (w, h), 0.0, Some(CORNER), 1.15);
        assert_eq!(whole, plain);
    }
}

#[test]
fn the_screen_box_holds_every_corner() {
    let bx: B = ([-10.0, -5.0, 0.0], [10.0, 5.0, 3.0]);
    let mut cam = OrbitCamera::default();
    cam.fit(bx, 800.0 / 600.0, 1.5);
    let b = cam.screen_box(bx, 800.0, 600.0).unwrap();
    for x in [bx.0[0], bx.1[0]] {
        for y in [bx.0[1], bx.1[1]] {
            for z in [bx.0[2], bx.1[2]] {
                let (px, py, _) = cam.project([x, y, z], 800.0, 600.0).unwrap();
                assert!(px >= b[0] && px <= b[2] && py >= b[1] && py <= b[3]);
            }
        }
    }
    assert!(b[0] < b[2] && b[1] < b[3]);
}
