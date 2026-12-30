//! Places on a face by their surface parameters (u, v): where a place is, which way is out
//! there, how a point projects onto a face, which faces meet along an edge, and the mesh of a
//! shape with the parameters of its nodes. This is what a skin that hangs on a body needs.

use crate::error::KernelError;
use crate::ffi;
use crate::mesh;
use crate::shape::{Kind, Shape, SurfaceType};

/// A face evaluated at one place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceEval {
    pub point: [f64; 3],
    /// The derivative of the point with respect to u and to v.
    pub du: [f64; 3],
    pub dv: [f64; 3],
    /// The unit normal pointing out of the body (the face's orientation is respected).
    pub normal: [f64; 3],
    /// The surface has no normal of its own here (a pole, a cone tip): the normal was taken a
    /// little way towards the middle of the face.
    pub singular: bool,
}

/// The nearest place of a face to a point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceProjection {
    pub u: f64,
    pub v: f64,
    pub distance: f64,
    /// The nearest point itself.
    pub point: [f64; 3],
}

/// One node of a face mesh: where it is and its place on the face.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UvNode {
    pub point: [f64; 3],
    pub u: f64,
    pub v: f64,
}

/// The mesh of one face with the parameters of its nodes; the triangles are wound outwards.
#[derive(Debug, Clone, PartialEq)]
pub struct UvMesh {
    pub nodes: Vec<UvNode>,
    pub triangles: Vec<[u32; 3]>,
}

fn take<const N: usize>(v: &[f64]) -> Result<[f64; N], KernelError> {
    v.get(..N)
        .and_then(|s| <[f64; N]>::try_from(s).ok())
        .ok_or_else(|| KernelError("the kernel answered with too few numbers".to_owned()))
}

impl Shape {
    /// The bounds of a face's trimmed area in its own parameters: `[umin, umax, vmin, vmax]`.
    pub fn face_uv_bounds(&self) -> Result<[f64; 4], KernelError> {
        take(&ffi::face_uv_bounds(self.raw())?)
    }

    /// The face at (u, v): point, derivatives and outward normal.
    pub fn face_eval(&self, u: f64, v: f64) -> Result<FaceEval, KernelError> {
        let r = ffi::face_eval(self.raw(), u, v)?;
        let a: [f64; 13] = take(&r)?;
        Ok(FaceEval {
            point: [a[0], a[1], a[2]],
            du: [a[3], a[4], a[5]],
            dv: [a[6], a[7], a[8]],
            normal: [a[9], a[10], a[11]],
            singular: a[12] != 0.0,
        })
    }

    /// The point of a face at (u, v).
    pub fn face_point_at(&self, u: f64, v: f64) -> Result<[f64; 3], KernelError> {
        Ok(self.face_eval(u, v)?.point)
    }

    /// The outward unit normal of a face at (u, v).
    pub fn face_normal_at(&self, u: f64, v: f64) -> Result<[f64; 3], KernelError> {
        Ok(self.face_eval(u, v)?.normal)
    }

    /// The nearest place of the (trimmed) face to a point.
    pub fn face_project(&self, point: [f64; 3]) -> Result<FaceProjection, KernelError> {
        let r = ffi::face_project(self.raw(), point[0], point[1], point[2])?;
        let a: [f64; 6] = take(&r)?;
        Ok(FaceProjection {
            u: a[0],
            v: a[1],
            distance: a[2],
            point: [a[3], a[4], a[5]],
        })
    }

    /// [`Shape::face_eval`] at many places at once: the same numbers, place by place, in one
    /// call into the kernel (the face's surface is set up once where that changes no bit of the
    /// answer).
    pub fn face_eval_many(&self, uv: &[[f64; 2]]) -> Result<Vec<FaceEval>, KernelError> {
        let flat: Vec<f64> = uv.iter().flatten().copied().collect();
        let r = ffi::face_eval_many(self.raw(), &flat)?;
        if r.len() != uv.len() * 13 {
            return Err(KernelError(
                "the kernel answered with too few numbers".to_owned(),
            ));
        }
        Ok(r.as_chunks::<13>()
            .0
            .iter()
            .map(|a| FaceEval {
                point: [a[0], a[1], a[2]],
                du: [a[3], a[4], a[5]],
                dv: [a[6], a[7], a[8]],
                normal: [a[9], a[10], a[11]],
                singular: a[12] != 0.0,
            })
            .collect())
    }

