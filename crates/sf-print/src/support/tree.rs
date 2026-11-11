//! Tree support (roadmap F16.8, the pre-slicer specification, section 3.6, F16.10f): the plain, quick kind for
//! prints where a branching support is good enough. One tree holds the model up at a few
//! contact points (kept as points of the body as modelled, so it follows the model) and is
//! made of:
//!
//! * a **foot** on the plate (a round slab, `foot_diameter`, `foot_height`);
//! * a **trunk**: a round post from the foot up to the merge point;
//! * a **hub** at the merge point: a short round slab (`hub_height`) where the branches meet;
//! * per contact a **branch** from the hub up to the contact, leaning at most `branch_angle`
//!   from the vertical (round, `branch_diameter`; its cross-section is level, so it is a leaning
//!   cylinder), ending in a cone (`tip_length`) to the tip (`tip_diameter`) that stops the gap
//!   under the model.
//!
//! The merge point is as high as the leaning limit allows for the branch that reaches furthest.
//! Every branch keeps the gap from the model (its tip is lowered by halving the step until it
//! does), the trunk, hub and foot too; a branch that cannot, or that would come within 0.1 mm
//! of another, is left out and said. All pieces share their corner points, so a tree is one
//! closed surface.

use serde::{Deserialize, Serialize};
use sf_sculpt::export::Mesh;

use super::build::{Built, POST_SEGMENTS, ROUND_SEGMENTS, Status, plate_xy, search};
use super::clearance::Model;
use super::columns::BED;
use super::geom::{self, V2};
use super::mesh::{Builder, Foot};
use super::model::{Size, Support};
use crate::model::V3;
use crate::place::Placed;

/// The most contacts one tree holds.
pub const MAX_CONTACTS: usize = 12;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tree {
    /// Where it holds the model up: points of the body as modelled (the first is the anchor).
    pub contacts: Vec<V3>,
    pub branch_diameter: f64,
    pub tip_diameter: f64,
    pub tip_length: f64,
    pub trunk_diameter: f64,
    pub foot_diameter: f64,
    pub foot_height: f64,
    pub hub_height: f64,
    /// The most a branch leans from the vertical, degrees.
    pub branch_angle: f64,
}

impl Default for Tree {
    fn default() -> Self {
        Tree {
            contacts: Vec::new(),
            branch_diameter: 2.0,
            tip_diameter: 0.8,
            tip_length: 1.5,
            trunk_diameter: 4.0,
            foot_diameter: 10.0,
            foot_height: 0.5,
            hub_height: 1.0,
            branch_angle: 40.0,
        }
    }
}

fn size(name: &'static str, value: f64, min: f64, max: f64) -> Size {
    Size {
        name,
        value,
        min,
        max,
        recommended: None,
    }
}

impl Tree {
    pub fn sizes(&self) -> Vec<Size> {
        vec![
            size("branch_diameter", self.branch_diameter, 0.6, 10.0),
            size("tip_diameter", self.tip_diameter, 0.2, 10.0),
            size("tip_length", self.tip_length, 0.0, 10.0),
            size("trunk_diameter", self.trunk_diameter, 1.0, 20.0),
            size("foot_diameter", self.foot_diameter, 2.0, 40.0),
            size("foot_height", self.foot_height, 0.2, 3.0),
            size("hub_height", self.hub_height, 0.4, 5.0),
            size("branch_angle", self.branch_angle, 0.0, 60.0),
        ]
    }

    pub fn set(&mut self, name: &str) -> Option<&mut f64> {
        Some(match name {
            "branch_diameter" => &mut self.branch_diameter,
            "tip_diameter" => &mut self.tip_diameter,
            "tip_length" => &mut self.tip_length,
            "trunk_diameter" => &mut self.trunk_diameter,
            "foot_diameter" => &mut self.foot_diameter,
            "foot_height" => &mut self.foot_height,
            "hub_height" => &mut self.hub_height,
            "branch_angle" => &mut self.branch_angle,
            _ => return None,
        })
    }

    pub fn validate(&self, who: &str) -> Result<(), String> {
        if self.contacts.len() > MAX_CONTACTS {
            return Err(format!(
                "{who}: a tree holds at most {MAX_CONTACTS} contacts, not {}",
                self.contacts.len()
            ));
        }
        if self.contacts.iter().flatten().any(|v| !v.is_finite()) {
            return Err(format!("{who}: a contact is not a number"));
        }
        if self.tip_diameter > self.branch_diameter {
            return Err(format!(
                "{who}: the tip ({} mm) must not be wider than the branch ({} mm)",
                self.tip_diameter, self.branch_diameter
            ));
        }
        if self.foot_diameter < self.trunk_diameter + 1.0 {
            return Err(format!(
                "{who}: the foot ({} mm) must be at least 1 mm wider than the trunk ({} mm)",
                self.foot_diameter, self.trunk_diameter
            ));
        }
        Ok(())
    }
}

