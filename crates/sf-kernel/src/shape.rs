//! A shape and everything that can be asked of it without changing it.

use cxx::UniquePtr;

use crate::error::KernelError;
use crate::ffi;

/// What kind of shape this is, numbered as OpenCASCADE numbers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Compound = 0,
    CompSolid = 1,
    Solid = 2,
    Shell = 3,
    Face = 4,
    Wire = 5,
    Edge = 6,
    Vertex = 7,
}

impl Kind {
    fn from_code(code: i32) -> Option<Kind> {
        Some(match code {
            0 => Kind::Compound,
            1 => Kind::CompSolid,
            2 => Kind::Solid,
            3 => Kind::Shell,
            4 => Kind::Face,
            5 => Kind::Wire,
            6 => Kind::Edge,
            7 => Kind::Vertex,
            _ => return None,
        })
    }
}

/// An axis-aligned box. OpenCASCADE grows it by the shape's tolerance, so a
/// box of 10 can read 10.0000002; that is what the old app showed too.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BBox {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl BBox {
    pub fn size(&self) -> [f64; 3] {
        [
            self.max[0] - self.min[0],
            self.max[1] - self.min[1],
            self.max[2] - self.min[2],
        ]
    }
}

/// Size and counts of a shape, measured the way the old kernel measured them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Properties {
    pub volume: f64,
    pub area: f64,
    pub centre: [f64; 3],
    /// `None` when the shape has no extent.
    pub bbox: Option<BBox>,
    pub faces: usize,
    pub edges: usize,
    pub vertices: usize,
    pub solids: usize,
}

/// What kind of curve an edge is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeKind {
    Line,
    /// A circle or an arc of one.
    Circle,
    Other,
}

/// An edge described for flattening: ends, and for a circle its centre, axis and
/// radius; for any curve that is not a line, points along it.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeGeometry {
    pub kind: EdgeKind,
    pub first: [f64; 3],
    pub last: [f64; 3],
    pub centre: [f64; 3],
    pub axis: [f64; 3],
    pub radius: f64,
    pub first_parameter: f64,
    pub last_parameter: f64,
    pub samples: Vec<[f64; 3]>,
}

/// What kind of curve an edge lies on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurveType {
    Line,
    Circle,
    Ellipse,
    Hyperbola,
    Parabola,
    Bezier,
    BSpline,
    Offset,
    Other,
}

impl CurveType {
    /// A name that stays the same: what a document keeps.
    pub fn as_str(self) -> &'static str {
        match self {
            CurveType::Line => "line",
            CurveType::Circle => "circle",
            CurveType::Ellipse => "ellipse",
            CurveType::Hyperbola => "hyperbola",
            CurveType::Parabola => "parabola",
            CurveType::Bezier => "bezier",
            CurveType::BSpline => "bspline",
            CurveType::Offset => "offset",
            CurveType::Other => "other",
        }
    }

    pub fn parse(text: &str) -> Option<CurveType> {
        [
            CurveType::Line,
            CurveType::Circle,
            CurveType::Ellipse,
            CurveType::Hyperbola,
            CurveType::Parabola,
            CurveType::Bezier,
            CurveType::BSpline,
            CurveType::Offset,
            CurveType::Other,
        ]
        .into_iter()
        .find(|c| c.as_str() == text)
    }
}

/// What kind of surface a face lies on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceType {
    Plane,
    Cylinder,
    Cone,
    Sphere,
    Torus,
    Bezier,
    BSpline,
    Revolution,
    Extrusion,
    Offset,
    Other,
}

impl SurfaceType {
    pub fn as_str(self) -> &'static str {
        match self {
            SurfaceType::Plane => "plane",
            SurfaceType::Cylinder => "cylinder",
            SurfaceType::Cone => "cone",
            SurfaceType::Sphere => "sphere",
            SurfaceType::Torus => "torus",
            SurfaceType::Bezier => "bezier",
            SurfaceType::BSpline => "bspline",
            SurfaceType::Revolution => "revolution",
            SurfaceType::Extrusion => "extrusion",
            SurfaceType::Offset => "offset",
            SurfaceType::Other => "other",
        }
    }

    pub fn parse(text: &str) -> Option<SurfaceType> {
        [
            SurfaceType::Plane,
            SurfaceType::Cylinder,
            SurfaceType::Cone,
            SurfaceType::Sphere,
            SurfaceType::Torus,
            SurfaceType::Bezier,
            SurfaceType::BSpline,
            SurfaceType::Revolution,
            SurfaceType::Extrusion,
            SurfaceType::Offset,
            SurfaceType::Other,
        ]
        .into_iter()
        .find(|c| c.as_str() == text)
    }
}

