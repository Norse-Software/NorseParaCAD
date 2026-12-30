//! Adaptive parts: a placed part whose size the assembly sets. Some of the part's parameters are
//! named as adaptive on one placed copy (`assembly.adaptive`, with a least and a most value when
//! wanted); when the parent's constraints cannot all be met by moving the parts, those parameters
//! are solved for too (a plate that fills the gap between two walls, a pin as long as the hole
//! is deep). Each try builds the part with the values tried, finds the constrained faces and
//! edges again on it and solves the assembly; the values that leave the constraints least unmet
//! are kept on the copy (`adaptive.values`). The part's file and its other copies stay as they
//! are, and taking the adaptivity away gives the part its file's size back.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult};
use sf_core::model::DocKind;
use sf_core::session::Session;
use sf_kernel::Shape;

use crate::commands::{
    Ref, assembly_id, base_dir, effect, find_occurrence, invalid, load, settle, store,
};
use crate::library::{Library, read_document, scope_of};
use crate::model::{Assembly, Occurrence};
use crate::pattern::flipped;
use crate::placement::Placement;
use crate::rebuild::{component_path, frame_lookup};
use crate::solver::{ResolvedConstraint, SATISFIED, residual_rows, solve};

const MODULE: &str = "assembly";

/// One parameter of a part that the assembly may set, within its limits.
#[derive(Debug, Clone, PartialEq)]
pub struct AdaptParam {
    pub name: String,
    pub least: Option<f64>,
    pub most: Option<f64>,
}

