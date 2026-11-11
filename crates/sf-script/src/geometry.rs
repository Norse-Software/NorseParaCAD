//! The solids a script can build: boxes, cylinders and the rest, flat outlines that become
//! solids by extruding, revolving or sweeping, paths for a sweep to follow, and what can be done
//! to a solid. This is the old program's toolkit, in the same words and with the same defaults
//! (units are the document's, angles are degrees), on the same kernel.
//!
//! Nothing here changes the solid it is called on: `post.move(100, 0, 0)` is a moved copy.

use sf_kernel::{BoolOp, Kind, Shape};

use crate::format::{Arg, py_format};

pub type V3 = [f64; 3];

/// What a script asked for that cannot be built, said plainly.
pub type Result<T> = std::result::Result<T, String>;

/// The most copies one `repeat` or `repeat_around` will make, and the most points one outline
/// or path will take: a script is stopped before the kernel is asked for what no machine could do.
pub const MAX_COPIES: i64 = 10_000;
pub const MAX_POINTS: usize = 100_000;

fn g(x: f64) -> String {
    py_format("%g", &[Arg::Float(x)]).unwrap_or_default()
}

fn kernel<T>(r: std::result::Result<T, sf_kernel::KernelError>) -> Result<T> {
    r.map_err(|e| e.to_string())
}

