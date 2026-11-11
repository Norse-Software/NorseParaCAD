//! Patterns of components, and mirrored copies.
//!
//! A pattern is remembered, not just carried out: it names a source component, how the
//! copies are laid out, and which occurrences are the copies. A rebuild places each copy
//! from where the source ended up, so moving the source or changing the layout moves them
//! all. The copies are ordinary occurrences of the same file (nothing is duplicated on
//! disk), which is also why a parts list counts them with no extra work.
//!
//! A mirrored copy is the same file again, with a per-axis flip of the part's own
//! coordinates (`reflect` on the occurrence) in front of the usual rotation and shift. A
//! placement alone cannot say "reflected", and a mirrored part is not a rotated one.

use serde_json::{Map, Value, json};

use crate::model::{Assembly, extra_of, finish, flag, float, int, text, triple};
use crate::placement::{M3, Placement, V3, apply, mul, rotation_vector};

pub const RECTANGULAR: &str = "rectangular";
pub const CIRCULAR: &str = "circular";

/// A full turn: a pattern over it spreads its copies round without repeating the first.
const FULL_TURN: f64 = 360.0;

/// One pattern of one component.
#[derive(Debug, Clone, PartialEq)]
pub struct Pattern {
    pub id: i64,
    pub name: String,
    /// The occurrence the layout starts from.
    pub source: i64,
    /// `rectangular` or `circular`.
    pub kind: String,
    /// Instances along each direction, the source included (rectangular), or in all
    /// (circular, in the first slot).
    pub count: [i64; 2],
    pub spacing: [f64; 2],
    pub direction: [V3; 2],
    /// A point on the turning axis and its direction (circular).
    pub axis_point: V3,
    pub axis_direction: V3,
    /// The angle the instances are spread over, degrees (circular).
    pub total_angle_deg: f64,
    /// The occurrences that are the copies, in layout order.
    pub copies: Vec<i64>,
    pub suppressed: bool,
    pub extra: Map<String, Value>,
}

impl Pattern {
    /// How many instances the layout has, the source included.
    pub fn instances(&self) -> i64 {
        if self.kind == CIRCULAR {
            self.count[0]
        } else {
            self.count[0] * self.count[1]
        }
    }

    /// Where each copy goes, given where the source is: in layout order, the source's own
    /// spot left out.
    pub fn placements(&self, source: &Placement) -> Vec<Placement> {
        let mut out = Vec::new();
        if self.kind == CIRCULAR {
            let n = self.count[0].max(1);
            let step = if (self.total_angle_deg.abs() - FULL_TURN).abs() < 1e-9
                || self.total_angle_deg.abs() > FULL_TURN
            {
                self.total_angle_deg / n as f64
            } else if n > 1 {
                self.total_angle_deg / (n - 1) as f64
            } else {
                0.0
            };
            let axis = unit(self.axis_direction);
            for k in 1..n {
                let w = axis.map(|c| c * (step * k as f64).to_radians());
                out.push(source.rotated(w, Some(self.axis_point)));
            }
            return out;
        }
        let (d1, d2) = (unit(self.direction[0]), unit(self.direction[1]));
        for j in 0..self.count[1].max(1) {
            for i in 0..self.count[0].max(1) {
                if i == 0 && j == 0 {
                    continue;
                }
                let (u, v) = (self.spacing[0] * i as f64, self.spacing[1] * j as f64);
                let delta = [0, 1, 2].map(|k| d1[k] * u + d2[k] * v);
                out.push(source.translated(delta));
            }
        }
        out
    }