/// The shape of a face's surface, with what it takes to say where it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SurfaceGeometry {
    /// `normal` is the surface's own, which may point into the part; see
    /// [`Shape::is_reversed`].
    Plane {
        origin: [f64; 3],
        normal: [f64; 3],
        xdir: [f64; 3],
    },
    Cylinder {
        origin: [f64; 3],
        axis: [f64; 3],
        radius: f64,
    },
    /// `ref_radius` is the radius at `origin`, along the axis; `half_angle` in radians.
    Cone {
        origin: [f64; 3],
        axis: [f64; 3],
        ref_radius: f64,
        half_angle: f64,
    },
    Sphere {
        centre: [f64; 3],
        radius: f64,
    },
    Torus {
        centre: [f64; 3],
        axis: [f64; 3],
        major: f64,
        minor: f64,
    },
    /// Any other kind of surface; see [`Shape::surface_type`].
    Other,
}

/// A plane as a surface carries it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FramePlane {
    pub origin: [f64; 3],
    pub normal: [f64; 3],
    pub xdir: [f64; 3],
}

/// One OpenCASCADE shape. Cloning is cheap: it copies a reference, not geometry.
pub struct Shape {
    pub(crate) inner: UniquePtr<ffi::Shape>,
}

fn bbox_of(b: ffi::BBox) -> Option<BBox> {
    (!b.empty).then_some(BBox {
        min: [b.min.x, b.min.y, b.min.z],
        max: [b.max.x, b.max.y, b.max.z],
    })
}

impl Shape {
    pub(crate) fn from_ptr(inner: UniquePtr<ffi::Shape>) -> Shape {
        Shape { inner }
    }

    pub(crate) fn raw(&self) -> &ffi::Shape {
        self.inner.as_ref().expect("a Shape always holds a handle")
    }

    /// A shape with nothing in it.
    pub fn null() -> Shape {
        Shape::from_ptr(ffi::shape_null())
    }

    pub fn is_null(&self) -> bool {
        ffi::is_null(self.raw())
    }

    /// Whether two shapes are the same geometry, not merely equal-looking. A
    /// compound is compared by what it holds, one level down.
    pub fn same_as(&self, other: &Shape) -> bool {
        ffi::same_shape(self.raw(), other.raw())
    }

    pub fn kind(&self) -> Option<Kind> {
        Kind::from_code(ffi::shape_type(self.raw()))
    }

    /// Number of distinct sub-shapes of one kind.
    pub fn count(&self, kind: Kind) -> usize {
        ffi::count_sub(self.raw(), kind as i32)
    }

    /// The `index`-th sub-shape of a kind, in first-met order. The order is
    /// stable for a given shape, and is what naming relies on.
    pub fn sub(&self, kind: Kind, index: usize) -> Result<Shape, KernelError> {
        Ok(Shape::from_ptr(ffi::sub_shape(
            self.raw(),
            kind as i32,
            index,
        )?))
    }

    pub fn subs(&self, kind: Kind) -> Result<Vec<Shape>, KernelError> {
        (0..self.count(kind)).map(|i| self.sub(kind, i)).collect()
    }

    pub fn faces(&self) -> Result<Vec<Shape>, KernelError> {
        self.subs(Kind::Face)
    }

    pub fn edges(&self) -> Result<Vec<Shape>, KernelError> {
        self.subs(Kind::Edge)
    }

    pub fn vertices(&self) -> Result<Vec<Shape>, KernelError> {
        self.subs(Kind::Vertex)
    }

    pub fn solids(&self) -> Result<Vec<Shape>, KernelError> {
        self.subs(Kind::Solid)
    }

