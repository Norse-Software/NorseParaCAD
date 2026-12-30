//! The parametric frame: the shape a skin hangs on. A place on the frame surface is named by
//! a parameter triple (`Param`), and every frame can say where that place is, which way is
//! out, which two directions run along the surface and whether the place still exists.
//!
//! * `BoxFrame`: the param is the unit-cube position (each coordinate 0..=1, at least one on
//!   the boundary).
//! * `CylinderFrame`: `[u, v, w]` with `u` the turn around the axis (0..1), `v` the height
//!   fraction and `w` the radius fraction. The side has `w = 1`, a cap has `v = 0` or `v = 1`
//!   and `w < 1`; the rim belongs to the side and both caps (no seam).
//! * `SphereFrame`: `[u, v, 1]` with `u` the longitude turn and `v` the latitude fraction from
//!   the south pole (0) to the north pole (1).
//!
//! Z is up.

use crate::V3;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// A place on the frame surface in the frame's own parameters.
pub type Param = V3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FrameKind {
    Box,
    Cylinder,
    Sphere,
    /// A real body (an OpenCASCADE B-rep): the skin is built by the frame itself (see
    /// `Skin::from_parts`), never from the kind and a resolution alone.
    Brep,
}

pub trait Frame {
    fn kind(&self) -> FrameKind;
    /// The point of the surface at a parameter.
    fn at(&self, p: Param) -> V3;
    /// The outward normal at a parameter (unit length). Where faces meet it leans out between
    /// them.
    fn normal_at(&self, p: Param) -> V3;
    /// Two directions along the surface at a parameter, as the world vectors for one unit of
    /// the first and the second tangential parameter.
    fn raw_tangents(&self, p: Param) -> [V3; 2];
    /// The surface parameter nearest to a world point.
    fn param_of(&self, point: V3) -> Param;
    /// The surface parameter nearest to a world point that lies close to the place `hint` (a
    /// frame made of faces looks on the face of `hint` first). The same as `param_of` unless a
    /// frame knows better.
    fn param_near(&self, point: V3, hint: Param) -> Param {
        let _ = hint;
        self.param_of(point)
    }
    /// The characteristic size along each world axis (what the proportional mode scales by).
    fn scales(&self) -> V3;
    /// Whether the place still exists: false when every face that meets there is gone, or the
    /// frame has collapsed.
    fn exists_at(&self, p: Param) -> bool;

    /// The tangents made perpendicular to the normal, so every world vector along the surface
    /// can be written exactly in them.
    fn tangents_at(&self, p: Param) -> [V3; 2] {
        let n = self.normal_at(p);
        let [a, b] = self.raw_tangents(p);
        [sub(a, scale(n, dot(a, n))), sub(b, scale(n, dot(b, n)))]
    }

    /// The bodies of the part this skin covers (a skin over bodies that touch or overlap is one
    /// skin over their union). Empty for a box, cylinder or sphere frame.
    fn covers(&self) -> Vec<String> {
        Vec::new()
    }

    /// Bodies that touch the ones this skin covers but could not be fused with them (the union
    /// failed), so their skins overlap. Empty when all went well.
    fn not_fused(&self) -> Vec<String> {
        Vec::new()
    }
}

/// Split a world vector at a parameter into the local terms: depth along the normal and the
/// two tangential coordinates (in parameter units).
pub fn to_local(frame: &(impl Frame + ?Sized), p: Param, world: V3) -> (f64, [f64; 2]) {
    let n = frame.normal_at(p);
    let depth = dot(world, n);
    let rest = sub(world, scale(n, depth));
    let [tu, tv] = frame.tangents_at(p);
    let (uu, uv, vv) = (dot(tu, tu), dot(tu, tv), dot(tv, tv));
    let (ru, rv) = (dot(rest, tu), dot(rest, tv));
    let det = uu * vv - uv * uv;
    let scale_ref = (uu * vv).max(1e-300);
    let tan = if det.abs() > 1e-12 * scale_ref {
        [(ru * vv - rv * uv) / det, (rv * uu - ru * uv) / det]
    } else if uu > 1e-24 {
        // one tangent vanishes (a pole): the other carries everything
        [ru / uu, 0.0]
    } else if vv > 1e-24 {
        [0.0, rv / vv]
    } else {
        [0.0, 0.0]
    };
    (depth, tan)
}