/// Where the branches stand on the hub, round its middle `c`, for contacts at `to` (plate
/// x, y): a contact nearer the middle than the ring stands in the middle; the others in the
/// order of their direction from `c`, evenly round a ring just large enough that their feet
/// keep 0.4 mm apart (and from the middle one), turned to fit their directions best. One
/// contact: in the middle. Also the ring's radius.
pub fn feet(c: V2, to: &[V2], rb: f64) -> (Vec<V2>, f64) {
    let n = to.len();
    if n <= 1 {
        return (vec![c; n], 0.0);
    }
    let ring = |m: usize, middle: bool| -> f64 {
        let around = if m >= 2 {
            (rb + 0.2) / (std::f64::consts::PI / m as f64).sin()
        } else {
            0.0
        };
        if middle {
            around.max(2.0 * rb + 0.4)
        } else {
            around.max(rb + 0.2)
        }
    };
    // the one nearest the middle stands there when it is inside the ring
    let near = (0..n)
        .min_by(|&a, &b| {
            geom::dist(to[a], c)
                .total_cmp(&geom::dist(to[b], c))
                .then(a.cmp(&b))
        })
        .unwrap_or(0);
    let middle = geom::dist(to[near], c) < ring(n - 1, true);
    let rho = if middle {
        ring(n - 1, true)
    } else {
        ring(n, false)
    };
    let ang = |q: V2| (q[1] - c[1]).atan2(q[0] - c[0]);
    let mut order: Vec<usize> = (0..n).filter(|&i| !(middle && i == near)).collect();
    order.sort_by(|&a, &b| ang(to[a]).total_cmp(&ang(to[b])).then(a.cmp(&b)));
    let m = order.len();
    let step = std::f64::consts::TAU / m as f64;
    // the turn of the ring: the mean of each one's direction less its place on the ring
    let (mut sx, mut sy) = (0.0, 0.0);
    for (k, &i) in order.iter().enumerate() {
        let d = ang(to[i]) - step * k as f64;
        sx += d.cos();
        sy += d.sin();
    }
    let a0 = sy.atan2(sx);
    let mut out = vec![c; n];
    for (k, &i) in order.iter().enumerate() {
        out[i] = geom::add(c, geom::scale(geom::dir(a0 + step * k as f64), rho));
    }
    (out, rho)
}

/// A ring of `n` points round `c` at height `z` in the builder.
fn ring(b: &mut Builder, c: V2, r: f64, z: f64, n: usize) -> Vec<u32> {
    geom::circle(c, r, n, 0.0)
        .into_iter()
        .map(|q| b.point([q[0], q[1], z]))
        .collect()
}

/// Side faces between two rings of the same length (bottom, top), facing out.
fn sides(b: &mut Builder, lo: &[u32], hi: &[u32]) {
    let n = lo.len();
    for i in 0..n {
        let j = (i + 1) % n;
        b.quad(lo[i], lo[j], hi[j], hi[i]);
    }
}

/// A tube through rings (centre, radius, height) from the bottom up; the top is closed, the
/// bottom ring is given back (it stands on something).
fn tube(b: &mut Builder, rings: &[(V2, f64, f64)], cap_top: bool) -> (Vec<u32>, Vec<u32>) {
    let rs: Vec<Vec<u32>> = rings
        .iter()
        .map(|&(c, r, z)| ring(b, c, r, z, POST_SEGMENTS))
        .collect();
    for w in rs.windows(2) {
        sides(b, &w[0], &w[1]);
    }
    let top = rs[rs.len() - 1].clone();
    if cap_top {
        for j in 1..top.len() - 1 {
            b.tri(top[0], top[j], top[j + 1]);
        }
    }
    (rs[0].clone(), top)
}

