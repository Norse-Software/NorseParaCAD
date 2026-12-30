//! When a camera the program framed is framed again by itself (`Doc::auto_fit`,
//! `Shell::draw_view`): only while nobody has moved it, and then when the view's size changed or
//! the model grew out of the box it was framed round. A part made from the catalogue can be drawn
//! first as less than it ends as, and an agent can add to the part in the open tab; a growth under
//! the 15 per cent that `Doc::apply_scene` looks at used to run off the view.

use sf_viewport::OrbitCamera;

/// A box: the low and the high corner.
pub type Bounds = ([f64; 3], [f64; 3]);

/// A camera as the program framed it, with the view's size then and the box it was framed round.
pub type Framed = (OrbitCamera, (u32, u32), Bounds);

/// `outer` holds all of `inner` (to a thousandth of its size: the same model meshed again is not
/// a change).
pub fn holds(outer: Bounds, inner: Bounds) -> bool {
    let size = (0..3)
        .map(|k| outer.1[k] - outer.0[k])
        .fold(0.0_f64, f64::max);
    let tol = size * 1e-3;
    (0..3).all(|k| inner.0[k] >= outer.0[k] - tol && inner.1[k] <= outer.1[k] + tol)
}

/// The camera is to be framed again: it is still as the program framed it (`framed`: that
/// camera, the view's size then and the box), and the view's size or the model's box is not what
/// it was framed for any more.
pub fn again(
    framed: Option<Framed>,
    camera: &OrbitCamera,
    size: (u32, u32),
    bounds: Bounds,
) -> bool {
    framed.is_some_and(|(cam, at, b)| cam == *camera && (at != size || !holds(b, bounds)))
}

/// The box round both boxes.
pub fn union(a: Bounds, b: Bounds) -> Bounds {
    (
        [0, 1, 2].map(|k| a.0[k].min(b.0[k])),
        [0, 1, 2].map(|k| a.1[k].max(b.1[k])),
    )
}

/// The room an automatic frame leaves round the model's box (Fit leaves 1.1): a model framed
/// by itself (the first body, a body that grew much) takes seven eighths of the free height or
/// width. More would make a round part (framed by its box) small beside the cube.
pub const AUTO_MARGIN: f64 = 1.15;

/// The part of a view of `size` points that the navigation cube covers, at its top right
/// (width, height), or `None` for a view too small to have the cube.
pub fn cube_corner(size: (f64, f64)) -> Option<(f64, f64)> {
    let room = crate::viewcube::has_room(eframe::egui::Rect::from_min_size(
        eframe::egui::Pos2::ZERO,
        eframe::egui::vec2(size.0 as f32, size.1 as f32),
    ));
    let side = 2.0 * sf_nav::cube::CORNER_OFFSET;
    room.then_some((side, side))
}

/// Where the model is seen badly in a view of `size` with the cube in `corner`: not all of it
/// in the view, a part of it under the cube, or (`strict`) far from the middle or small in it.
pub fn badly_framed(
    camera: &OrbitCamera,
    bounds: Bounds,
    size: (f64, f64),
    corner: Option<(f64, f64)>,
    strict: bool,
) -> bool {
    let (w, h) = size;
    let Some(b) = camera.screen_box(bounds, w, h) else {
        return true; // a part of it behind the eye
    };
    let cut = b[0] < -1.0 || b[1] < -1.0 || b[2] > w + 1.0 || b[3] > h + 1.0;
    let under_cube =
        corner.is_some_and(|(cw, ch)| camera.box_reaches(bounds, w, h, [w - cw, 0.0, w, ch]));
    if cut || under_cube {
        return true;
    }
    if !strict {
        return false;
    }
    let (cx, cy) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
    let off = (cx - w / 2.0).abs() > 0.25 * w || (cy - h / 2.0).abs() > 0.25 * h;
    let small = (b[2] - b[0]) < 0.25 * w && (b[3] - b[1]) < 0.25 * h;
    off || small
}

/// After the model changed much (`Doc::changed_much`): frame it again? A camera the program
/// framed and nobody moved since (`untouched`), always. One the person turned, zoomed or moved
/// is left where they put it, unless the model now runs out of the view or under the cube (a
/// body that grew past the edges), and then it is framed so that all of it is seen.
pub fn after_change(
    untouched: bool,
    camera: &OrbitCamera,
    bounds: Bounds,
    size: (f64, f64),
    corner: Option<(f64, f64)>,
) -> bool {
    untouched || badly_framed(camera, bounds, size, corner, false)
}

/// While nobody moved the camera the program framed (`framed`): the shown box is not the one it
/// was framed round any more (a sketch finished in an empty part, a body made smaller) and it is
/// seen badly now (cut off, under the cube, far from the middle or small). A box that grew out of
/// the frame is `again`'s.
pub fn badly_after(
    framed: Option<Framed>,
    camera: &OrbitCamera,
    bounds: Bounds,
    size: (f64, f64),
    corner: Option<(f64, f64)>,
) -> bool {
    framed.is_some_and(|(cam, _, b)| {
        cam == *camera && b != bounds && badly_framed(camera, bounds, size, corner, true)
    })
}

/// Frame `bounds` with `camera` in a view of `size` points: under `top` points kept free over
/// the whole width (the Print tab's strip), and clear of the cube.
pub fn frame(camera: &mut OrbitCamera, bounds: Bounds, size: (f64, f64), top: f64, margin: f64) {
    camera.fit_clear(bounds, size, top, cube_corner(size), margin);
}