    /// [`Shape::face_project`] of many points at once: the same answer point by point, None
    /// where `face_project` fails.
    pub fn face_project_many(
        &self,
        points: &[[f64; 3]],
    ) -> Result<Vec<Option<FaceProjection>>, KernelError> {
        let flat: Vec<f64> = points.iter().flatten().copied().collect();
        let r = ffi::face_project_many(self.raw(), &flat)?;
        if r.len() != points.len() * 6 {
            return Err(KernelError(
                "the kernel answered with too few numbers".to_owned(),
            ));
        }
        Ok(r.as_chunks::<6>()
            .0
            .iter()
            .map(|a| {
                (!a.iter().all(|x| x.is_nan())).then_some(FaceProjection {
                    u: a[0],
                    v: a[1],
                    distance: a[2],
                    point: [a[3], a[4], a[5]],
                })
            })
            .collect())
    }

    /// [`Shape::contains_point`] of many points of a planar face at once (the face's classifier
    /// is made once).
    pub fn face_contains_many(&self, points: &[[f64; 3]]) -> Result<Vec<bool>, KernelError> {
        let flat: Vec<f64> = points.iter().flatten().copied().collect();
        let r = ffi::face_contains_many(self.raw(), &flat)?;
        Ok(r.iter().map(|&b| b != 0).collect())
    }

    /// For many places (u, v) of a face: whether each lies inside the face's trimmed area, not
    /// on its boundary nor outside it, by the face's classifier.
    pub fn face_inside_uv_many(&self, uv: &[[f64; 2]]) -> Result<Vec<bool>, KernelError> {
        let flat: Vec<f64> = uv.iter().flatten().copied().collect();
        let r = ffi::face_inside_uv_many(self.raw(), &flat)?;
        Ok(r.iter().map(|&b| b != 0).collect())
    }

    /// Whether a face lies on a plane.
    pub fn face_is_planar(&self) -> Result<bool, KernelError> {
        Ok(self.surface_type()? == SurfaceType::Plane)
    }

    /// Whether a face lies on a cylinder.
    pub fn face_is_cylindrical(&self) -> Result<bool, KernelError> {
        Ok(self.surface_type()? == SurfaceType::Cylinder)
    }

    /// For each face (in the order of [`Shape::faces`]) the faces that meet it along an edge,
    /// each with the number of the shared edge (in the order of [`Shape::edges`]), sorted by
    /// face number then edge number. A face that meets itself along a seam does not list itself.
    pub fn face_adjacency(&self) -> Result<Vec<Vec<(usize, usize)>>, KernelError> {
        let mut out = vec![Vec::new(); self.count(Kind::Face)];
        for (edge, faces) in self.edge_faces()?.iter().enumerate() {
            for &a in faces {
                for &b in faces {
                    if a != b {
                        out[a].push((b, edge));
                    }
                }
            }
        }
        for list in &mut out {
            list.sort_unstable();
        }
        Ok(out)
    }

    /// The meshes of all faces (in the order of [`Shape::faces`]) with the parameters of the
    /// nodes, made to `tolerance` (the default of the viewport when `None`). `None` for a
    /// face that would not mesh.
    pub fn uv_meshes(&self, tolerance: Option<f64>) -> Result<Vec<Option<UvMesh>>, KernelError> {
        mesh::mesh(self, tolerance)?;
        let mut out = Vec::new();
        for i in 0..self.count(Kind::Face) {
            let nodes = ffi::face_uv_nodes(self.raw(), i)?;
            let tris = ffi::face_uv_triangles(self.raw(), i)?;
            if nodes.is_empty() || tris.is_empty() {
                out.push(None);
                continue;
            }
            out.push(Some(UvMesh {
                nodes: nodes
                    .as_chunks::<5>()
                    .0
                    .iter()
                    .map(|n| UvNode {
                        point: [n[0], n[1], n[2]],
                        u: n[3],
                        v: n[4],
                    })
                    .collect(),
                triangles: tris.as_chunks::<3>().0.to_vec(),
            }));
        }
        Ok(out)
    }
}
