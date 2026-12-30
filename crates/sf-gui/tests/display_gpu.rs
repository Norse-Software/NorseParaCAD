#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The floor, shadow and reflection on the card (wave 5, agent 5.5): the bodies the Display
//! window adds to the 3D view, drawn by the software Vulkan device and read pixel by pixel.
//! Positions are worked out by hand from the light's direction and the camera. One device in the
//! whole process (two in one process can crash the software driver).

use sf_gui::displayui::{DisplayState, EXTRA_BASE, dressing};
use sf_kernel::mesh::FaceMesh;
use sf_render::display::{DisplaySettings, project};
use sf_render::{Camera, Projection};
use sf_viewport::{Body, Gpu, Prefer, Viewport};

/// A box with its six faces as meshes of four nodes, faces wound outward.
fn cuboid(id: u32, lo: [f64; 3], hi: [f64; 3], colour: [u8; 3]) -> Body {
    let c = |x: usize, y: usize, z: usize| {
        [
            if x == 0 { lo[0] } else { hi[0] },
            if y == 0 { lo[1] } else { hi[1] },
            if z == 0 { lo[2] } else { hi[2] },
        ]
    };
    let quads: [([[f64; 3]; 4], [f64; 3]); 6] = [
        (
            [c(0, 0, 1), c(1, 0, 1), c(1, 1, 1), c(0, 1, 1)],
            [0.0, 0.0, 1.0],
        ),
        (
            [c(0, 0, 0), c(0, 1, 0), c(1, 1, 0), c(1, 0, 0)],
            [0.0, 0.0, -1.0],
        ),
        (
            [c(0, 0, 0), c(1, 0, 0), c(1, 0, 1), c(0, 0, 1)],
            [0.0, -1.0, 0.0],
        ),
        (
            [c(0, 1, 0), c(0, 1, 1), c(1, 1, 1), c(1, 1, 0)],
            [0.0, 1.0, 0.0],
        ),
        (
            [c(0, 0, 0), c(0, 0, 1), c(0, 1, 1), c(0, 1, 0)],
            [-1.0, 0.0, 0.0],
        ),
        (
            [c(1, 0, 0), c(1, 1, 0), c(1, 1, 1), c(1, 0, 1)],
            [1.0, 0.0, 0.0],
        ),
    ];
    let faces = quads
        .iter()
        .map(|(q, n)| {
            Some(FaceMesh {
                deflection: 0.0,
                positions: q.iter().flatten().copied().collect(),
                normals: (0..4).flat_map(|_| *n).collect(),
                indices: vec![0, 1, 2, 0, 2, 3],
            })
        })
        .collect();
    Body {
        id,
        name: "Block".into(),
        colour,
        revision: 1,
        faces,
        edges: Vec::new(),
        surface: None,
        face_surfaces: Default::default(),
    }
}

fn px(rgba: &[u8], size: (u32, u32), col: u32, row: u32) -> [f64; 3] {
    let i = ((row * size.0 + col) * 4) as usize;
    [0, 1, 2].map(|k| f64::from(rgba[i + k]))
}

