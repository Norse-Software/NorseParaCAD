//! Where every body stands on the plate: turned by its rotation, dropped so its lowest point is
//! at Z = 0 (or on its raft, [`crate::bottom::lift`] higher), and moved so the middle of its footprint is at its place (or where the automatic
//! layout puts it: a row across the middle of the plate, in the order of the part's bodies, with
//! [`LAYOUT_GAP`] between them). Pure arithmetic on triangle meshes.

use sf_sculpt::export::Mesh;

use crate::model::{BodyPlan, LAYOUT_GAP, M3, Recipe, V3, apply};

/// One body on the plate (`plan.plate` says which plate).
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub plan: BodyPlan,
    /// `p_plate = rotation * p_model + translation`.
    pub rotation: M3,
    pub translation: V3,
    /// The box round the placed body.
    pub min: V3,
    pub max: V3,
    /// Whether its place came from the layout.
    pub auto: bool,
}

impl Placed {
    pub fn point(&self, p: V3) -> V3 {
        let q = apply(&self.rotation, p);
        [
            q[0] + self.translation[0],
            q[1] + self.translation[1],
            q[2] + self.translation[2],
        ]
    }

    /// The body's mesh as it stands on the plate.
    pub fn mesh(&self, model: &Mesh) -> Mesh {
        Mesh::new(
            model.points.iter().map(|&p| self.point(p)).collect(),
            model.triangles.clone(),
        )
    }

    /// The middle of the footprint.
    pub fn centre(&self) -> [f64; 2] {
        [
            0.5 * (self.min[0] + self.max[0]),
            0.5 * (self.min[1] + self.max[1]),
        ]
    }

    /// The 4 x 4 transform (rows) as a 3MF build item wants it: `m00 m01 m02 m10 ... m32`, for
    /// row vectors (`p' = p M`), so the rotation is written transposed.
    pub fn three_mf_transform(&self) -> [f64; 12] {
        let r = &self.rotation;
        let t = &self.translation;
        [
            r[0][0], r[1][0], r[2][0], r[0][1], r[1][1], r[2][1], r[0][2], r[1][2], r[2][2], t[0],
            t[1], t[2],
        ]
    }
}

/// The box round a mesh after it is turned by `r` (None for a mesh without points).
pub fn turned_box(points: &[V3], r: &M3) -> Option<(V3, V3)> {
    let mut it = points.iter().map(|&p| apply(r, p));
    let first = it.next()?;
    let (mut lo, mut hi) = (first, first);
    for q in it {
        for k in 0..3 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    Some((lo, hi))
}

/// Place the bodies of a part (name and mesh in model coordinates, in the part's order) as the
/// recipe says. Bodies that are left off the plate (`include: false`) or have no points are not
/// in the answer.
pub fn place_all(recipe: &Recipe, bodies: &[(String, Mesh)]) -> Vec<Placed> {
    let mut out: Vec<Placed> = Vec::new();
    let mut auto: Vec<usize> = Vec::new();
    for (name, mesh) in bodies {
        let plan = recipe.plan(name);
        if !plan.include {
            continue;
        }
        let rotation = plan.rotation;
        let Some((lo, hi)) = turned_box(&mesh.points, &rotation) else {
            continue;
        };
        let is_auto = plan.at.is_none();
        let at = plan.at.unwrap_or([0.0, 0.0]);
        // a body on a raft stands on the raft (crate::bottom), else on the plate
        // (a sculpted shape has no raft: rafts are made on the CAD solid)
        // (nor is a scaled body: its meshes are scaled, the solid it would grow on is not)
        let lift = if recipe.sculpt_printed(name).is_some() || plan.scale != 1.0 {
            0.0
        } else {
            crate::bottom::lift(recipe, name)
        };
        let translation = [
            at[0] - 0.5 * (lo[0] + hi[0]),
            at[1] - 0.5 * (lo[1] + hi[1]),
            lift - lo[2],
        ];
        if is_auto {
            auto.push(out.len());
        }
        out.push(Placed {
            plan,
            rotation,
            translation,
            min: [lo[0] + translation[0], lo[1] + translation[1], lift],
            max: [
                hi[0] + translation[0],
                hi[1] + translation[1],
                hi[2] - lo[2] + lift,
            ],
            auto: is_auto,
        });
    }
    // the layout: per plate, a row along X across the middle of that plate's bed
    for number in recipe.plate_numbers() {
        let bed = recipe.bed_of(number);
        let mine: Vec<usize> = auto
            .iter()
            .copied()
            .filter(|&i| out[i].plan.plate == number)
            .collect();
        let widths: Vec<f64> = mine
            .iter()
            .map(|&i| out[i].max[0] - out[i].min[0])
            .collect();
        let total = widths.iter().sum::<f64>() + LAYOUT_GAP * (mine.len().saturating_sub(1)) as f64;
        let mut x = 0.5 * bed.width - 0.5 * total;
        let y = 0.5 * bed.depth;
        for (k, &i) in mine.iter().enumerate() {
            let target = [x + 0.5 * widths[k], y];
            let c = out[i].centre();
            let (dx, dy) = (target[0] - c[0], target[1] - c[1]);
            let p = &mut out[i];
            p.translation[0] += dx;
            p.translation[1] += dy;
            p.min[0] += dx;
            p.max[0] += dx;
            p.min[1] += dy;
            p.max[1] += dy;
            x += widths[k] + LAYOUT_GAP;
        }
    }
    out
}