/// The adaptive parameters of a placed copy (empty when it is not adaptive).
pub fn params_of(o: &Occurrence) -> Vec<AdaptParam> {
    o.extra
        .get("adaptive")
        .and_then(|a| a.get("parameters"))
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .filter_map(|p| {
                    Some(AdaptParam {
                        name: p.get("name")?.as_str()?.to_owned(),
                        least: p.get("least").and_then(Value::as_f64),
                        most: p.get("most").and_then(Value::as_f64),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The values a copy's adaptive parameters stand at now, by name (empty when none were found yet).
pub fn values_of(o: &Occurrence) -> Map<String, Value> {
    let names: Vec<String> = params_of(o).into_iter().map(|p| p.name).collect();
    o.extra
        .get("adaptive")
        .and_then(|a| a.get("values"))
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter(|(k, _)| names.contains(k))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// Whether a placed copy has adaptive parameters.
pub fn adaptive(o: &Occurrence) -> bool {
    !params_of(o).is_empty()
}

fn write(o: &mut Occurrence, params: &[AdaptParam], values: &Map<String, Value>) {
    if params.is_empty() {
        o.extra.remove("adaptive");
        return;
    }
    let list: Vec<Value> = params
        .iter()
        .map(|p| {
            let mut v = json!({"name": p.name});
            if let Some(x) = p.least {
                v["least"] = json!(x);
            }
            if let Some(x) = p.most {
                v["most"] = json!(x);
            }
            v
        })
        .collect();
    let kept: Map<String, Value> = values
        .iter()
        .filter(|(k, _)| params.iter().any(|p| &p.name == *k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    o.extra.insert(
        "adaptive".into(),
        json!({"parameters": list, "values": kept}),
    );
}

/// Keep the values found for a copy's adaptive parameters on it.
pub(crate) fn keep_values(o: &mut Occurrence, values: &Map<String, Value>) {
    let params = params_of(o);
    write(o, &params, values);
}

/// A copy of an adaptive part as it stands: its file, the parameters it may change and where
/// they start (the values kept on the copy, else the file's own).
pub(crate) struct AdaptCopy {
    pub path: PathBuf,
    pub variant: Option<String>,
    pub params: Vec<AdaptParam>,
    pub start: Vec<f64>,
}

impl AdaptCopy {
    pub(crate) fn read(o: &Occurrence, base: &Path) -> Option<AdaptCopy> {
        let params = params_of(o);
        if params.is_empty() {
            return None;
        }
        let path = component_path(o, base)?;
        let variant = crate::variants::variant_of(o);
        let doc = crate::variants::read_variant(&path, variant.as_deref()).ok()?;
        if doc.kind != DocKind::Part {
            return None;
        }
        let scope = scope_of(&doc.model);
        let kept = values_of(o);
        let start = params
            .iter()
            .map(|p| {
                kept.get(&p.name)
                    .and_then(Value::as_f64)
                    .or_else(|| scope.get(&p.name).copied())
                    .unwrap_or(0.0)
            })
            .collect();
        Some(AdaptCopy {
            path,
            variant,
            params,
            start,
        })
    }

    fn values(&self, x: &[f64]) -> Map<String, Value> {
        self.params
            .iter()
            .zip(x)
            .map(|(p, v)| (p.name.clone(), json!(v)))
            .collect()
    }

    pub(crate) fn body(&self, library: &mut Library, x: &[f64]) -> Option<Shape> {
        library
            .shape_adapted(&self.path, self.variant.as_deref(), &self.values(x))
            .ok()
            .flatten()
    }
}

/// A side of a resolved constraint that lies on an adaptive copy: found again on each body tried.
pub(crate) struct AdaptSide {
    /// Which of the resolved constraints, and which side (0 for `a`).
    pub resolved: usize,
    pub side: usize,
    pub copy: i64,
    pub flips: [bool; 3],
    pub attachment: crate::model::Attachment,
}

/// What the solve of the sizes found for one copy: the values, and its body at them.
pub(crate) struct Adapted {
    pub values: Map<String, Value>,
    pub shape: Option<Shape>,
}

/// Solve the adaptive parameters of the copies the constraints hold: the values that leave the
/// constraints least unmet, within their limits. Returns, per copy whose values changed, what
/// was found, with the resolved constraints' frames brought to it.
pub(crate) fn solve_sizes(
    library: &mut Library,
    copies: &HashMap<i64, AdaptCopy>,
    sides: &[AdaptSide],
    resolved: &mut [ResolvedConstraint],
    placements: &HashMap<i64, Placement>,
    free: &[i64],
) -> HashMap<i64, Adapted> {
    let mut vars: Vec<(i64, usize)> = Vec::new();
    for (id, c) in copies {
        if sides.iter().any(|s| s.copy == *id) {
            for k in 0..c.params.len() {
                vars.push((*id, k));
            }
        }
    }
    vars.sort_unstable();
    if vars.is_empty() {
        return HashMap::new();
    }
    let start: Vec<f64> = vars.iter().map(|(id, k)| copies[id].start[*k]).collect();
    let clamp = |x: &mut [f64]| {
        for (v, (id, k)) in x.iter_mut().zip(&vars) {
            let p = &copies[id].params[*k];
            if let Some(lo) = p.least {
                *v = v.max(lo);
            }
            if let Some(hi) = p.most {
                *v = v.min(hi);
            }
        }
    };
    let of_copy = |id: i64, x: &[f64]| -> Vec<f64> {
        vars.iter()
            .zip(x)
            .filter(|((cid, _), _)| *cid == id)
            .map(|(_, v)| *v)
            .collect()
    };
    // the frames of the sides on the adaptive copies, built at these values
    let frames_at = |library: &mut Library, x: &[f64]| -> Option<Vec<ResolvedConstraint>> {
        let mut out = resolved.to_vec();
        for (id, c) in copies {
            if !sides.iter().any(|s| s.copy == *id) {
                continue;
            }
            let shape = c.body(library, &of_copy(*id, x))?;
            for s in sides.iter().filter(|s| s.copy == *id) {
                let mut att = s.attachment.clone();
                let (found, stale) = frame_lookup(&mut att, &shape);
                if stale {
                    return None;
                }
                let mut f = found?;
                f.origin = flipped(f.origin, s.flips);
                f.direction = flipped(f.direction, s.flips);
                crate::path_cam::flip_frame(&mut f, s.flips);
                let target = &mut out[s.resolved];
                let keep = if s.side == 0 {
                    &target.frame_a
                } else {
                    &target.frame_b
                };
                f.extra = keep.extra.clone();
                if s.side == 0 {
                    target.frame_a = f;
                } else {
                    target.frame_b = f;
                }
            }
        }
        Some(out)
    };
    let rows_at =
        |library: &mut Library, x: &[f64]| -> Option<(Vec<f64>, Vec<ResolvedConstraint>)> {
            let cs = frames_at(library, x)?;
            let mut p = placements.clone();
            solve(&mut p, &cs, free, 60);
            Some((residual_rows(&p, &cs), cs))
        };
    let Some((mut r, mut best_cs)) = rows_at(library, &start) else {
        return HashMap::new();
    };
    let cost = |r: &[f64]| r.iter().map(|v| v * v).sum::<f64>();
    let mut x = start.clone();
    let mut lambda = 1e-3;
    for _ in 0..30 {
        if cost(&r) < (SATISFIED * 1e-4).powi(2) {
            break;
        }
        // the slope of every residual by every parameter, a small step each way
        let n = x.len();
        let mut jac = nalgebra::DMatrix::<f64>::zeros(r.len(), n);
        let mut usable = true;
        for k in 0..n {
            let h = 1e-4 * x[k].abs().max(1.0);
            let mut xp = x.clone();
            xp[k] += h;
            let Some((rp, _)) = rows_at(library, &xp) else {
                usable = false;
                break;
            };
            if rp.len() != r.len() {
                usable = false;
                break;
            }
            for i in 0..r.len() {
                jac[(i, k)] = (rp[i] - r[i]) / h;
            }
        }
        if !usable {
            break;
        }
        let rv = nalgebra::DVector::from_vec(r.clone());
        let jt = jac.transpose();
        let mut improved = false;
        for _ in 0..8 {
            let a = &jt * &jac + nalgebra::DMatrix::<f64>::identity(n, n) * lambda;
            let Some(step) = a.lu().solve(&(-(&jt * &rv))) else {
                lambda *= 10.0;
                continue;
            };
            let mut xn: Vec<f64> = x.iter().zip(step.iter()).map(|(a, b)| a + b).collect();
            clamp(&mut xn);
            if let Some((rn, cs)) = rows_at(library, &xn)
                && cost(&rn) < cost(&r)
            {
                x = xn;
                r = rn;
                best_cs = cs;
                lambda = (lambda / 10.0).max(1e-9);
                improved = true;
                break;
            }
            lambda *= 10.0;
        }
        if !improved {
            break;
        }
    }
    if x == start {
        return HashMap::new();
    }
    resolved.clone_from_slice(&best_cs);
    let mut out = HashMap::new();
    for (id, c) in copies {
        if !sides.iter().any(|s| s.copy == *id) {
            continue;
        }
        let mine = of_copy(*id, &x);
        out.insert(
            *id,
            Adapted {
                values: c.values(&mine),
                shape: c.body(library, &mine),
            },
        );
    }
    out
}

// ------------------------------------------------------------------ the command

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AdaptiveInput {
    doc: Option<String>,
    /// The placed part, by id or name.
    occurrence: Ref,
    /// A parameter of the part (its name in the part's parameter table) that the assembly may set
    /// in this copy. Call again to add another.
    parameter: Option<String>,
    /// The least value the parameter may take (in its unit).
    least: Option<f64>,
    /// The most value the parameter may take.
    most: Option<f64>,
    /// True to stop: with `parameter`, that one is fixed again; without, the copy is no longer
    /// adaptive and takes the size its file gives.
    #[serde(default)]
    off: bool,
}

fn set_adaptive(session: &mut Session, i: AdaptiveInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let base = base_dir(session, &doc)?;
    let mut asm: Assembly = load(session, &doc)?;
    let at = find_occurrence(&asm, &i.occurrence)?;
    let o = &asm.occurrences[at];
    let part = component_path(o, &base)
        .and_then(|p| read_document(&p).ok())
        .filter(|d| d.kind == DocKind::Part)
        .ok_or_else(|| {
            CommandError::new(
                "not_a_part",
                format!(
                    "`{}` is not a part: only a placed part can be adaptive (a sub-assembly can be flexible).",
                    o.name
                ),
            )
        })?;
    let mut params = params_of(o);
    let mut values = values_of(o);
    if i.off {
        if i.least.is_some() || i.most.is_some() {
            return Err(invalid(
                "`least` and `most` go with a parameter being made adaptive, not with `off`.",
            ));
        }
        match &i.parameter {
            Some(name) => {
                if !params.iter().any(|p| &p.name == name) {
                    return Err(invalid(format!("`{name}` is not adaptive in this copy.")));
                }
                params.retain(|p| &p.name != name);
                values.remove(name);
            }
            None => {
                params.clear();
                values.clear();
            }
        }
    } else {
        let Some(name) = &i.parameter else {
            return Err(invalid(
                "Give `parameter`: the name of the part's parameter the assembly may set.",
            ));
        };
        let scope = scope_of(&part.model);
        let Some(now) = scope.get(name).copied() else {
            let mut names: Vec<&String> = scope.keys().collect();
            names.sort();
            return Err(CommandError::new(
                "unknown_parameter",
                format!("The part has no parameter `{name}`."),
            )
            .with_hint(if names.is_empty() {
                "It has no parameters: give the size a name in the part first (param.set) and use it in the feature.".to_owned()
            } else {
                format!(
                    "Its parameters are: {}.",
                    names
                        .iter()
                        .map(|n| n.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }));
        };
        for v in [i.least, i.most].into_iter().flatten() {
            if !v.is_finite() {
                return Err(invalid("`least` and `most` must be numbers."));
            }
        }
        if let (Some(lo), Some(hi)) = (i.least, i.most)
            && lo > hi
        {
            return Err(invalid(format!(
                "The least value ({lo}) is more than the most ({hi})."
            )));
        }
        let p = AdaptParam {
            name: name.clone(),
            least: i.least,
            most: i.most,
        };
        match params.iter_mut().find(|q| q.name == *name) {
            Some(q) => *q = p.clone(),
            None => params.push(p.clone()),
        }
        // where it starts: as it stands, kept within the new limits
        let mut v = values.get(name).and_then(Value::as_f64).unwrap_or(now);
        if let Some(lo) = p.least {
            v = v.max(lo);
        }
        if let Some(hi) = p.most {
            v = v.min(hi);
        }
        values.insert(name.clone(), json!(v));
    }
    let o = &mut asm.occurrences[at];
    write(o, &params, &values);
    let name = o.name.clone();
    store(session, &doc, &asm)?;
    let b = settle(session, &doc)?;
    let now = b
        .assembly
        .occurrences
        .iter()
        .find(|o| o.name == name)
        .map(values_of)
        .unwrap_or_default();
    let list: Vec<Value> = params
        .iter()
        .map(|p| json!({"name": p.name, "least": p.least, "most": p.most}))
        .collect();
    Ok(effect(
        &b,
        json!({"occurrence": name, "adaptive": list, "values": now}),
    ))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "assembly.adaptive", CommandKind::Write,
        "Let the assembly set a size of one placed part (adaptive): name a parameter of the part (`parameter`, with `least`/`most` when wanted). When the constraints cannot all be met by moving the parts, the parameter is solved for too, so a plate mated between two walls gets as long as the gap. The value is kept on this copy only; the part's file and its other copies stay as they are. `off`: fix that parameter again, or without `parameter` give the copy its file's size back. Example: {\"occurrence\": \"plate:1\", \"parameter\": \"len\", \"least\": 10, \"most\": 200}",
        set_adaptive);
}