#[test]
fn the_floor_the_shadow_and_the_mirror_image_on_the_card() {
    let gpu = Gpu::request(Prefer::Software).expect("a software Vulkan device (lavapipe)");
    let mut vp = Viewport::new(
        gpu.device.clone(),
        gpu.queue.clone(),
        eframe::wgpu::TextureFormat::Rgba8Unorm,
    );
    let block = cuboid(1, [0.0; 3], [40.0, 40.0, 20.0], [200, 40, 40]);
    vp.upsert(&block);
    let white = [255, 255, 255];
    let mut state = DisplayState::default();

    // ---- the shadow: light from +X at 45 degrees; the top, 20 up, is thrown 20 towards -X
    let size = (120, 120);
    // straight down on (0, 20): 120 pixels, 80 tall, so 1.5 pixels to the millimetre
    let top = Camera {
        eye: [0.0, 20.0, 200.0],
        target: [0.0, 20.0, 0.0],
        up: [0.0, 1.0, 0.0],
        projection: Projection::Orthographic,
        ortho_height: 80.0,
        near: 1.0,
        far: 400.0,
    };
    let plain = vp.render_rgba(size, &top, white);
    let s = DisplaySettings {
        floor: true,
        shadows: true,
        shadow_strength: 0.5,
        light_azimuth_deg: 90.0,
        light_elevation_deg: 45.0,
        floor_colour: [200, 200, 200],
        ..DisplaySettings::default()
    };
    state.link.set(s);
    state.apply(0, &mut vp, &[&block], 200.0);
    let dressed = vp.render_rgba(size, &top, white);
    assert_ne!(plain, dressed, "something was drawn");
    // x = -10 is column 60 - 15 = 45 (in the shadow, which runs from x = -20 to 0); x = -30
    // is column 15 (floor only: the floor reaches 14 + ... of the block's size past the shadow);
    // y = 20 is row 60
    let shadow = px(&dressed, size, 45, 60);
    let floor = px(&dressed, size, 15, 60);
    for k in 0..3 {
        assert!(floor[k] > 100.0, "a floor: {floor:?}");
        let ratio = shadow[k] / floor[k];
        assert!(
            (ratio - 0.5).abs() < 0.04,
            "ch {k}: shadow {shadow:?}, floor {floor:?}"
        );
    }
    // the top of the block (x = 20, column 90) is the block's own red
    let on_top = px(&dressed, size, 90, 60);
    assert!(on_top[0] > on_top[1] + 60.0, "{on_top:?}");
    // on the lit side of the block, x = 50 (column 135 is outside; x = 38 is inside the block):
    // the floor beyond x = 40 + margin is the floor colour again: column 60 + 55 x 1.5 is off
    // the picture, so look at the other direction: y = 55 (row 60 - 35 x 1.5 = 7), x = -30
    let behind = px(&dressed, size, 15, 7);
    for k in 0..3 {
        assert!((behind[k] - floor[k]).abs() < 2.0, "{behind:?} {floor:?}");
    }
    // the shadow follows the light: from -X it falls on the other side
    let mut moved = s;
    moved.light_azimuth_deg = 270.0;
    state.link.set(moved);
    state.apply(0, &mut vp, &[&block], 200.0);
    let other = vp.render_rgba(size, &top, white);
    // (x = 50, column 135, is off the picture: x = 41 .. 60 is, as columns 121 .. 150; the
    // block ends at x = 40, column 120: nothing to see but the left side must now be floor)
    let left = px(&other, size, 45, 60);
    for k in 0..3 {
        assert!((left[k] - floor[k]).abs() < 2.0, "{left:?} {floor:?}");
    }

    // ---- the reflection: from the front, 30 degrees up
    let dir = [0.0, -(30f64).to_radians().cos(), (30f64).to_radians().sin()];
    let target = [20.0, 20.0, 0.0];
    let front = Camera {
        eye: [
            target[0] + dir[0] * 200.0,
            target[1] + dir[1] * 200.0,
            target[2] + dir[2] * 200.0,
        ],
        target,
        up: [0.0, 0.0, 1.0],
        projection: Projection::Orthographic,
        ortho_height: 120.0,
        near: 1.0,
        far: 600.0,
    };
    let at = |p: [f64; 3]| {
        let n = project(&front, p, 1.0).unwrap();
        (
            ((n[0] + 1.0) / 2.0 * 120.0) as u32,
            ((1.0 - n[1]) / 2.0 * 120.0) as u32,
        )
    };
    // the point (20, 0, -2) is on the mirror image's front face just under the floor
    let (col, row) = at([20.0, 0.0, -2.0]);
    let no_mirror = DisplaySettings {
        shadows: false,
        ..s
    };
    state.link.set(no_mirror);
    state.apply(0, &mut vp, &[&block], 200.0);
    let flat = vp.render_rgba(size, &front, white);
    let f = px(&flat, size, col, row);
    assert!(
        f[0] < 230.0 && (f[0] - f[1]).abs() < 3.0,
        "a grey floor there: {f:?}"
    );
    let mirror = DisplaySettings {
        reflection: 1.0,
        ..no_mirror
    };
    state.link.set(mirror);
    state.apply(0, &mut vp, &[&block], 200.0);
    let full = vp.render_rgba(size, &front, white);
    let m = px(&full, size, col, row);
    assert!(
        m[0] > m[1] + 50.0,
        "the red block shows in the floor: {m:?}"
    );
    // half a mirror is between the two, channel by channel (the floor is half see-through)
    let half = DisplaySettings {
        reflection: 0.5,
        ..no_mirror
    };
    state.link.set(half);
    state.apply(0, &mut vp, &[&block], 200.0);
    let h = px(&vp_pic(&mut vp, size, &front, white), size, col, row);
    assert!(
        h[0] > f[0].min(m[0]) - 3.0 && h[0] < f[0].max(m[0]) + 3.0,
        "{h:?} {f:?} {m:?}"
    );
    assert!(
        h[1] < f[1] - 10.0,
        "greener channel darker than the floor: {h:?} {f:?}"
    );
    // everything is gone when it is all turned off again
    state.link.set(DisplaySettings::default());
    state.apply(0, &mut vp, &[&block], 200.0);
    assert!(
        vp.body_ids().iter().all(|i| *i < EXTRA_BASE),
        "{:?}",
        vp.body_ids()
    );
    assert_eq!(vp.render_rgba(size, &top, white), plain);
}