/// The inverse of `to_local`: the world vector of local terms at a parameter.
pub fn from_local(frame: &(impl Frame + ?Sized), p: Param, depth: f64, tan: [f64; 2]) -> V3 {
    let n = frame.normal_at(p);
    let [tu, tv] = frame.tangents_at(p);
    add(add(scale(n, depth), scale(tu, tan[0])), scale(tv, tan[1]))
}

pub(crate) fn dist(a: V3, b: V3) -> f64 {
    norm(sub(a, b))
}

pub(crate) fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}

pub(crate) fn scale(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

pub(crate) fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub(crate) fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit_or(a: V3, fallback: V3) -> V3 {
    let l = norm(a);
    if l > 1e-300 {
        scale(a, 1.0 / l)
    } else {
        fallback
    }
}

/// Some unit vector perpendicular to `n`.
fn perpendicular(n: V3) -> V3 {
    let helper = if n[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    unit_or(cross(n, helper), [0.0, 1.0, 0.0])
}

// ---------------------------------------------------------------- box

/// The faces of a box: the minimum and maximum side on each axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxFace {
    MinX = 0,
    MaxX = 1,
    MinY = 2,
    MaxY = 3,
    MinZ = 4,
    MaxZ = 5,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoxFrame {
    pub size: V3,
    /// Faces that have been removed from the frame (anchors only on them are loose).
    #[serde(default)]
    pub removed: [bool; 6],
}

impl BoxFrame {
    pub fn new(width: f64, depth: f64, height: f64) -> Self {
        Self {
            size: [width, depth, height],
            removed: [false; 6],
        }
    }

    /// The same box without one face.
    pub fn without_face(mut self, face: BoxFace) -> Self {
        self.removed[face as usize] = true;
        self
    }

    /// The point of the frame surface at a unit-cube position (each coordinate 0..=1).
    pub fn point(&self, unit: V3) -> V3 {
        self.at(unit)
    }

    /// The outward normal at a unit-cube surface position: the sum of the normals of the faces
    /// that meet there, so an edge or corner point leans out between them.
    pub fn normal(&self, unit: V3) -> V3 {
        self.normal_at(unit)
    }
}

impl Frame for BoxFrame {
    fn kind(&self) -> FrameKind {
        FrameKind::Box
    }

    fn at(&self, p: Param) -> V3 {
        [
            p[0] * self.size[0],
            p[1] * self.size[1],
            p[2] * self.size[2],
        ]
    }

    fn normal_at(&self, p: Param) -> V3 {
        let mut n = [0.0f64; 3];
        for a in 0..3 {
            if p[a] <= 0.0 {
                n[a] = -1.0;
            } else if p[a] >= 1.0 {
                n[a] = 1.0;
            }
        }
        unit_or(n, [0.0, 0.0, 1.0])
    }

    fn raw_tangents(&self, p: Param) -> [V3; 2] {
        let free: Vec<usize> = (0..3).filter(|&a| p[a] > 0.0 && p[a] < 1.0).collect();
        let mean = (self.size[0] + self.size[1] + self.size[2]) / 3.0;
        let n = self.normal_at(p);
        let axis = |a: usize| {
            let mut e = [0.0; 3];
            e[a] = self.size[a];
            e
        };
        match free.len() {
            0 => {
                let t1 = perpendicular(n);
                let t2 = unit_or(cross(n, t1), [0.0, 0.0, 1.0]);
                [scale(t1, mean), scale(t2, mean)]
            }
            1 => {
                let t1 = axis(free[0]);
                let t2 = scale(unit_or(cross(n, t1), [0.0, 0.0, 1.0]), mean);
                [t1, t2]
            }
            _ => [axis(free[0]), axis(free[1])],
        }
    }

    fn param_of(&self, point: V3) -> Param {
        let mut u = [0.0; 3];
        for a in 0..3 {
            u[a] = if self.size[a] > 0.0 {
                (point[a] / self.size[a]).clamp(0.0, 1.0)
            } else {
                0.0
            };
        }
        // a point off the surface goes to the nearest face
        if u.iter().all(|&c| c > 0.0 && c < 1.0) {
            let mut best = (0usize, -1.0f64);
            for (a, &c) in u.iter().enumerate() {
                let d = (2.0 * c - 1.0).abs();
                if d > best.1 {
                    best = (a, d);
                }
            }
            u[best.0] = if u[best.0] < 0.5 { 0.0 } else { 1.0 };
        }
        u
    }

    fn scales(&self) -> V3 {
        self.size
    }

    fn exists_at(&self, p: Param) -> bool {
        if self.size.iter().any(|&s| s <= 0.0) {
            return false;
        }
        let mut any_face = false;
        for (a, &c) in p.iter().enumerate() {
            if c <= 0.0 {
                any_face = true;
                if !self.removed[2 * a] {
                    return true;
                }
            } else if c >= 1.0 {
                any_face = true;
                if !self.removed[2 * a + 1] {
                    return true;
                }
            }
        }
        !any_face
    }
}

// ---------------------------------------------------------------- cylinder

/// The faces of a cylinder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CylinderFace {
    Side = 0,
    Top = 1,
    Bottom = 2,
}

/// A cylinder around the Z axis from z = 0 to z = height.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CylinderFrame {
    pub radius: f64,
    pub height: f64,
    #[serde(default)]
    pub removed: [bool; 3],
}

