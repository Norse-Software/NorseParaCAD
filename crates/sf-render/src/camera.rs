//! Where the eye is.

use crate::scene::V3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Projection {
    /// Parallel lines stay parallel, as in a drawing.
    Orthographic,
    /// Things farther away are smaller. The angle is the vertical field of view.
    Perspective { fov_deg: f64 },
}

/// The standard views of a drawing, for a model with Z up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StandardView {
    /// From front, right and above.
    Iso,
    /// Looking at the XZ plane from the negative Y side: X to the right, Z up.
    Front,
    /// From the positive Y side.
    Back,
    /// From the negative X side.
    Left,
    /// From the positive X side: Y to the right, Z up.
    Right,
    /// Looking down: X to the right, Y up.
    Top,
    /// Looking up from below.
    Bottom,
}

fn norm(v: V3) -> V3 {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if n == 0.0 {
        [0.0, 0.0, 1.0]
    } else {
        [v[0] / n, v[1] / n, v[2] / n]
    }
}

pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// The direction from the model towards the eye, and which way is up on the screen.
pub fn standard_direction(view: StandardView) -> (V3, V3) {
    let z = [0.0, 0.0, 1.0];
    match view {
        StandardView::Iso => (norm([1.0, -1.0, 0.8]), z),
        StandardView::Front => ([0.0, -1.0, 0.0], z),
        StandardView::Back => ([0.0, 1.0, 0.0], z),
        StandardView::Left => ([-1.0, 0.0, 0.0], z),
        StandardView::Right => ([1.0, 0.0, 0.0], z),
        StandardView::Top => ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        StandardView::Bottom => ([0.0, 0.0, -1.0], [0.0, -1.0, 0.0]),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub eye: V3,
    pub target: V3,
    pub up: V3,
    pub projection: Projection,
    /// Orthographic: how much of the world, top to bottom, the image shows.
    pub ortho_height: f64,
    pub near: f64,
    pub far: f64,
}

impl Camera {
    /// Right, up and forward unit vectors of the eye.
    pub fn basis(&self) -> (V3, V3, V3) {
        let f = norm(sub(self.target, self.eye));
        let mut r = cross(f, self.up);
        if dot(r, r) < 1e-18 {
            // looking along the up vector: pick another
            r = cross(f, [0.0, 1.0, 0.0]);
        }
        let r = norm(r);
        let u = cross(r, f);
        (r, u, f)
    }
}

/// A camera that sees everything in the box, from a given side, with a margin.
pub fn fit_camera(
    bounds: (V3, V3),
    towards_eye: V3,
    up: V3,
    projection: Projection,
    aspect: f64,
    margin: f64,
) -> Camera {
    let (lo, hi) = bounds;
    let centre = [
        (lo[0] + hi[0]) / 2.0,
        (lo[1] + hi[1]) / 2.0,
        (lo[2] + hi[2]) / 2.0,
    ];
    let half = [
        (hi[0] - lo[0]) / 2.0,
        (hi[1] - lo[1]) / 2.0,
        (hi[2] - lo[2]) / 2.0,
    ];
    let radius = (half[0] * half[0] + half[1] * half[1] + half[2] * half[2])
        .sqrt()
        .max(1e-6);
    let dir = norm(towards_eye);
    let mut cam = Camera {
        eye: [0.0; 3],
        target: centre,
        up,
        projection,
        ortho_height: 1.0,
        near: 0.0,
        far: 0.0,
    };
    // the extent of the box in the camera's own right and up directions
    let probe = Camera {
        eye: [centre[0] + dir[0], centre[1] + dir[1], centre[2] + dir[2]],
        ..cam
    };
    let (r, u, _) = probe.basis();
    let mut half_w = 0.0_f64;
    let mut half_h = 0.0_f64;
    for sx in [-1.0, 1.0] {
        for sy in [-1.0, 1.0] {
            for sz in [-1.0, 1.0] {
                let c = [half[0] * sx, half[1] * sy, half[2] * sz];
                half_w = half_w.max(dot(c, r).abs());
                half_h = half_h.max(dot(c, u).abs());
            }
        }
    }
    half_w = half_w.max(1e-6);
    half_h = half_h.max(1e-6);
    match projection {
        Projection::Orthographic => {
            let height = (2.0 * half_h).max(2.0 * half_w / aspect) * margin;
            cam.ortho_height = height;
            let back = radius * 4.0 + 1.0;
            cam.eye = [
                centre[0] + dir[0] * back,
                centre[1] + dir[1] * back,
                centre[2] + dir[2] * back,
            ];
            cam.near = (back - radius * 1.2).max(1e-3);
            cam.far = back + radius * 1.2;
        }
        Projection::Perspective { fov_deg } => {
            let t = (fov_deg.to_radians() / 2.0).tan();
            // far enough that the whole box fits in both directions
            let dist = (half_h / t).max(half_w / (t * aspect)) * margin + radius;
            cam.eye = [
                centre[0] + dir[0] * dist,
                centre[1] + dir[1] * dist,
                centre[2] + dir[2] * dist,
            ];
            cam.near = (dist - radius * 1.2).max(1e-3);
            cam.far = dist + radius * 1.2;
        }
    }
    cam
}
