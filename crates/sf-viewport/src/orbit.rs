//! The camera a person moves: turn round a point, slide, zoom, fit, standard views. It gives
//! the `sf_render::Camera` the CPU renderer also draws with, so one camera means one picture.
//! Z is up.

use sf_render::{Camera, Projection, StandardView, fit_camera, standard_direction};

use crate::model::V3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrbitCamera {
    /// The point the eye looks at and turns round.
    pub target: V3,
    /// Distance from target to eye.
    pub distance: f64,
    /// The unit vector from the target to the eye.
    pub towards: V3,
    /// Which way is up on the screen: a unit vector square to `towards`. It is Z up for a
    /// camera that has only been turned by hand, and anything at all after a roll.
    pub up: V3,
    pub perspective: bool,
    pub fov_deg: f64,
}

const Z_UP: V3 = [0.0, 0.0, 1.0];
/// The steepest the eye goes when turned by hand.
const MAX_PITCH: f64 = 89.0 * std::f64::consts::PI / 180.0;

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(v: V3) -> V3 {
    let n = dot(v, v).sqrt();
    if n < 1e-300 {
        return v;
    }
    v.map(|c| c / n)
}

/// `v` turned by `angle` radians right-handed about the unit `axis` (Rodrigues).
pub fn turn(v: V3, axis: V3, angle: f64) -> V3 {
    let (c, s) = (angle.cos(), angle.sin());
    let k = cross(axis, v);
    let d = dot(axis, v);
    [0, 1, 2].map(|i| v[i] * c + k[i] * s + axis[i] * d * (1.0 - c))
}