impl CylinderFrame {
    pub fn new(radius: f64, height: f64) -> Self {
        Self {
            radius,
            height,
            removed: [false; 3],
        }
    }

    pub fn without_face(mut self, face: CylinderFace) -> Self {
        self.removed[face as usize] = true;
        self
    }
}

fn is_side(p: Param) -> bool {
    p[2] >= 1.0
}

impl Frame for CylinderFrame {
    fn kind(&self) -> FrameKind {
        FrameKind::Cylinder
    }

    fn at(&self, p: Param) -> V3 {
        let a = 2.0 * PI * p[0];
        let rho = p[2] * self.radius;
        [rho * a.cos(), rho * a.sin(), p[1] * self.height]
    }

    fn normal_at(&self, p: Param) -> V3 {
        let a = 2.0 * PI * p[0];
        let mut n = [0.0; 3];
        if is_side(p) {
            n[0] = a.cos();
            n[1] = a.sin();
        }
        if p[1] <= 0.0 {
            n[2] = -1.0;
        } else if p[1] >= 1.0 {
            n[2] = 1.0;
        }
        unit_or(n, [0.0, 0.0, 1.0])
    }

    fn raw_tangents(&self, p: Param) -> [V3; 2] {
        let a = 2.0 * PI * p[0];
        let (c, s) = (a.cos(), a.sin());
        let rho = p[2] * self.radius;
        let turn = if rho > 1e-12 * self.radius.max(1e-300) {
            [-2.0 * PI * rho * s, 2.0 * PI * rho * c, 0.0]
        } else {
            // the cap centre: the turn has no length there, so give it a stand-in direction
            [0.0, PI * self.radius, 0.0]
        };
        if is_side(p) {
            [turn, [0.0, 0.0, self.height]]
        } else {
            [turn, [self.radius * c, self.radius * s, 0.0]]
        }
    }

    fn param_of(&self, point: V3) -> Param {
        let u = (point[1].atan2(point[0]) / (2.0 * PI)).rem_euclid(1.0);
        let rho = point[0].hypot(point[1]);
        let r = self.radius;
        let h = self.height;
        let z = point[2].clamp(0.0, h);
        let side = [u, if h > 0.0 { z / h } else { 0.0 }, 1.0];
        let wr = if r > 0.0 { (rho / r).min(1.0) } else { 0.0 };
        let top = [u, 1.0, wr];
        let bottom = [u, 0.0, wr];
        let mut best = side;
        let mut best_d = dist(self.at(side), point);
        for c in [top, bottom] {
            let d = dist(self.at(c), point);
            if d < best_d {
                best = c;
                best_d = d;
            }
        }
        best
    }

    fn scales(&self) -> V3 {
        [self.radius, self.radius, self.height]
    }

    fn exists_at(&self, p: Param) -> bool {
        if self.radius <= 0.0 || self.height <= 0.0 {
            return false;
        }
        (is_side(p) && !self.removed[0])
            || (p[1] >= 1.0 && !self.removed[1])
            || (p[1] <= 0.0 && !self.removed[2])
    }
}

// ---------------------------------------------------------------- sphere

/// A sphere around the origin.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SphereFrame {
    pub radius: f64,
}

impl SphereFrame {
    pub fn new(radius: f64) -> Self {
        Self { radius }
    }
}

impl Frame for SphereFrame {
    fn kind(&self) -> FrameKind {
        FrameKind::Sphere
    }

    fn at(&self, p: Param) -> V3 {
        let (theta, phi) = (2.0 * PI * p[0], PI * p[1]);
        let r = self.radius;
        [
            r * phi.sin() * theta.cos(),
            r * phi.sin() * theta.sin(),
            -r * phi.cos(),
        ]
    }

