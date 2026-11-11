//! Triangles and lines for drawing a shape.
//!
//! The mesh is made with the quality the old viewport always asked for: a
//! deviation of 0.08 per cent of the body's largest side and no more than 8
//! degrees between neighbouring facets. It is made once per body and stays on
//! the shape, so asking again costs nothing.

use crate::error::KernelError;
use crate::ffi;
use crate::shape::{Kind, Shape};

/// The triangles of one face, in world coordinates, wound outwards.
#[derive(Debug, Clone, PartialEq)]
pub struct FaceMesh {
    /// How far the mesh strays from the surface, as the mesher reports it.
    pub deflection: f64,
    /// x, y, z for each node.
    pub positions: Vec<f64>,
    /// A unit normal for each node, same layout.
    pub normals: Vec<f64>,
    /// Three node numbers per triangle, counted from zero.
    pub indices: Vec<u32>,
}

impl FaceMesh {
    pub fn node_count(&self) -> usize {
        self.positions.len() / 3
    }

    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    fn node(&self, i: u32) -> [f64; 3] {
        let k = i as usize * 3;
        [
            self.positions[k],
            self.positions[k + 1],
            self.positions[k + 2],
        ]
    }

    /// Every triangle as three corners.
    pub fn triangles(&self) -> impl Iterator<Item = [[f64; 3]; 3]> + '_ {
        self.indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| [self.node(t[0]), self.node(t[1]), self.node(t[2])])
    }
}

/// The mesh of a whole shape: one entry per face, in the order `Shape::faces`
/// lists them. A face that would not triangulate is `None`.
#[derive(Debug, Clone, PartialEq)]
pub struct Mesh {
    pub faces: Vec<Option<FaceMesh>>,
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Mesh {
    fn meshed(&self) -> impl Iterator<Item = &FaceMesh> {
        self.faces.iter().flatten()
    }

    pub fn triangle_count(&self) -> usize {
        self.meshed().map(FaceMesh::triangle_count).sum()
    }

    pub fn node_count(&self) -> usize {
        self.meshed().map(FaceMesh::node_count).sum()
    }

    /// Sum of the triangle areas.
    pub fn area(&self) -> f64 {
        self.meshed()
            .flat_map(FaceMesh::triangles)
            .map(|[a, b, c]| {
                let n = cross(sub(b, a), sub(c, a));
                0.5 * dot(n, n).sqrt()
            })
            .sum()
    }

    /// Volume enclosed by the triangles, by the divergence theorem. For a closed
    /// solid with every face wound outwards this is the solid's volume; a wrong
    /// winding on any face shows up as a wrong number.
    pub fn signed_volume(&self) -> f64 {
        self.meshed()
            .flat_map(FaceMesh::triangles)
            .map(|[a, b, c]| dot(a, cross(b, c)) / 6.0)
            .sum()
    }

    /// The worst deviation any face reports.
    pub fn max_deflection(&self) -> f64 {
        self.meshed().map(|f| f.deflection).fold(0.0, f64::max)
    }
}

/// How far a facet may stray from the surface for this body: 0.08 per cent of
/// its largest side. Taken from the body as modelled, not as placed, so every
/// copy of a part asks for the same mesh.
pub fn deflection(shape: &Shape) -> f64 {
    ffi::mesh_deflection(shape.raw())
}

/// Mesh a body for drawing, if it is not already. `tolerance` of `None` takes
/// [`deflection`]. True when at least one face took a mesh; a face that will not
/// mesh stays unmeshed, whoever tries. Faces that already have a fine enough
/// mesh are left alone.
pub fn mesh(shape: &Shape, tolerance: Option<f64>) -> Result<bool, KernelError> {
    Ok(ffi::mesh_shape(shape.raw(), tolerance.unwrap_or(0.0))?)
}

/// Mesh the shape if needed and collect the triangles, one entry per face.
pub fn mesh_data(shape: &Shape, tolerance: Option<f64>) -> Result<Mesh, KernelError> {
    mesh(shape, tolerance)?;
    let mut faces = Vec::new();
    for i in 0..shape.count(Kind::Face) {
        let f = ffi::face_mesh(shape.raw(), i)?;
        faces.push(f.meshed.then_some(FaceMesh {
            deflection: f.deflection,
            positions: f.positions,
            normals: f.normals,
            indices: f.indices,
        }));
    }
    Ok(Mesh { faces })
}

/// The edges as lines, one per edge in the order `Shape::edges` lists them.
/// Straight edges are two points; curves have as many as the deviation needs.
/// An edge that is only a point on a surface gives no points.
pub fn edge_lines(shape: &Shape, deflection: f64) -> Result<Vec<Vec<[f64; 3]>>, KernelError> {
    (0..shape.count(Kind::Edge))
        .map(|i| {
            let flat = ffi::edge_polyline(shape.raw(), i, deflection)?;
            Ok(flat.as_chunks::<3>().0.to_vec())
        })
        .collect()
}