/// The ease the old program shapes a move with: slow at both ends.
pub fn smoothstep(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `up` with what points along `towards` taken out, made unit; a fallback when nothing is left.
fn square_up(up: V3, towards: V3) -> V3 {
    let a = dot(up, towards);
    let sq = [0, 1, 2].map(|i| up[i] - a * towards[i]);
    if dot(sq, sq) < 1e-18 {
        // looking along the up: the Y axis, or X when that too is along it
        let alt = if towards[1].abs() < 0.9 {
            [0.0, 1.0, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let a = dot(alt, towards);
        return unit([0, 1, 2].map(|i| alt[i] - a * towards[i]));
    }
    unit(sq)
}

/// What an arrow round the view cube turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    YawLeft,
    YawRight,
    PitchUp,
    PitchDown,
    RollCcw,
    RollCw,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        let (dir, up) = standard_direction(StandardView::Iso);
        OrbitCamera {
            target: [0.0; 3],
            distance: 10.0,
            towards: unit(dir),
            up: square_up(up, unit(dir)),
            perspective: true,
            fov_deg: 35.0,
        }
    }
}

impl OrbitCamera {
    /// The unit vector from the target to the eye.
    pub fn towards_eye(&self) -> V3 {
        self.towards
    }

    /// Angle of the eye round Z, from the X axis, in radians.
    pub fn yaw(&self) -> f64 {
        self.towards[1].atan2(self.towards[0])
    }

    /// Angle of the eye above the XY plane, in radians.
    pub fn pitch(&self) -> f64 {
        self.towards[2].clamp(-1.0, 1.0).asin()
    }

    /// Put the eye at an angle round Z and above the XY plane, with Z up.
    pub fn set_angles(&mut self, yaw: f64, pitch: f64) {
        self.towards = [
            pitch.cos() * yaw.cos(),
            pitch.cos() * yaw.sin(),
            pitch.sin(),
        ];
        self.up = square_up(Z_UP, self.towards);
    }

    fn look_along(&mut self, dir: V3, up: V3) {
        self.towards = unit(dir);
        self.up = square_up(up, self.towards);
    }

    pub fn eye(&self) -> V3 {
        let d = self.towards;
        [
            self.target[0] + d[0] * self.distance,
            self.target[1] + d[1] * self.distance,
            self.target[2] + d[2] * self.distance,
        ]
    }

    /// Screen right as a unit vector.
    pub fn right(&self) -> V3 {
        unit(cross(self.up, self.towards))
    }

    /// The camera turned by three angles about the axes it has now, round `about`, the way the
    /// old program's free-camera turn does: the first about the screen's vertical (a twist,
    /// positive turns the model to the left), the second about its horizontal (a tilt), the
    /// third about the line of sight (a roll); done roll first, then tilt, then twist.
    pub fn rotated(&self, ax: f64, ay: f64, az: f64, about: V3) -> OrbitCamera {
        let z = self.towards;
        let y = self.up;
        let x = unit(cross(y, z));
        let r = |v: V3| turn(turn(turn(v, z, az), x, ay), y, -ax);
        let rel = |p: V3| [0, 1, 2].map(|i| p[i] - about[i]);
        let back = |p: V3| [0, 1, 2].map(|i| about[i] + p[i]);
        let target = back(r(rel(self.target)));
        let towards = unit(r(self.towards));
        let up = square_up(r(self.up), towards);
        OrbitCamera {
            target,
            towards,
            up,
            ..*self
        }
    }

    /// The mouse turning the model like a trackball: the pointer went from `from` to `to`
    /// (pixels, y down) in a picture `size` big, and the camera is turned from the one it had
    /// when the button went down (`self`) about `about`. Across the picture is half a turn.
    pub fn trackball(
        &self,
        from: [f64; 2],
        to: [f64; 2],
        size: [f64; 2],
        about: V3,
    ) -> OrbitCamera {
        let dx = (to[0] - from[0]) * std::f64::consts::PI / size[0];
        let dy = (from[1] - to[1]) * std::f64::consts::PI / size[1];
        self.rotated(dx, dy, 0.0, about)
    }

    /// The camera looking from the direction `dir` with that direction's own up (Z, or Y when
    /// looking along Z): what the old program's standard views do.
    pub fn looking_along(&self, dir: V3) -> OrbitCamera {
        let towards = unit(dir);
        let default_up = if towards[0].abs() < 1e-9 && towards[1].abs() < 1e-9 {
            [0.0, 1.0, 0.0]
        } else {
            Z_UP
        };
        OrbitCamera {
            towards,
            up: square_up(default_up, towards),
            ..*self
        }
    }

    /// The camera looking from the direction `dir` (from the target to the eye), the way the old
    /// program's view cube sends it: a face or an edge or a corner of the cube. The up is the
    /// default one for that direction (Z, or Y when looking along Z), then of the four ways of
    /// turning it a quarter about the line of sight the one nearest the up it has now, so that a
    /// click does not flip the picture over.
    pub fn looked_toward(&self, dir: V3) -> OrbitCamera {
        let base = self.looking_along(dir);
        let towards = base.towards;
        let base = base.up;
        if dot(towards, self.towards) > 1.0 - 1e-12 {
            // already looking that way: the default up, as the old program has it
            return OrbitCamera {
                towards,
                up: base,
                ..*self
            };
        }
        let mut best = (f64::INFINITY, base);
        for q in 0..4 {
            let cand = square_up(
                turn(base, towards, f64::from(q) * std::f64::consts::FRAC_PI_2),
                towards,
            );
            let angle = dot(cand, self.up).clamp(-1.0, 1.0).acos();
            if angle < best.0 {
                best = (angle, cand);
            }
        }
        OrbitCamera {
            towards,
            up: best.1,
            ..*self
        }
    }

    /// Turn in place by `rotated`.
    pub fn rotate(&mut self, ax: f64, ay: f64, az: f64, about: V3) {
        *self = self.rotated(ax, ay, az, about);
    }

    /// What an arrow round the cube makes of the camera `deg` degrees on: each arrow turns the
    /// model in its own direction, so the camera goes the other way round. Done with plain vector
    /// arithmetic round `about`.
    pub fn stepped(&self, step: Step, deg: f64, about: V3) -> OrbitCamera {
        let (axis, sign) = match step {
            Step::YawLeft => (self.up, 1.0),
            Step::YawRight => (self.up, -1.0),
            Step::PitchUp => (self.right(), 1.0),
            Step::PitchDown => (self.right(), -1.0),
            Step::RollCcw => (self.towards, -1.0),
            Step::RollCw => (self.towards, 1.0),
        };
        let a = deg.to_radians() * sign;
        let rel = |p: V3| [0, 1, 2].map(|i| p[i] - about[i]);
        let back = |p: V3| [0, 1, 2].map(|i| about[i] + p[i]);
        let target = back(turn(rel(self.target), axis, a));
        let towards = unit(turn(self.towards, axis, a));
        let up = square_up(turn(self.up, axis, a), towards);
        OrbitCamera {
            target,
            towards,
            up,
            ..*self
        }
    }

    /// Where the camera is part of the way (0..1) from this one to `end`, with the eye, the
    /// target, the up and the size each moved in a straight line, the way the old program eases
    /// its moves (the caller shapes `t`, see `smoothstep`).
    pub fn lerp(&self, end: &OrbitCamera, t: f64) -> OrbitCamera {
        let mix = |a: V3, b: V3| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t);
        let (e0, e1) = (self.eye(), end.eye());
        let eye = mix(e0, e1);
        let target = mix(self.target, end.target);
        let rel = [0, 1, 2].map(|i| eye[i] - target[i]);
        let towards = unit(rel);
        let up = square_up(mix(self.up, end.up), towards);
        let h0 = self.view_height();
        let h1 = end.view_height();
        let h = h0 + (h1 - h0) * t;
        OrbitCamera {
            target,
            towards,
            up,
            distance: self.distance * h / h0,
            ..*end
        }
    }

    /// Apply one frame of SpaceMouse motion the way the old program does (the numbers are
    /// already in the canonical frame: slide x, push/pull y, slide z, tilt forward, tilt right,
    /// twist clockwise; each in -1..1). `aspect` is width over height of the picture, `about` the
    /// point the turns go round (`None`: the target, where the slide has left it). Returns whether anything moved.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_puck(
        &mut self,
        frame: [f64; 6],
        speeds: [f64; 3],
        aspect: f64,
        about: Option<V3>,
    ) -> bool {
        let [tx, ty, tz, rx, ry, rz] = frame;
        let [pan_speed, zoom_speed, rotate_speed] = speeds;
        let mut moved = false;
        let span = self.view_height() * aspect;
        let (px, py) = (
            tx.clamp(-1.0, 1.0) * pan_speed,
            tz.clamp(-1.0, 1.0) * pan_speed,
        );
        if px.abs() > 1e-6 || py.abs() > 1e-6 {
            let (r, u) = self.screen_axes();
            for i in 0..3 {
                self.target[i] += (r[i] * px + u[i] * py) * span * 0.035;
            }
            moved = true;
        }
        if ty.abs() > 1e-6 {
            let raw = ty.clamp(-1.0, 1.0);
            let factor = (1.0 - raw * zoom_speed * 0.06).clamp(0.2, 5.0);
            self.distance /= factor;
            moved = true;
        }
        if rx.abs().max(ry.abs()).max(rz.abs()) > 1e-6 {
            let step = rotate_speed * 0.055;
            self.rotate(
                rz.clamp(-1.0, 1.0) * step,
                -rx.clamp(-1.0, 1.0) * step,
                -ry.clamp(-1.0, 1.0) * step,
                about.unwrap_or(self.target),
            );
            moved = true;
        }
        moved
    }

    fn half_tan(&self) -> f64 {
        (self.fov_deg.to_radians() / 2.0).tan()
    }

    /// How tall, in the world, the picture is at the target.
    pub fn view_height(&self) -> f64 {
        2.0 * self.distance * self.half_tan()
    }

    /// Right and up on the screen, as unit vectors.
    pub fn screen_axes(&self) -> (V3, V3) {
        let cam = self.camera(1.0, 1000.0);
        let (r, u, _) = cam.basis();
        (r, u)
    }

    /// The camera for drawing, with the near and far planes given.
    pub fn camera(&self, near: f64, far: f64) -> Camera {
        Camera {
            eye: self.eye(),
            target: self.target,
            up: self.up,
            projection: if self.perspective {
                Projection::Perspective {
                    fov_deg: self.fov_deg,
                }
            } else {
                Projection::Orthographic
            },
            ortho_height: self.view_height(),
            near,
            far,
        }
    }

    /// The camera for a model in the box: near and far planes that hold all of it.
    pub fn camera_for(&self, bounds: Option<(V3, V3)>) -> Camera {
        let cam = self.camera(1e-3, self.distance * 4.0);
        let Some((lo, hi)) = bounds else {
            return cam;
        };
        let (_, _, f) = cam.basis();
        let (mut zmin, mut zmax) = (f64::INFINITY, f64::NEG_INFINITY);
        for x in [lo[0], hi[0]] {
            for y in [lo[1], hi[1]] {
                for z in [lo[2], hi[2]] {
                    let rel = [x - cam.eye[0], y - cam.eye[1], z - cam.eye[2]];
                    let d = rel[0] * f[0] + rel[1] * f[1] + rel[2] * f[2];
                    zmin = zmin.min(d);
                    zmax = zmax.max(d);
                }
            }
        }
        let span = (zmax - zmin).max(1e-6);
        let far = zmax + span * 0.05;
        let near = if self.perspective {
            (zmin - span * 0.05).max(far * 1e-4)
        } else {
            zmin - span * 0.05
        };
        Camera { near, far, ..cam }
    }

    /// Turn by a mouse movement in pixels: right turns the model to the right.
    pub fn orbit(&mut self, dx: f64, dy: f64, radians_per_pixel: f64) {
        let yaw = self.yaw() - dx * radians_per_pixel;
        let pitch = (self.pitch() + dy * radians_per_pixel).clamp(-MAX_PITCH, MAX_PITCH);
        self.set_angles(yaw, pitch);
    }

    /// Slide by a mouse movement in pixels, so the model follows the pointer.
    pub fn pan(&mut self, dx: f64, dy: f64, viewport_height_px: f64) {
        let (r, u) = self.screen_axes();
        let per_px = self.view_height() / viewport_height_px.max(1.0);
        for i in 0..3 {
            self.target[i] += (-r[i] * dx + u[i] * dy) * per_px;
        }
    }

    /// Come closer (factor < 1) or go farther (factor > 1), keeping still the point of the
    /// target plane that is under the pointer. `ndc` is the pointer in -1..1, y up.
    pub fn zoom_at(&mut self, factor: f64, ndc: [f64; 2], aspect: f64) {
        let (r, u) = self.screen_axes();
        let h = self.view_height();
        let shift = 1.0 - factor;
        for i in 0..3 {
            self.target[i] += (r[i] * ndc[0] * h * aspect / 2.0 + u[i] * ndc[1] * h / 2.0) * shift;
        }
        self.distance *= factor;
    }

    pub fn look_from(&mut self, view: StandardView) {
        let (dir, up) = standard_direction(view);
        self.look_along(dir, up);
    }

    /// See all of the box from where the eye is now.
    pub fn fit(&mut self, bounds: (V3, V3), aspect: f64, margin: f64) {
        let projection = if self.perspective {
            Projection::Perspective {
                fov_deg: self.fov_deg,
            }
        } else {
            Projection::Orthographic
        };
        let fitted = fit_camera(
            bounds,
            self.towards_eye(),
            self.up,
            projection,
            aspect,
            margin,
        );
        self.target = fitted.target;
        match projection {
            Projection::Perspective { .. } => {
                // the nearest the eye can be with every corner of the box inside the picture
                // (a corner at depth d + s fits when its sideways distance is within the
                // picture's half-width there), and the target moved so the box sits in the
                // middle of the picture; the two depend on each other, so a few rounds
                let mut corners = Vec::new();
                for x in [bounds.0[0], bounds.1[0]] {
                    for y in [bounds.0[1], bounds.1[1]] {
                        for z in [bounds.0[2], bounds.1[2]] {
                            corners.push([x, y, z]);
                        }
                    }
                }
                let (r, u, f) = self.camera(1.0, 2.0).basis();
                let t = self.half_tan();
                let at = |c: &V3, target: V3| {
                    let rel = [0, 1, 2].map(|i| c[i] - target[i]);
                    (
                        rel[0] * r[0] + rel[1] * r[1] + rel[2] * r[2],
                        rel[0] * u[0] + rel[1] * u[1] + rel[2] * u[2],
                        rel[0] * f[0] + rel[1] * f[1] + rel[2] * f[2],
                    )
                };
                // the nearest distance with the target where it is now
                let needed = |target: V3| {
                    let mut d = 1e-6_f64;
                    for c in &corners {
                        let (x, y, s) = at(c, target);
                        d = d.max(margin * x.abs() / (t * aspect) - s);
                        d = d.max(margin * y.abs() / t - s);
                    }
                    d
                };
                for _ in 0..8 {
                    let d = needed(self.target);
                    // where the box's extent is, in the picture's own units, and the middle of it
                    let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
                    for c in &corners {
                        let (x, y, s) = at(c, self.target);
                        let z = (d + s).max(1e-9);
                        x0 = x0.min(x / (z * t * aspect));
                        x1 = x1.max(x / (z * t * aspect));
                        y0 = y0.min(y / (z * t));
                        y1 = y1.max(y / (z * t));
                    }
                    let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
                    for i in 0..3 {
                        self.target[i] += r[i] * mx * d * t * aspect + u[i] * my * d * t;
                    }
                }
                // the last move of the target changed what fits
                let d = needed(self.target);
                self.distance = d;
            }
            // the height is what the fit decided; the distance follows from the same angle
            Projection::Orthographic => {
                self.distance = fitted.ortho_height / (2.0 * self.half_tan());
            }
        }
    }

    /// See all of the box from where the eye is now, inside part of a picture of `size` pixels:
    /// `free` is that part (min x, min y, max x, max y, y down), and the rest of the picture
    /// (a strip of tools over its top, say) is left clear. The box ends up in the middle of the
    /// free part, with `margin` round it as in `fit`.
    pub fn fit_into(&mut self, bounds: (V3, V3), size: (f64, f64), free: [f64; 4], margin: f64) {
        let (w, h) = (size.0.max(1.0), size.1.max(1.0));
        let (fw, fh) = ((free[2] - free[0]).max(1.0), (free[3] - free[1]).max(1.0));
        self.fit(bounds, w / h, margin);
        // the picture is as high as the free part is, then the target slides the box down into it
        // (a few rounds: with a perspective the size depends on where the box is)
        let mut corners = Vec::new();
        for x in [bounds.0[0], bounds.1[0]] {
            for y in [bounds.0[1], bounds.1[1]] {
                for z in [bounds.0[2], bounds.1[2]] {
                    corners.push([x, y, z]);
                }
            }
        }
        for _ in 0..12 {
            let mut seen = Vec::new();
            for c in &corners {
                match self.project(*c, w, h) {
                    Some((x, y, _)) => seen.push((x, y)),
                    None => return,
                }
            }
            let x0 = seen.iter().map(|p| p.0).fold(f64::MAX, f64::min);
            let x1 = seen.iter().map(|p| p.0).fold(f64::MIN, f64::max);
            let y0 = seen.iter().map(|p| p.1).fold(f64::MAX, f64::min);
            let y1 = seen.iter().map(|p| p.1).fold(f64::MIN, f64::max);
            let scale = ((x1 - x0) * margin / fw).max((y1 - y0) * margin / fh);
            let (dx, dy) = (
                (free[0] + free[2]) / 2.0 - (x0 + x1) / 2.0,
                (free[1] + free[3]) / 2.0 - (y0 + y1) / 2.0,
            );
            if (scale - 1.0).abs() < 1e-4 && dx.abs() < 0.05 && dy.abs() < 0.05 {
                break;
            }
            // slide first (the model follows), then come closer or go farther
            self.pan(dx, dy, h);
            if scale.is_finite() && scale > 0.0 {
                self.distance *= scale;
            }
        }
    }

    /// See all of the box in a picture of `size` pixels with two parts of it kept clear: `top`
    /// pixels over the whole width (a strip of tools) and `corner` (width, height) at the top
    /// right (the navigation cube). When the box framed in the middle of what is under the strip
    /// does not reach the corner it stays so; else it goes beside the corner or under it,
    /// whichever shows it bigger. `margin` as in `fit`.
    pub fn fit_clear(
        &mut self,
        bounds: (V3, V3),
        size: (f64, f64),
        top: f64,
        corner: Option<(f64, f64)>,
        margin: f64,
    ) {
        let (w, h) = (size.0.max(1.0), size.1.max(1.0));
        let top = top.clamp(0.0, h * 0.5);
        self.fit_clear_in(bounds, (w, h), [0.0, top, w, h], corner, margin);
    }

    /// Like [`OrbitCamera::fit_clear`], with the box framed in `free` (min x, min y, max x,
    /// max y, pixels, y down: the part of the picture that nothing lies over, such as the
    /// floating layout's cards at its sides and the document tabs at its bottom) instead of the
    /// whole picture under a strip. A `free` part too small (or outside the picture) is the whole
    /// picture. The cube's `corner` is kept clear as in `fit_clear`.
    pub fn fit_clear_in(
        &mut self,
        bounds: (V3, V3),
        size: (f64, f64),
        free: [f64; 4],
        corner: Option<(f64, f64)>,
        margin: f64,
    ) {
        let (w, h) = (size.0.max(1.0), size.1.max(1.0));
        let free = [
            free[0].clamp(0.0, w),
            free[1].clamp(0.0, h),
            free[2].clamp(0.0, w),
            free[3].clamp(0.0, h),
        ];
        let free = if free[2] - free[0] >= 1.0 && free[3] - free[1] >= 1.0 {
            free
        } else {
            [0.0, 0.0, w, h]
        };
        let mut middle = *self;
        middle.fit_into(bounds, (w, h), free, margin);
        let Some((cw, ch)) = corner.filter(|c| c.0 > 0.5 && c.1 > 0.5) else {
            *self = middle;
            return;
        };
        let hidden = [w - cw, 0.0, w, ch];
        let clear = |cam: &OrbitCamera| !cam.box_reaches(bounds, w, h, hidden);
        if clear(&middle) {
            *self = middle;
            return;
        }
        let shown = |cam: &OrbitCamera| {
            cam.screen_box(bounds, w, h)
                .map_or(0.0, |b| (b[2] - b[0]).max(b[3] - b[1]))
        };
        let mut best: Option<(f64, OrbitCamera)> = None;
        for part in [
            [free[0], free[1], free[2].min(w - cw), free[3]],
            [free[0], free[1].max(ch), free[2], free[3]],
        ] {
            if part[2] - part[0] < 1.0 || part[3] - part[1] < 1.0 {
                continue;
            }
            let mut c = *self;
            c.fit_into(bounds, (w, h), part, margin);
            let s = shown(&c);
            if best.as_ref().is_none_or(|(b, _)| s > *b) {
                best = Some((s, c));
            }
        }
        *self = best.map_or(middle, |(_, c)| c);
    }

    /// Whether any of the box, as seen in a picture of this size, lies over the rectangle `area`
    /// (min x, min y, max x, max y, pixels, y down): the outline of its corners (the box seen is
    /// that convex shape, not the rectangle round it, whose corners are often empty). A box
    /// partly behind the eye reaches everywhere.
    pub fn box_reaches(&self, bounds: (V3, V3), width: f64, height: f64, area: [f64; 4]) -> bool {
        let mut pts = Vec::with_capacity(8);
        for x in [bounds.0[0], bounds.1[0]] {
            for y in [bounds.0[1], bounds.1[1]] {
                for z in [bounds.0[2], bounds.1[2]] {
                    match self.project([x, y, z], width, height) {
                        Some((px, py, _)) => pts.push([px, py]),
                        None => return true,
                    }
                }
            }
        }
        convex_meets_rect(&hull(pts), area)
    }

    /// Where the box is in a picture of this size: the least and the greatest x and y of its
    /// corners (pixels, y down). `None` when a corner is behind the eye.
    pub fn screen_box(&self, bounds: (V3, V3), width: f64, height: f64) -> Option<[f64; 4]> {
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for x in [bounds.0[0], bounds.1[0]] {
            for y in [bounds.0[1], bounds.1[1]] {
                for z in [bounds.0[2], bounds.1[2]] {
                    let (px, py, _) = self.project([x, y, z], width, height)?;
                    b = [b[0].min(px), b[1].min(py), b[2].max(px), b[3].max(py)];
                }
            }
        }
        Some(b)
    }

    /// Where a point of the world is in a picture of this size (pixels, y down) and how far along
    /// the view it is. `None` for a point behind the eye. The inverse of `ray`.
    pub fn project(&self, p: V3, width: f64, height: f64) -> Option<(f64, f64, f64)> {
        let cam = self.camera(1.0, 2.0);
        let (r, u, f) = cam.basis();
        let rel = [0, 1, 2].map(|i| p[i] - cam.eye[i]);
        let dot = |a: V3, b: V3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let (x, y, z) = (dot(rel, r), dot(rel, u), dot(rel, f));
        let aspect = width / height;
        match cam.projection {
            Projection::Orthographic => {
                let h = cam.ortho_height;
                Some(((x / (h * aspect) + 0.5) * width, (0.5 - y / h) * height, z))
            }
            Projection::Perspective { .. } => {
                if z <= 1e-9 {
                    return None;
                }
                let t2 = 2.0 * self.half_tan();
                Some((
                    (x / (z * t2 * aspect) + 0.5) * width,
                    (0.5 - y / (z * t2)) * height,
                    z,
                ))
            }
        }
    }

    /// The pointer (pixels, y down) as a ray: its start and unit direction.
    pub fn ray(&self, px: f64, py: f64, width: f64, height: f64) -> (V3, V3) {
        let cam = self.camera(1.0, 2.0);
        let (r, u, f) = cam.basis();
        let aspect = width / height;
        let nx = (px / width - 0.5) * aspect;
        let ny = 0.5 - py / height;
        match cam.projection {
            Projection::Orthographic => {
                let h = cam.ortho_height;
                let o = [0, 1, 2].map(|i| cam.eye[i] + r[i] * nx * h + u[i] * ny * h);
                (o, f)
            }
            Projection::Perspective { .. } => {
                let t2 = 2.0 * self.half_tan();
                let d = [0, 1, 2].map(|i| f[i] + r[i] * nx * t2 + u[i] * ny * t2);
                let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                (cam.eye, d.map(|v| v / n))
            }
        }
    }
}

