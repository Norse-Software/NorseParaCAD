#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The ground of the view: a flat colour for the pictures the tests read, a gradient from the top
//! colour to the bottom one for the window (`render_rgba_with_ground`, and `draw`, which it uses).

mod common;

use common::*;

const SIZE: (u32, u32) = (64, 96);
const TOP: [u8; 3] = [200, 40, 20];
const BOTTOM: [u8; 3] = [20, 40, 200];

fn pixel(rgba: &[u8], x: u32, y: u32) -> [u8; 3] {
    let i = ((y * SIZE.0 + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2]]
}

fn near(a: [u8; 3], b: [u8; 3], tol: i32) -> bool {
    (0..3).all(|i| (i32::from(a[i]) - i32::from(b[i])).abs() <= tol)
}

#[test]
fn the_ground_is_a_gradient_in_the_window_and_flat_in_the_test_pictures() {
    let gpu = software();
    let mut vp = viewport(&gpu);
    // no body is added: the camera only looks at the ground
    let (_, cam) = camera_for(&solids()[0].1, sf_render::StandardView::Iso, false, SIZE);
    vp.set_ground(Some((TOP, BOTTOM)));
    assert_eq!(vp.ground(), Some((TOP, BOTTOM)));
    // the pictures the tests read stay flat: the colour that was asked for, everywhere
    let flat = vp.render_rgba(SIZE, &cam, WHITE);
    for y in [0, 48, 95] {
        assert_eq!(pixel(&flat, 10, y), WHITE, "flat at row {y}");
    }
    assert_eq!(
        vp.ground(),
        Some((TOP, BOTTOM)),
        "kept for the window's next picture"
    );
    // the window's: top colour at the top, bottom colour at the bottom, between in the middle
    let g = vp.render_rgba_with_ground(SIZE, &cam, WHITE);
    assert!(near(pixel(&g, 10, 0), TOP, 6), "{:?}", pixel(&g, 10, 0));
    assert!(
        near(pixel(&g, 10, 95), BOTTOM, 6),
        "{:?}",
        pixel(&g, 10, 95)
    );
    let mid = pixel(&g, 10, 48);
    assert!(
        mid[0] < TOP[0] && mid[0] > BOTTOM[0] && mid[2] > TOP[2] && mid[2] < BOTTOM[2],
        "{mid:?}"
    );
    // the same down a column: no change across a row
    assert_eq!(pixel(&g, 3, 48), pixel(&g, 60, 48));
    // without a gradient, the same call is flat
    vp.set_ground(None);
    let f = vp.render_rgba_with_ground(SIZE, &cam, WHITE);
    assert_eq!(pixel(&f, 10, 0), WHITE);
}