    /// Separate pieces: compounds opened up, down to what is in them.
    pub fn pieces(&self) -> Vec<Shape> {
        let list = ffi::pieces(self.raw());
        let Some(list) = list.as_ref() else {
            return vec![];
        };
        (0..ffi::list_len(list))
            .filter_map(|i| ffi::list_get(list, i).ok())
            .map(Shape::from_ptr)
            .collect()
    }

    /// Whether OpenCASCADE's own checker accepts the shape.
    pub fn is_valid(&self) -> bool {
        ffi::is_valid_shape(self.raw())
    }

    pub fn properties(&self) -> Result<Properties, KernelError> {
        let p = ffi::measure(self.raw())?;
        Ok(Properties {
            volume: p.volume,
            area: p.area,
            centre: [p.centre.x, p.centre.y, p.centre.z],
            bbox: bbox_of(p.bbox),
            faces: p.faces,
            edges: p.edges,
            vertices: p.vertices,
            solids: p.solids,
        })
    }

    pub fn bounding_box(&self) -> Result<Option<BBox>, KernelError> {
        Ok(bbox_of(ffi::bounding_box(self.raw())?))
    }

    /// Area of a face (or of any shape with surfaces).
    pub fn area(&self) -> Result<f64, KernelError> {
        Ok(ffi::face_area(self.raw())?)
    }

    /// Length of an edge.
    pub fn length(&self) -> Result<f64, KernelError> {
        Ok(ffi::edge_length(self.raw())?)
    }

    /// Geometric centre of a sub-shape, used for naming: the point for a
    /// vertex, the centre of the length for an edge, of the area otherwise.
    pub fn centre(&self) -> Result<[f64; 3], KernelError> {
        let c = ffi::shape_centre(self.raw())?;
        Ok([c.x, c.y, c.z])
    }

    /// Whether a point of this face's plane lies on the face. An error for a
    /// shape that is not a face on a plane.
    pub fn contains_point(&self, point: [f64; 3]) -> Result<bool, KernelError> {
        Ok(ffi::face_contains(
            self.raw(),
            point[0],
            point[1],
            point[2],
        )?)
    }

    /// A point that really lies on this face, found by looking over it. A
    /// crescent's centre of mass is outside it; this is not. `None` when none
    /// was found.
    pub fn interior_point(&self) -> Result<Option<[f64; 3]>, KernelError> {
        let f = ffi::face_interior_point(self.raw())?;
        Ok(f.found.then_some([f.point.x, f.point.y, f.point.z]))
    }

    /// The plane a flat face lies in: origin, normal and X direction as the
    /// surface carries them. `None` when the face is not flat.
    pub fn face_plane(&self) -> Result<Option<FramePlane>, KernelError> {
        let f = ffi::face_plane(self.raw())?;
        let v = |p: ffi::Vec3| [p.x, p.y, p.z];
        Ok(f.found.then(|| FramePlane {
            origin: v(f.origin),
            normal: v(f.normal),
            xdir: v(f.xdir),
        }))
    }

    /// The kind of curve an edge lies on.
    pub fn curve_type(&self) -> Result<CurveType, KernelError> {
        Ok(match ffi::curve_type(self.raw())? {
            0 => CurveType::Line,
            1 => CurveType::Circle,
            2 => CurveType::Ellipse,
            3 => CurveType::Hyperbola,
            4 => CurveType::Parabola,
            5 => CurveType::Bezier,
            6 => CurveType::BSpline,
            7 => CurveType::Offset,
            _ => CurveType::Other,
        })
    }

    /// The kind of surface a face lies on.
    pub fn surface_type(&self) -> Result<SurfaceType, KernelError> {
        Ok(match ffi::surface_type(self.raw())? {
            0 => SurfaceType::Plane,
            1 => SurfaceType::Cylinder,
            2 => SurfaceType::Cone,
            3 => SurfaceType::Sphere,
            4 => SurfaceType::Torus,
            5 => SurfaceType::Bezier,
            6 => SurfaceType::BSpline,
            7 => SurfaceType::Revolution,
            8 => SurfaceType::Extrusion,
            9 => SurfaceType::Offset,
            _ => SurfaceType::Other,
        })
    }