/// A round slab from `z0` to `z1` with something standing under it (`under`, rings at `z0`)
/// and on it (`on`, rings at `z1`); its faces are open inside them.
fn hub(b: &mut Builder, outer: &[V2], under: &[Vec<u32>], on: &[Vec<u32>], z0: f64, z1: f64) {
    let ob: Vec<u32> = outer.iter().map(|q| b.point([q[0], q[1], z0])).collect();
    let ot: Vec<u32> = outer.iter().map(|q| b.point([q[0], q[1], z1])).collect();
    sides(b, &ob, &ot);
    let xy = |b: &Builder, i: u32| {
        let p = b.points[i as usize];
        [p[0], p[1]]
    };
    for (face, rim, top) in [(under, &ob, false), (on, &ot, true)] {
        let mut index: Vec<u32> = rim.clone();
        let mut holes: Vec<Vec<V2>> = Vec::new();
        for f in face {
            let cw: Vec<u32> = f.iter().rev().copied().collect();
            holes.push(cw.iter().map(|&i| xy(b, i)).collect());
            index.extend(cw);
        }
        for t in geom::triangulate(outer, &holes) {
            if top {
                b.tri(index[t[0]], index[t[1]], index[t[2]]);
            } else {
                b.tri(index[t[0]], index[t[2]], index[t[1]]);
            }
        }
    }
}

/// The rings of one branch: from its foot on the hub (at `z0`) leaning up to under the tip,
/// then the cone up to the tip at `z`.
pub fn branch_rings(t: &Tree, foot: V2, tip: V2, z0: f64, z: f64) -> Vec<(V2, f64, f64)> {
    let (rb, rt) = (0.5 * t.branch_diameter, 0.5 * t.tip_diameter);
    let tl = t.tip_length.min(0.5 * (z - z0)).max(0.0);
    let mut v = vec![(foot, rb, z0)];
    if z - tl > z0 + 1e-9 {
        v.push((tip, rb, z - tl));
    }
    if tl > 1e-9 {
        v.push((tip, rt, z));
    }
    v
}

pub fn branch_mesh(rings: &[(V2, f64, f64)]) -> Mesh {
    let mut b = Builder::default();
    let (bottom, _) = tube(&mut b, rings, true);
    for j in 1..bottom.len() - 1 {
        b.tri(bottom[0], bottom[j + 1], bottom[j]);
    }
    b.finish()
}

/// Where the contacts are on the plate.
pub fn contacts_xy(placed: &Placed, t: &Tree) -> Vec<V2> {
    t.contacts.iter().map(|&p| plate_xy(placed, p)).collect()
}