    pub fn from_json(v: &Value) -> Pattern {
        let pair_i = |key: &str| -> [i64; 2] {
            let a = v.get(key).and_then(Value::as_array);
            [0, 1].map(|k| {
                a.and_then(|a| a.get(k))
                    .and_then(Value::as_i64)
                    .unwrap_or(1)
            })
        };
        let pair_f = |key: &str| -> [f64; 2] {
            let a = v.get(key).and_then(Value::as_array);
            [0, 1].map(|k| {
                a.and_then(|a| a.get(k))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0)
            })
        };
        let dirs = v.get("direction").and_then(Value::as_array);
        let dir = |k: usize, default: V3| -> V3 {
            dirs.and_then(|d| d.get(k))
                .map_or(default, |d| triple(&json!({"x": d}), "x", default))
        };
        Pattern {
            id: int(v, "id", 0),
            name: text(v, "name", ""),
            source: int(v, "source", 0),
            kind: text(v, "kind", RECTANGULAR),
            count: pair_i("count"),
            spacing: pair_f("spacing"),
            direction: [dir(0, [1.0, 0.0, 0.0]), dir(1, [0.0, 1.0, 0.0])],
            axis_point: triple(v, "axis_point", [0.0; 3]),
            axis_direction: triple(v, "axis_direction", [0.0, 0.0, 1.0]),
            total_angle_deg: float(v, "total_angle_deg", FULL_TURN),
            copies: v
                .get("copies")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_i64).collect())
                .unwrap_or_default(),
            suppressed: flag(v, "suppressed", false),
            extra: extra_of(
                v,
                &[
                    "id",
                    "name",
                    "source",
                    "kind",
                    "count",
                    "spacing",
                    "direction",
                    "axis_point",
                    "axis_direction",
                    "total_angle_deg",
                    "copies",
                    "suppressed",
                ],
            ),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), json!(self.id));
        m.insert("name".into(), json!(self.name));
        m.insert("source".into(), json!(self.source));
        m.insert("kind".into(), json!(self.kind));
        m.insert("count".into(), json!(self.count));
        m.insert("spacing".into(), json!(self.spacing));
        m.insert("direction".into(), json!(self.direction));
        m.insert("axis_point".into(), json!(self.axis_point));
        m.insert("axis_direction".into(), json!(self.axis_direction));
        m.insert("total_angle_deg".into(), json!(self.total_angle_deg));
        m.insert("copies".into(), json!(self.copies));
        m.insert("suppressed".into(), json!(self.suppressed));
        finish(m, &self.extra)
    }
}

/// A vector scaled to length 1 (itself when it has no length).
pub fn unit(v: V3) -> V3 {
    let n = v.iter().map(|c| c * c).sum::<f64>().sqrt();
    if n < 1e-12 { v } else { v.map(|c| c / n) }
}

/// The reflection of the world in the plane through `offset` along axis `axis` (0, 1, 2),
/// as a placement of a part that is itself flipped along that axis: returns the placement
/// the mirrored copy has, given the source's.
///
/// With `L` the reflection and `S` the flip of the part's own axis, a point `x` of the
/// part stands at `R S x + p`; mirrored in the world it stands at `L R S x + L p + c`,
/// which is `(L R S_k) (S S_k) x + ...`: the copy is flipped along `S xor S_k` and its
/// rotation is `L R S_k`, a proper rotation, since two reflections went into it.
pub fn mirrored_placement(source: &Placement, axis: usize, offset: f64) -> Placement {
    let mut l: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    l[axis][axis] = -1.0;
    let r = source.matrix();
    let turned = mul(&mul(&l, &r), &l);
    let mut position = apply(&l, source.position);
    position[axis] += 2.0 * offset;
    Placement::new(position, rotation_vector(&turned))
}

/// A part's own flips applied to a vector: the direction or point of a frame found on the
/// unflipped body, brought into the flipped copy's coordinates.
pub fn flipped(v: V3, mask: [bool; 3]) -> V3 {
    [0, 1, 2].map(|k| if mask[k] { -v[k] } else { v[k] })
}

/// Put every pattern's copies where the layout says, from where the source stands now. A
/// copy follows its source in everything a pose is made of: the flips as well as the shift.
pub fn place_copies(asm: &mut Assembly) {
    for p in asm.patterns.clone() {
        let Some(source) = asm.occurrence(p.source).cloned() else {
            continue;
        };
        let spots = p.placements(&source.placement);
        for (copy, spot) in p.copies.iter().zip(spots) {
            if let Some(o) = asm.occurrences.iter_mut().find(|o| o.id == *copy) {
                o.placement = spot;
                o.set_reflect(source.reflect());
                if p.suppressed {
                    o.suppressed = true;
                }
            }
        }
    }
}

/// The occurrences that are copies made by a pattern.
pub fn copy_ids(asm: &Assembly) -> Vec<i64> {
    asm.patterns
        .iter()
        .flat_map(|p| p.copies.iter().copied())
        .collect()
}