fn vp_pic(vp: &mut Viewport, size: (u32, u32), cam: &Camera, bg: [u8; 3]) -> Vec<u8> {
    vp.render_rgba(size, cam, bg)
}

#[test]
fn nothing_is_added_when_the_eye_is_under_the_floor_or_nothing_is_asked() {
    let block = cuboid(1, [0.0; 3], [40.0, 40.0, 20.0], [200, 40, 40]);
    let s = DisplaySettings {
        floor: true,
        shadows: true,
        reflection: 0.5,
        ..DisplaySettings::default()
    };
    let above = dressing(&[&block], &s, 100.0);
    // floor, shadow and one mirror image
    assert_eq!(
        above.len(),
        3,
        "{:?}",
        above.iter().map(|b| &b.name).collect::<Vec<_>>()
    );
    assert!(above.iter().all(|b| b.id >= EXTRA_BASE));
    // under the floor it would hide the model
    assert!(dressing(&[&block], &s, -5.0).is_empty());
    assert!(dressing(&[&block], &DisplaySettings::default(), 100.0).is_empty());
    assert!(dressing(&[], &s, 100.0).is_empty());
    // the mirror image is as far under the floor as the block is over it
    let m = above
        .iter()
        .find(|b| b.name.contains("reflection"))
        .unwrap();
    let (lo, hi) = m.bounds().unwrap();
    assert!(
        (lo[2] + 20.0).abs() < 1e-9 && hi[2].abs() < 1e-9,
        "{lo:?} {hi:?}"
    );
    // its faces look the other way: the block's top (face 0, normal +Z) is under the floor with
    // its normal turned to -Z, and the winding is turned with it
    let top = m.faces[0].as_ref().unwrap();
    assert!(top.normals.chunks(3).all(|n| (n[2] + 1.0).abs() < 1e-9));
    assert_eq!(top.indices, vec![0, 2, 1, 0, 3, 2]);
    // the floor is see-through by what the mirror takes: 1 - 0.5
    let floor = above.iter().find(|b| b.name == "Floor").unwrap();
    assert!((f64::from(floor.surface.as_ref().unwrap().opacity) - 0.5).abs() < 1e-6);
}