    /// Whether this occurrence of the shape is turned over, which for a face means
    /// its outside is the other side of its surface.
    pub fn is_reversed(&self) -> bool {
        ffi::is_reversed(self.raw())
    }

    /// The shape of the surface a face lies on.
    pub fn surface_geometry(&self) -> Result<SurfaceGeometry, KernelError> {
        let i = ffi::surface_info(self.raw())?;
        let v = |p: ffi::Vec3| [p.x, p.y, p.z];
        Ok(match i.kind {
            0 => SurfaceGeometry::Plane {
                origin: v(i.origin),
                normal: v(i.axis),
                xdir: v(i.xdir),
            },
            1 => SurfaceGeometry::Cylinder {
                origin: v(i.origin),
                axis: v(i.axis),
                radius: i.r1,
            },
            2 => SurfaceGeometry::Cone {
                origin: v(i.origin),
                axis: v(i.axis),
                ref_radius: i.r1,
                half_angle: i.r2,
            },
            3 => SurfaceGeometry::Sphere {
                centre: v(i.origin),
                radius: i.r1,
            },
            4 => SurfaceGeometry::Torus {
                centre: v(i.origin),
                axis: v(i.axis),
                major: i.r1,
                minor: i.r2,
            },
            _ => SurfaceGeometry::Other,
        })
    }

    /// For each edge (in the order of [`Shape::edges`]) the numbers of the faces it
    /// bounds (in the order of [`Shape::faces`]): two for an edge inside a solid's
    /// skin, one for the edge of a sheet.
    pub fn edge_faces(&self) -> Result<Vec<Vec<usize>>, KernelError> {
        let flat = ffi::edge_faces(self.raw())?;
        let mut out = vec![Vec::new()];
        for n in flat {
            if n < 0 {
                out.push(Vec::new());
            } else {
                // a seam runs twice along the same face
                let faces = out.last_mut().expect("starts with one");
                if !faces.contains(&(n as usize)) {
                    faces.push(n as usize);
                }
            }
        }
        out.pop(); // the empty one after the last -1
        Ok(out)
    }

    /// How far a point is from the nearest part of the shape.
    pub fn distance_to(&self, point: [f64; 3]) -> Result<f64, KernelError> {
        Ok(ffi::distance_to_point(
            self.raw(),
            point[0],
            point[1],
            point[2],
        )?)
    }

    /// What an edge is, for flattening it onto a plane.
    pub fn edge_geometry(&self) -> Result<EdgeGeometry, KernelError> {
        self.edge_sampled(0.02, false)
    }

    /// The same, with the points along a curve no further than `deflection` from it. A smooth
    /// curve the first sampler answers with a chord is sampled again, so it keeps its shape.
    pub fn edge_geometry_within(&self, deflection: f64) -> Result<EdgeGeometry, KernelError> {
        self.edge_sampled(deflection, true)
    }

    fn edge_sampled(&self, deflection: f64, refine: bool) -> Result<EdgeGeometry, KernelError> {
        let e = ffi::edge_info(self.raw(), deflection, refine)?;
        let v = |p: ffi::Vec3| [p.x, p.y, p.z];
        Ok(EdgeGeometry {
            kind: match e.kind {
                0 => EdgeKind::Line,
                1 => EdgeKind::Circle,
                _ => EdgeKind::Other,
            },
            first: v(e.first),
            last: v(e.last),
            centre: v(e.centre),
            axis: v(e.axis),
            radius: e.radius,
            first_parameter: e.first_parameter,
            last_parameter: e.last_parameter,
            samples: e.samples.as_chunks::<3>().0.to_vec(),
        })
    }

    /// The shape as BREP text, without its mesh.
    pub fn to_brep(&self) -> Result<String, KernelError> {
        Ok(ffi::write_brep(self.raw())?)
    }

    pub fn from_brep(text: &str) -> Result<Shape, KernelError> {
        Ok(Shape::from_ptr(ffi::read_brep(text)?))
    }
}

impl Clone for Shape {
    fn clone(&self) -> Self {
        Shape::from_ptr(ffi::clone_shape(self.raw()))
    }
}

impl std::fmt::Debug for Shape {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Shape({:?})", self.kind())
    }
}