/// The convex hull of points in the plane, counter-clockwise in a y-up sense (monotone chain).
fn hull(mut pts: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    pts.dedup();
    if pts.len() < 3 {
        return pts;
    }
    let cross = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| {
        (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    };
    let mut out: Vec<[f64; 2]> = Vec::new();
    for pass in 0..2 {
        let start = out.len();
        let iter: Box<dyn Iterator<Item = &[f64; 2]>> = if pass == 0 {
            Box::new(pts.iter())
        } else {
            Box::new(pts.iter().rev())
        };
        for p in iter {
            while out.len() >= start + 2 && cross(out[out.len() - 2], out[out.len() - 1], *p) <= 0.0
            {
                out.pop();
            }
            out.push(*p);
        }
        out.pop();
    }
    out
}

/// Whether a convex polygon and a rectangle (min x, min y, max x, max y) overlap with some
/// area: no axis of the rectangle and no edge of the polygon separates them.
fn convex_meets_rect(poly: &[[f64; 2]], r: [f64; 4]) -> bool {
    if poly.is_empty() {
        return false;
    }
    let (x0, x1) = poly
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[0]), b.max(p[0])));
    let (y0, y1) = poly
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
    if x1 <= r[0] || x0 >= r[2] || y1 <= r[1] || y0 >= r[3] {
        return false;
    }
    let corners = [[r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]]];
    let n = poly.len();
    if n < 3 {
        return true; // a point or a line inside the rectangle round it
    }
    let mid = poly
        .iter()
        .fold([0.0, 0.0], |m, p| [m[0] + p[0], m[1] + p[1]]);
    let mid = [mid[0] / n as f64, mid[1] / n as f64];
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let normal = [b[1] - a[1], a[0] - b[0]];
        let along = |p: [f64; 2]| normal[0] * (p[0] - a[0]) + normal[1] * (p[1] - a[1]);
        // the inside of the polygon is on the side of its middle; the rectangle all on the
        // other side (or on the edge's line) is separated from it
        let inside = along(mid).signum();
        if inside != 0.0 && corners.iter().all(|c| along(*c) * inside <= 1e-9) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod reach_tests {
    use super::*;

    #[test]
    fn a_triangle_meets_a_rectangle_only_where_it_covers_it() {
        let tri = hull(vec![[0.0, 0.0], [10.0, 0.0], [0.0, 10.0], [2.0, 2.0]]);
        assert_eq!(tri.len(), 3);
        // the empty corner of the box round the triangle
        assert!(!convex_meets_rect(&tri, [7.0, 7.0, 10.0, 10.0]));
        assert!(convex_meets_rect(&tri, [1.0, 1.0, 3.0, 3.0]));
        assert!(convex_meets_rect(&tri, [-5.0, -5.0, 1.0, 1.0]));
        assert!(!convex_meets_rect(&tri, [11.0, 0.0, 12.0, 1.0]));
        // a rectangle round all of it
        assert!(convex_meets_rect(&tri, [-1.0, -1.0, 20.0, 20.0]));
    }
}