    fn normal_at(&self, p: Param) -> V3 {
        let (theta, phi) = (2.0 * PI * p[0], PI * p[1]);
        // exact at the poles: the sine of pi is not zero in floating point
        let s = if p[1] <= 0.0 || p[1] >= 1.0 {
            0.0
        } else {
            phi.sin()
        };
        let z = if p[1] <= 0.0 {
            -1.0
        } else if p[1] >= 1.0 {
            1.0
        } else {
            -phi.cos()
        };
        [s * theta.cos(), s * theta.sin(), z]
    }

    fn raw_tangents(&self, p: Param) -> [V3; 2] {
        let (theta, phi) = (2.0 * PI * p[0], PI * p[1]);
        let r = self.radius;
        let (c, s) = (theta.cos(), theta.sin());
        let sin_phi = phi.sin();
        let turn = if sin_phi.abs() > 1e-9 {
            [-2.0 * PI * r * sin_phi * s, 2.0 * PI * r * sin_phi * c, 0.0]
        } else {
            [-PI * r * s, PI * r * c, 0.0]
        };
        let north = [
            PI * r * phi.cos() * c,
            PI * r * phi.cos() * s,
            PI * r * sin_phi,
        ];
        [turn, north]
    }

    fn param_of(&self, point: V3) -> Param {
        let l = norm(point);
        if l <= 0.0 {
            return [0.0, 0.0, 1.0];
        }
        let u = (point[1].atan2(point[0]) / (2.0 * PI)).rem_euclid(1.0);
        let v = (-point[2] / l).clamp(-1.0, 1.0).acos() / PI;
        [u, v, 1.0]
    }

    fn scales(&self) -> V3 {
        [self.radius; 3]
    }

    fn exists_at(&self, _p: Param) -> bool {
        self.radius > 0.0
    }
}

// ---------------------------------------------------------------- one value for all

/// Any of the frames as one value (what a document stores).
// Externally tagged on purpose: an internally tagged enum buffers its fields, which does not
// work with the exact-number setting of serde_json that the workspace uses.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum FrameSpec {
    Box(BoxFrame),
    Cylinder(CylinderFrame),
    Sphere(SphereFrame),
    /// A real body. The geometry comes from the body (see `Rig` and `BrepBinding`); this value
    /// only marks the kind and keeps the skin resolution in millimetres.
    Brep(BodyFrame),
}

/// The mark of a frame that is a real body. It has no geometry of its own: asked for a place it
/// answers like a frame that has collapsed. The real frame is built from the body (see
/// `rig::Rig`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BodyFrame {
    /// The longest edge of a skin cell in millimetres when the sculpt was made.
    pub edge_mm: f64,
}

impl Frame for BodyFrame {
    fn kind(&self) -> FrameKind {
        FrameKind::Brep
    }
    fn at(&self, _p: Param) -> V3 {
        [0.0; 3]
    }
    fn normal_at(&self, _p: Param) -> V3 {
        [0.0, 0.0, 1.0]
    }
    fn raw_tangents(&self, _p: Param) -> [V3; 2] {
        [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
    }
    fn param_of(&self, _point: V3) -> Param {
        [0.0; 3]
    }
    fn scales(&self) -> V3 {
        [1.0; 3]
    }
    fn exists_at(&self, _p: Param) -> bool {
        false
    }
}

impl FrameSpec {
    fn inner(&self) -> &dyn Frame {
        match self {
            FrameSpec::Box(f) => f,
            FrameSpec::Cylinder(f) => f,
            FrameSpec::Sphere(f) => f,
            FrameSpec::Brep(f) => f,
        }
    }
}

impl Frame for FrameSpec {
    fn kind(&self) -> FrameKind {
        self.inner().kind()
    }
    fn at(&self, p: Param) -> V3 {
        self.inner().at(p)
    }
    fn normal_at(&self, p: Param) -> V3 {
        self.inner().normal_at(p)
    }
    fn raw_tangents(&self, p: Param) -> [V3; 2] {
        self.inner().raw_tangents(p)
    }
    fn param_of(&self, point: V3) -> Param {
        self.inner().param_of(point)
    }
    fn scales(&self) -> V3 {
        self.inner().scales()
    }
    fn exists_at(&self, p: Param) -> bool {
        self.inner().exists_at(p)
    }
}