pub fn build(s: &Support, t: &Tree, placed: &Placed, model: &Model) -> Built {
    let xy = contacts_xy(placed, t);
    let at = xy.first().copied().unwrap_or([0.0, 0.0]);
    let gap = s.gap;
    let (rb, rt) = (0.5 * t.branch_diameter, 0.5 * t.tip_diameter);
    let mut notes: Vec<String> = Vec::new();
    // each contact: the model's face over its tip
    let mut live: Vec<(usize, V2, f64)> = Vec::new();
    for (k, &p) in xy.iter().enumerate() {
        match model.underside_over(&geom::circle(p, rt, POST_SEGMENTS, 0.0), BED) {
            Some(u) => live.push((k, p, u)),
            None => notes.push(format!(
                "contact {} has nothing of the model over it",
                k + 1
            )),
        }
    }
    if live.is_empty() {
        return Built::empty(
            s.id,
            at,
            Status::NoModelAbove,
            "nothing of the model is over the tree",
        );
    }
    let lean = t.branch_angle.to_radians().tan();
    let hub_h = t.hub_height;
    // made branches: (contact, tip xy, tip z, under, mesh)
    let mut made: Vec<(usize, V2, f64, f64, Mesh)>;
    let mut c;
    let mut zh;
    let mut feet_xy;
    let mut rho;
    loop {
        let n = live.len() as f64;
        c = [
            live.iter().map(|x| x.1[0]).sum::<f64>() / n,
            live.iter().map(|x| x.1[1]).sum::<f64>() / n,
        ];
        let to: Vec<V2> = live.iter().map(|x| x.1).collect();
        (feet_xy, rho) = feet(c, &to, rb);
        // the merge point: as high as the furthest branch may lean from it
        zh = live
            .iter()
            .zip(&feet_xy)
            .map(|(x, f)| {
                let reach = geom::dist(x.1, *f);
                let tl = t.tip_length;
                let room = if lean > 1e-9 {
                    reach / lean
                } else if reach > 1e-9 {
                    f64::INFINITY
                } else {
                    0.0
                };
                x.2 - gap - tl - room - hub_h
            })
            .fold(f64::INFINITY, f64::min);
        if zh < t.foot_height + 0.5 {
            // too low to merge: leave out the contact that reaches furthest, and try again
            if live.len() == 1 {
                return Built::empty(
                    s.id,
                    at,
                    Status::Blocked,
                    "the model is too low over the tree for its trunk, hub and branch",
                );
            }
            let far = (0..live.len())
                .max_by(|&a, &b| {
                    geom::dist(live[a].1, c)
                        .total_cmp(&geom::dist(live[b].1, c))
                        .then(b.cmp(&a))
                })
                .unwrap_or(0);
            notes.push(format!(
                "contact {} is left out: too far to lean to from a merge point that high",
                live[far].0 + 1
            ));
            live.remove(far);
            continue;
        }
        // the branches, each lowered until it keeps the gap
        made = Vec::new();
        let z0 = zh + hub_h;
        for (x, f) in live.iter().zip(&feet_xy) {
            let ok = |z: f64| model.clear(&branch_mesh(&branch_rings(t, *f, x.1, z0, z)), gap);
            let lo = z0 + 0.5;
            match search(lo, x.2 - gap, ok) {
                Some(z) => {
                    let m = branch_mesh(&branch_rings(t, *f, x.1, z0, z));
                    if made
                        .iter()
                        .any(|o| Model::new(&o.4).distance(&m, 0.1) < 0.1)
                    {
                        notes.push(format!(
                            "contact {}'s branch would touch another branch: left out",
                            x.0 + 1
                        ));
                        continue;
                    }
                    made.push((x.0, x.1, z, x.2, m));
                }
                None => notes.push(format!(
                    "contact {}'s branch would come nearer the model than the gap: left out",
                    x.0 + 1
                )),
            }
        }
        break;
    }
    if made.is_empty() {
        return Built::empty(
            s.id,
            at,
            Status::Blocked,
            "no branch keeps the gap from the model",
        );
    }
    // the trunk, the hub and the foot keep the gap too
    let rk = 0.5 * t.trunk_diameter;
    let hub_r = (rho + rb + 0.3).max(rk + 0.3);
    let hub_outline = geom::circle(c, hub_r, ROUND_SEGMENTS, 0.0);
    let mut low = Builder::default();
    let (_, _) = tube(&mut low, &[(c, rk, t.foot_height), (c, rk, zh)], true);
    let lower = low.finish();
    let hub_mesh = super::mesh::prism(&hub_outline, zh, zh + hub_h);
    if !(model.clear(&lower, gap) && model.clear(&hub_mesh, gap)) {
        return Built::empty(
            s.id,
            at,
            Status::Blocked,
            "the model is in the way of the trunk or the hub: move the contacts",
        );
    }
    let mut r = 0.5 * t.foot_diameter;
    let foot = loop {
        let poly = geom::circle(c, r, ROUND_SEGMENTS, 0.0);
        if model.clear(
            &super::mesh::prism(&poly, 0.0, t.foot_height),
            gap.max(0.05),
        ) {
            break Some(poly);
        }
        if r <= rk + 0.5 + 1e-9 {
            break None;
        }
        r = (r * 0.85).max(rk + 0.5);
    };
    let Some(foot) = foot else {
        return Built::empty(
            s.id,
            at,
            Status::Blocked,
            "the tree's foot would touch the model: move it",
        );
    };
    // the one mesh: foot, trunk, hub, branches, sharing their rings
    let mut b = Builder::default();
    let (trunk_bottom, trunk_top) = tube(&mut b, &[(c, rk, t.foot_height), (c, rk, zh)], false);
    b.slab(
        &foot,
        &[],
        &[Foot { ring: trunk_bottom }],
        0.0,
        t.foot_height,
    );
    let z0 = zh + hub_h;
    let mut on: Vec<Vec<u32>> = Vec::new();
    for (k, x) in made.iter().enumerate() {
        let i = live.iter().position(|l| l.0 == x.0).unwrap_or(k);
        let (bottom, _) = tube(&mut b, &branch_rings(t, feet_xy[i], x.1, z0, x.2), true);
        on.push(bottom);
    }
    hub(&mut b, &hub_outline, &[trunk_top], &on, zh, z0);
    let mesh = b.finish();
    let left_out = t.contacts.len() - made.len();
    Built {
        id: s.id,
        status: if left_out > 0 {
            Status::Trimmed
        } else {
            Status::Built
        },
        detail: Some({
            let mut d = vec![format!(
                "{} of {} branches, merging at {:.6} mm",
                made.len(),
                t.contacts.len(),
                zh
            )];
            d.extend(notes);
            d.join("; ")
        }),
        mesh: Some(mesh),
        at: c,
        top: made.iter().map(|x| x.2).reduce(f64::max),
        contacts: made.iter().map(|x| [x.1[0], x.1[1], x.2]).collect(),
        over: made.iter().map(|x| x.3).collect(),
        clearance: None,
        pieces: made.len(),
        span: None,
        on_model: false,
    }
}