/// Frame `bounds` with `camera` in the `free` part of a view of `size` points (min x, min y,
/// max x, max y: what the floating layout's cards, the document tabs and the Print tab's strip
/// leave free, `Shell::view_free`), with `margin` there, and clear of the cube.
pub fn frame_in(
    camera: &mut OrbitCamera,
    bounds: Bounds,
    size: (f64, f64),
    free: [f64; 4],
    margin: f64,
) {
    camera.fit_clear_in(bounds, size, free, cube_corner(size), margin);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_holds_what_is_inside_it_and_not_what_sticks_out() {
        let b = ([-10.0, -10.0, 0.0], [10.0, 10.0, 5.0]);
        assert!(holds(b, b));
        assert!(holds(b, ([-5.0, -5.0, 1.0], [5.0, 5.0, 4.0])));
        // meshed again: a hair larger is the same box
        assert!(holds(b, ([-10.001, -10.0, 0.0], [10.0, 10.0, 5.0])));
        assert!(!holds(b, ([-10.0, -10.0, 0.0], [12.0, 10.0, 5.0])));
        assert!(!holds(b, ([-10.0, -10.0, -1.0], [10.0, 10.0, 5.0])));
    }

    #[test]
    fn only_an_untouched_camera_is_framed_again() {
        let cam = OrbitCamera::default();
        let b = ([-10.0; 3], [10.0; 3]);
        let grown = ([-10.0; 3], [14.0, 10.0, 10.0]);
        let framed = Some((cam, (800, 600), b));
        assert!(!again(framed, &cam, (800, 600), b));
        assert!(again(framed, &cam, (900, 600), b));
        assert!(again(framed, &cam, (800, 600), grown));
        let mut moved = cam;
        moved.orbit(10.0, 0.0, 0.01);
        assert!(!again(framed, &moved, (900, 600), grown));
        assert!(!again(None, &cam, (900, 600), grown));
    }

    const VIEW: (f64, f64) = (1400.0, 800.0);

    fn framed_round(b: Bounds) -> OrbitCamera {
        let mut c = OrbitCamera::default();
        frame(&mut c, b, VIEW, 0.0, AUTO_MARGIN);
        c
    }

    #[test]
    fn the_cube_has_its_corner_only_in_a_view_with_room_for_it() {
        assert_eq!(cube_corner(VIEW), Some((170.0, 170.0)));
        assert_eq!(cube_corner((399.0, 800.0)), None);
    }

    #[test]
    fn a_camera_nobody_moved_is_framed_again_after_a_big_change_and_a_moved_one_only_if_cut() {
        let small = ([0.0; 3], [45.0; 3]);
        let cam = framed_round(small);
        assert!(!badly_framed(&cam, small, VIEW, cube_corner(VIEW), true));
        // nobody moved it: always
        assert!(after_change(true, &cam, small, VIEW, cube_corner(VIEW)));
        // the person zoomed out a little: the model is all in the view, so it stays as it is
        let mut out = cam;
        out.distance *= 1.5;
        assert!(!after_change(false, &out, small, VIEW, cube_corner(VIEW)));
        // the model grew past the edges of the person's view: framed, so all of it is seen
        let grown = ([0.0; 3], [45.0, 45.0, 300.0]);
        assert!(after_change(false, &out, grown, VIEW, cube_corner(VIEW)));
        // or it runs under the cube (the person slid the view down and left)
        let mut slid = cam;
        slid.pan(-560.0, 260.0, VIEW.1);
        assert!(badly_framed(&slid, small, VIEW, cube_corner(VIEW), false));
        assert!(after_change(false, &slid, small, VIEW, cube_corner(VIEW)));
        // with no cube (a small view), the same place is fine if all of it is in the view
        let b = slid.screen_box(small, VIEW.0, VIEW.1).unwrap();
        if b[0] >= 0.0 && b[1] >= 0.0 && b[2] <= VIEW.0 && b[3] <= VIEW.1 {
            assert!(!badly_framed(&slid, small, VIEW, None, false));
        }
    }

    #[test]
    fn an_untouched_frame_round_another_box_is_framed_again_when_that_box_is_seen_badly() {
        let empty = ([-60.0; 3], [60.0; 3]);
        let cam = framed_round(empty);
        let framed = Some((cam, (1400, 800), empty));
        // a small sketch far off the middle of the empty frame: seen badly (small and off)
        let tiny = ([50.0, 50.0, 0.0], [55.0, 55.0, 0.0]);
        assert!(badly_after(framed, &cam, tiny, VIEW, cube_corner(VIEW)));
        // the same box as framed, or a camera the person moved: no
        assert!(!badly_after(framed, &cam, empty, VIEW, cube_corner(VIEW)));
        let mut moved = cam;
        moved.orbit(20.0, 0.0, 0.01);
        assert!(!badly_after(framed, &moved, tiny, VIEW, cube_corner(VIEW)));
        // a sketch well inside the frame, near its middle and not small: left as it is
        let sketch = ([-40.0, -40.0, 0.0], [45.0, 45.0, 0.0]);
        assert!(!badly_after(framed, &cam, sketch, VIEW, cube_corner(VIEW)));
    }

    #[test]
    fn an_automatic_frame_leaves_room_and_keeps_clear_of_the_cube() {
        let wide = ([0.0, 0.0, 0.0], [300.0, 300.0, 10.0]);
        let c = framed_round(wide);
        let b = c.screen_box(wide, VIEW.0, VIEW.1).unwrap();
        assert!(
            !badly_framed(&c, wide, VIEW, cube_corner(VIEW), false),
            "{b:?}"
        );
        // room round it, not a picture filled to the edges
        let (bw, bh) = (b[2] - b[0], b[3] - b[1]);
        assert!(bw <= VIEW.0 / AUTO_MARGIN + 1.0 && bh <= VIEW.1 / AUTO_MARGIN + 1.0);
    }
}