// -- vectors ------------------------------------------------------------------------------------

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn mul(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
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
fn dist(a: V3, b: V3) -> f64 {
    let d = sub(a, b);
    dot(d, d).sqrt()
}

fn unit(v: V3) -> Result<V3> {
    let n = dot(v, v).sqrt();
    if n < 1e-12 {
        return Err("a direction cannot be zero length".to_owned());
    }
    Ok([v[0] / n, v[1] / n, v[2] / n])
}

/// An axis as a script gives it: `"x"`, `"y"`, `"z"`, or three numbers.
#[derive(Debug, Clone, PartialEq)]
pub enum Axis {
    Named(String),
    Vector(V3),
}

pub fn axis(a: &Axis) -> Result<V3> {
    match a {
        Axis::Named(n) => match n.to_lowercase().as_str() {
            "x" => Ok([1.0, 0.0, 0.0]),
            "y" => Ok([0.0, 1.0, 0.0]),
            "z" => Ok([0.0, 0.0, 1.0]),
            _ => Err(format!("an axis is 'x', 'y' or 'z', not '{n}'")),
        },
        Axis::Vector(v) => {
            if v[0].abs() + v[1].abs() + v[2].abs() < 1e-12 {
                Err("an axis cannot be zero length".to_owned())
            } else {
                Ok(*v)
            }
        }
    }
}

/// The transform taking XY-about-the-origin to square across a path: the frame at `origin`
/// whose Z runs along `tangent`.
fn frame_at(origin: V3, tangent: V3) -> Result<(V3, V3, V3)> {
    let z = unit(tangent)?;
    let helper = if z[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let x = unit(cross(helper, z))?;
    Ok((origin, z, x))
}

fn placed(shape: &Shape, origin: V3, tangent: V3) -> Result<Shape> {
    let (o, z, x) = frame_at(origin, tangent)?;
    kernel(sf_kernel::place_frame(shape, o, z, x))
}

// -- solids -------------------------------------------------------------------------------------

/// A body, or nothing.
#[derive(Debug, Clone, Default)]
pub struct Solid {
    pub shape: Option<Shape>,
}

impl Solid {
    pub fn of(shape: Shape) -> Solid {
        Solid { shape: Some(shape) }
    }

    pub fn empty() -> Solid {
        Solid { shape: None }
    }

    pub fn is_empty(&self) -> bool {
        self.shape.as_ref().is_none_or(Shape::is_null)
    }

    fn live(&self) -> Option<&Shape> {
        self.shape.as_ref().filter(|s| !s.is_null())
    }

    pub fn volume(&self) -> Result<f64> {
        match self.live() {
            None => Ok(0.0),
            Some(s) => Ok(kernel(s.properties())?.volume),
        }
    }

    /// `[xmin, ymin, zmin, xmax, ymax, zmax]`, all zero for nothing.
    pub fn bbox(&self) -> Result<[f64; 6]> {
        match self.live() {
            None => Ok([0.0; 6]),
            Some(s) => Ok(kernel(s.bounding_box())?.map_or([0.0; 6], |b| {
                [b.min[0], b.min[1], b.min[2], b.max[0], b.max[1], b.max[2]]
            })),
        }
    }

    pub fn size(&self) -> Result<V3> {
        let b = self.bbox()?;
        Ok([b[3] - b[0], b[4] - b[1], b[5] - b[2]])
    }

    pub fn centre(&self) -> Result<V3> {
        let b = self.bbox()?;
        Ok([
            (b[0] + b[3]) / 2.0,
            (b[1] + b[4]) / 2.0,
            (b[2] + b[5]) / 2.0,
        ])
    }

    fn map(&self, f: impl FnOnce(&Shape) -> Result<Shape>) -> Result<Solid> {
        match self.live() {
            None => Ok(Solid::empty()),
            Some(s) => Ok(Solid::of(f(s)?)),
        }
    }

    pub fn translate(&self, x: f64, y: f64, z: f64) -> Result<Solid> {
        self.map(|s| kernel(sf_kernel::translate(s, [x, y, z])))
    }

    /// Move so the centre of the bounding box lands on this point.
    pub fn move_to(&self, x: f64, y: f64, z: f64) -> Result<Solid> {
        let c = self.centre()?;
        self.translate(x - c[0], y - c[1], z - c[2])
    }

    pub fn rotate(&self, about_axis: &Axis, degrees: f64, about: V3) -> Result<Solid> {
        if self.is_empty() || degrees.abs() < 1e-12 {
            return Ok(self.clone());
        }
        let a = axis(about_axis)?;
        self.map(|s| kernel(sf_kernel::rotate(s, about, a, degrees)))
    }

    /// Reflected in a plane through `about`: `"xy"`, `"yz"` or `"xz"`.
    pub fn mirror(&self, plane: &str, about: V3) -> Result<Solid> {
        let (normal, xdir) = match plane.to_lowercase().as_str() {
            "xy" | "yx" => ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
            "yz" | "zy" => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            "xz" | "zx" => ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
            _ => return Err("a mirror plane is 'xy', 'yz' or 'xz'".to_owned()),
        };
        self.map(|s| kernel(sf_kernel::mirror(s, about, normal, xdir)))
    }

    pub fn scale(&self, factor: f64, about: V3) -> Result<Solid> {
        self.map(|s| kernel(sf_kernel::scale(s, factor, about)))
    }

    fn pair(&self, other: &Solid, op: BoolOp) -> Result<Solid> {
        if self.is_empty() {
            return Ok(if op == BoolOp::Join {
                other.clone()
            } else {
                Solid::empty()
            });
        }
        let Some(tool) = other.live() else {
            return Ok(self.clone());
        };
        let base = self.live().expect("not empty");
        Ok(Solid::of(kernel(sf_kernel::boolean(base, tool, op))?))
    }

    pub fn join(&self, other: &Solid) -> Result<Solid> {
        self.pair(other, BoolOp::Join)
    }

    pub fn cut(&self, other: &Solid) -> Result<Solid> {
        self.pair(other, BoolOp::Cut)
    }

    pub fn common(&self, other: &Solid) -> Result<Solid> {
        self.pair(other, BoolOp::Intersect)
    }

    fn all_edges(shape: &Shape) -> Vec<usize> {
        (0..shape.count(Kind::Edge)).collect()
    }

    /// Round every edge. Fails, loudly, if the radius does not fit.
    pub fn fillet(&self, radius: f64) -> Result<Solid> {
        self.map(|s| {
            sf_kernel::fillet(s, &Self::all_edges(s), radius)
                .map_err(|e| format!("a fillet of {} would not fit: {e}", g(radius)))
        })
    }

    pub fn chamfer(&self, distance: f64) -> Result<Solid> {
        self.map(|s| {
            sf_kernel::chamfer(s, &Self::all_edges(s), distance)
                .map_err(|e| format!("a chamfer of {} would not fit: {e}", g(distance)))
        })
    }

    /// This, then `count - 1` more copies each (x, y, z) further on.
    pub fn repeat(&self, count: i64, x: f64, y: f64, z: f64) -> Result<Solid> {
        let n = count.max(1);
        if n > MAX_COPIES {
            return Err(format!(
                "{n} copies are more than a script may make ({MAX_COPIES})"
            ));
        }
        let mut copies = Vec::new();
        for i in 0..n {
            let k = i as f64;
            copies.push(self.translate(k * x, k * y, k * z)?);
        }
        union(&copies)
    }

    /// Copies spaced round an axis. A full turn does not double up.
    pub fn repeat_around(
        &self,
        count: i64,
        about_axis: &Axis,
        degrees: f64,
        about: V3,
    ) -> Result<Solid> {
        let n = count.max(1);
        if n > MAX_COPIES {
            return Err(format!(
                "{n} copies are more than a script may make ({MAX_COPIES})"
            ));
        }
        let full = (degrees.abs() - 360.0).abs() < 1e-9;
        let step = degrees / if full { n } else { (n - 1).max(1) } as f64;
        let mut copies = Vec::new();
        for i in 0..n {
            copies.push(self.rotate(about_axis, i as f64 * step, about)?);
        }
        union(&copies)
    }
}

/// Everything given, as one solid.
pub fn union(solids: &[Solid]) -> Result<Solid> {
    let shapes: Vec<&Shape> = solids.iter().filter_map(Solid::live).collect();
    if shapes.is_empty() {
        return Ok(Solid::empty());
    }
    Ok(sf_kernel::fuse_all(&shapes).map_or_else(Solid::empty, Solid::of))
}

// -- primitives ---------------------------------------------------------------------------------

/// From the origin along +X +Y +Z, or about it if centred.
pub fn box_(x: f64, y: f64, z: f64, centered: bool) -> Result<Solid> {
    Ok(Solid::of(kernel(sf_kernel::box_shape(
        x, y, z, [0.0; 3], centered,
    ))?))
}

/// Standing on the origin, pointing along the axis.
pub fn cylinder(radius: f64, height: f64, a: &Axis) -> Result<Solid> {
    Ok(Solid::of(kernel(sf_kernel::cylinder(
        radius,
        height,
        [0.0; 3],
        axis(a)?,
    ))?))
}

pub fn cone(bottom: f64, top: f64, height: f64, a: &Axis) -> Result<Solid> {
    Ok(Solid::of(kernel(sf_kernel::cone(
        bottom,
        top,
        height,
        [0.0; 3],
        axis(a)?,
    ))?))
}

pub fn sphere(radius: f64) -> Result<Solid> {
    Ok(Solid::of(kernel(sf_kernel::sphere(radius, [0.0; 3]))?))
}

pub fn torus(ring: f64, tube: f64, a: &Axis) -> Result<Solid> {
    Ok(Solid::of(kernel(sf_kernel::torus(
        ring,
        tube,
        [0.0; 3],
        axis(a)?,
    ))?))
}

/// A pipe: a cylinder with a cylinder taken out of it.
pub fn tube(outer: f64, inner: f64, height: f64, a: &Axis) -> Result<Solid> {
    if inner >= outer {
        return Err("a tube's inner radius must be smaller than its outer one".to_owned());
    }
    cylinder(outer, height, a)?.cut(&cylinder(inner, height, a)?)
}

fn span(start: V3, end: V3) -> Result<(V3, V3, f64)> {
    let along = sub(end, start);
    let length = dot(along, along).sqrt();
    if length < 1e-9 {
        return Err("the two ends are the same point".to_owned());
    }
    Ok((start, along, length))
}

/// A round bar from one point to another: balusters, pins, braces.
pub fn rod(start: V3, end: V3, radius: f64) -> Result<Solid> {
    let (a, along, length) = span(start, end)?;
    let shape = kernel(sf_kernel::cylinder(
        radius,
        length,
        [0.0; 3],
        [0.0, 0.0, 1.0],
    ))?;
    Ok(Solid::of(placed(&shape, a, along)?))
}

/// A square bar from one point to another, centred on the line. Its height stands up wherever
/// the line lets it, so a stringer running up a stair stays upright.
pub fn beam(start: V3, end: V3, width: f64, height: f64) -> Result<Solid> {
    let (a, along, length) = span(start, end)?;
    let shape = kernel(sf_kernel::box_shape(
        width,
        height,
        length,
        [-width / 2.0, -height / 2.0, 0.0],
        false,
    ))?;
    Ok(Solid::of(placed(&shape, a, along)?))
}

// -- profiles -----------------------------------------------------------------------------------

/// A flat outline on XY, about the origin, waiting to become a solid.
#[derive(Debug, Clone)]
pub struct Profile {
    pub wire: Shape,
    pub label: &'static str,
}

impl Profile {
    fn face(&self) -> Result<Shape> {
        sf_kernel::face_of_wire(&self.wire)
            .map_err(|_| format!("{} is not a closed outline", self.label))
    }

    /// Up the Z axis, from XY.
    pub fn extrude(&self, height: f64, taper: f64) -> Result<Solid> {
        let face = self.face()?;
        let shape = if taper.abs() > 1e-9 {
            sf_kernel::extrude_tapered(&face, [0.0, 0.0, 1.0], height, taper)
        } else {
            sf_kernel::extrude(&face, [0.0, 0.0, 1.0], height)
        };
        Ok(Solid::of(kernel(shape)?))
    }

    /// Round an axis through the origin. Draw the profile beside it.
    pub fn revolve(&self, degrees: f64, a: &Axis) -> Result<Solid> {
        let face = self.face()?;
        Ok(Solid::of(kernel(sf_kernel::revolve(
            &face,
            [0.0; 3],
            axis(a)?,
            degrees,
        ))?))
    }

    /// Along a path, the profile carried to its start and turned to it.
    pub fn sweep(&self, along: &PathLine) -> Result<Solid> {
        let face = self.face()?;
        let moved = placed(&face, along.start, along.first_tangent)?;
        let wires = kernel(moved.subs(Kind::Wire))?;
        let Some(wire) = wires.first() else {
            return Err("the profile has no outline to sweep".to_owned());
        };
        sf_kernel::sweep_pipe(wire, &along.wire).map(Solid::of).map_err(|_| {
            "the sweep failed; a path with a corner sharper than the profile is wide usually does that, so try a bigger corner radius"
                .to_owned()
        })
    }

    pub fn translate(&self, x: f64, y: f64) -> Result<Profile> {
        Ok(Profile {
            wire: kernel(sf_kernel::translate(&self.wire, [x, y, 0.0]))?,
            label: self.label,
        })
    }
}

pub fn circle(radius: f64) -> Result<Profile> {
    if radius <= 0.0 {
        return Err("a circle needs a positive radius".to_owned());
    }
    Ok(Profile {
        wire: kernel(sf_kernel::circle_wire([0.0; 3], [0.0, 0.0, 1.0], radius))?,
        label: "circle",
    })
}

/// A closed outline through (x, y) points, in order.
pub fn polygon(points: &[[f64; 2]]) -> Result<Profile> {
    if points.len() < 3 {
        return Err("a polygon needs three points at least".to_owned());
    }
    if points.len() > MAX_POINTS {
        return Err(format!(
            "{} points are more than a script may use ({MAX_POINTS})",
            points.len()
        ));
    }
    let pts: Vec<V3> = points.iter().map(|p| [p[0], p[1], 0.0]).collect();
    Ok(Profile {
        wire: sf_kernel::polyline_wire(&pts, true)
            .map_err(|_| "those points do not make a polygon".to_owned())?,
        label: "polygon",
    })
}

pub fn rect(width: f64, height: f64, centered: bool) -> Result<Profile> {
    if width <= 0.0 || height <= 0.0 {
        return Err("a rectangle needs a positive width and height".to_owned());
    }
    let (x0, y0) = if centered {
        (-width / 2.0, -height / 2.0)
    } else {
        (0.0, 0.0)
    };
    polygon(&[
        [x0, y0],
        [x0 + width, y0],
        [x0 + width, y0 + height],
        [x0, y0 + height],
    ])
}

/// A regular polygon, corners on a circle of that radius.
pub fn regular(sides: i64, radius: f64) -> Result<Profile> {
    if sides < 3 {
        return Err("a regular polygon has three sides at least".to_owned());
    }
    if usize::try_from(sides).is_ok_and(|n| n > MAX_POINTS) {
        return Err(format!(
            "{sides} sides are more than a script may use ({MAX_POINTS})"
        ));
    }
    let n = sides as f64;
    let pts: Vec<[f64; 2]> = (0..sides)
        .map(|i| {
            let a = 2.0 * std::f64::consts::PI * i as f64 / n;
            [radius * a.cos(), radius * a.sin()]
        })
        .collect();
    polygon(&pts)
}

// -- paths --------------------------------------------------------------------------------------

/// A line through space, for a sweep to follow.
#[derive(Debug, Clone)]
pub struct PathLine {
    pub wire: Shape,
    pub start: V3,
    pub first_tangent: V3,
}

fn segment(a: V3, b: V3) -> Result<Shape> {
    kernel(sf_kernel::line_edge(a, b))
}

fn arc_through(a: V3, m: V3, b: V3) -> Result<Shape> {
    kernel(sf_kernel::arc_edge(a, m, b))
}

/// The middle of a circular bend from a to b round the corner.
fn mid_of_bend(a: V3, corner: V3, b: V3) -> V3 {
    let chord_mid = mul(add(a, b), 0.5);
    let towards = sub(corner, chord_mid);
    let reach = dot(towards, towards).sqrt();
    if reach < 1e-9 {
        return chord_mid;
    }
    let half_chord = dist(a, b) / 2.0;
    // the arc is tangent to both legs at a and b; its middle sits between the chord and the
    // corner, at the circle's own sagitta
    let leg = dist(a, corner);
    let radius = leg * half_chord / (leg * leg - half_chord.powi(2)).max(1e-18).sqrt().max(1e-9);
    let sagitta = radius - (radius * radius - half_chord.powi(2)).max(0.0).sqrt();
    let u = [towards[0] / reach, towards[1] / reach, towards[2] / reach];
    add(chord_mid, mul(u, sagitta))
}

/// Straight legs through (x, y, z) points, rounded at the corners with `corner` as the radius.
pub fn path(points: &[V3], corner: f64) -> Result<PathLine> {
    if points.len() < 2 {
        return Err("a path needs two points at least".to_owned());
    }
    if points.len() > MAX_POINTS {
        return Err(format!(
            "{} points are more than a script may use ({MAX_POINTS})",
            points.len()
        ));
    }
    let mut edges: Vec<Shape> = Vec::new();
    let mut cursor = points[0];
    for i in 1..points.len() {
        let here = points[i];
        let last = i == points.len() - 1;
        if last || corner <= 0.0 {
            edges.push(segment(cursor, here)?);
            cursor = here;
            continue;
        }
        let next = points[i + 1];
        let incoming = unit(sub(here, cursor))?;
        let outgoing = unit(sub(next, here))?;
        let turn = dot(incoming, outgoing).clamp(-1.0, 1.0).acos();
        if turn < 1e-6 {
            edges.push(segment(cursor, here)?);
            cursor = here;
            continue;
        }
        // how far back from the corner the arc starts
        let back = corner * (turn / 2.0).tan();
        let room = dist(cursor, here).min(dist(here, next));
        let back = back.min(room * 0.49);
        let a = sub(here, mul(incoming, back));
        let b = add(here, mul(outgoing, back));
        edges.push(segment(cursor, a)?);
        edges.push(arc_through(a, mid_of_bend(a, here, b), b)?);
        cursor = b;
    }
    let refs: Vec<&Shape> = edges.iter().collect();
    let wire = sf_kernel::wire_of(&refs)
        .map_err(|_| "those points do not make a continuous path".to_owned())?;
    Ok(PathLine {
        wire,
        start: points[0],
        first_tangent: unit(sub(points[1], points[0]))?,
    })
}

/// A circular arc through three points.
pub fn arc(start: V3, middle: V3, end: V3) -> Result<PathLine> {
    let edge = arc_through(start, middle, end)?;
    Ok(PathLine {
        wire: kernel(sf_kernel::wire_of(&[&edge]))?,
        start,
        first_tangent: unit(sub(middle, start))?,
    })
}

/// Round the Z axis and up it: a spiral stair's handrail, for one.
pub fn helix(radius: f64, pitch: f64, height: f64) -> Result<PathLine> {
    if radius <= 0.0 || pitch <= 0.0 || height <= 0.0 {
        return Err("a helix needs a positive radius, pitch and height".to_owned());
    }
    if height / pitch > 1000.0 {
        return Err("a helix of more than 1000 turns is more than a script may make".to_owned());
    }
    Ok(PathLine {
        wire: kernel(sf_kernel::helix_wire(radius, pitch, height))?,
        start: [radius, 0.0, 0.0],
        first_tangent: unit([0.0, 2.0 * std::f64::consts::PI * radius, pitch])?,
    })
}
