//! The thread tables, and the threads a part has: the commands an agent (and the window) asks.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_standards::{Family, Thread};

use super::state::{feature_id, feature_name, feature_type, features, rebuilt};

const MODULE: &str = "thread";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListInput {
    /// Only the threads of one family: `metric_coarse`, `metric_fine`, `unc`, `unf`, `pipe_g`,
    /// `npt`, `trapezoidal`. All of them when left out.
    family: Option<String>,
    /// Only the threads of one designation (`M6`, `1/4-20 UNC`), with all its sizes.
    designation: Option<String>,
}

fn family_name(f: Family) -> &'static str {
    match f {
        Family::MetricCoarse => "metric_coarse",
        Family::MetricFine => "metric_fine",
        Family::Unc => "unc",
        Family::Unf => "unf",
        Family::PipeG => "pipe_g",
        Family::Npt => "npt",
        Family::Trapezoidal => "trapezoidal",
    }
}

/// A thread with everything the tables and the profile give for it.
pub fn thread_json(t: &Thread) -> Value {
    let p = t.profile();
    json!({
        "designation": t.designation,
        "family": family_name(t.family),
        "family_label": t.family.label(),
        "major_diameter": t.major,
        "pitch": t.pitch,
        "pitch_diameter": t.pitch_diameter(),
        "minor_diameter_nut": t.minor_internal(),
        "tap_drill": t.tap_drill,
        "flank_angle": 2.0 * t.half_angle_deg(),
        "profile": {"r_in": p.r_in, "r_out": p.r_out, "w_in": p.w_in, "w_out": p.w_out},
    })
}

fn list(_: &mut Session, i: ListInput) -> CommandResult {
    let mut all = Thread::all();
    if let Some(f) = &i.family {
        all.retain(|t| family_name(t.family) == f);
    }
    if let Some(d) = &i.designation {
        let found = Thread::find(d);
        all.retain(|t| Some(t) == found.as_ref());
    }
    Ok(Output::new(json!({
        "threads": all.iter().map(thread_json).collect::<Vec<_>>(),
        "families": [
            "metric_coarse", "metric_fine", "unc", "unf", "pipe_g", "npt", "trapezoidal"
        ],
    })))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DocInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
}

/// The holes of the part that were made for a thread, with where they are.
fn part_threads(s: &mut Session, i: DocInput) -> CommandResult {
    let (id, r) = rebuilt(s, i.doc.as_deref())?;
    let (_, entry) = s.entry(Some(&id))?;
    let cosmetic = crate::cosmetic::of_rebuilt(&r);
    // what the hand, the starts and the cosmetic thread of a feature say, beside the table's
    let extra = |v: &mut Value, f: &Value| {
        v["left_hand"] = json!(f.get("left_hand").and_then(Value::as_bool) == Some(true));
        v["starts"] = f
            .get("starts")
            .and_then(|s| {
                s.as_i64()
                    .or_else(|| s.as_str().and_then(|t| t.trim().parse().ok()))
            })
            .map_or(json!(1), |n| json!(n));
        v["cosmetic"] = json!(
            cosmetic
                .iter()
                .filter(|(fid, _)| *fid == feature_id(f))
                .map(|(_, t)| t.to_json())
                .collect::<Vec<_>>()
        );
    };
    let mut out = Vec::new();
    for f in features(&entry.doc.model) {
        if f.get("suppressed").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        if feature_type(f) == "thread" {
            // a thread put on a round face: noted with the face it is on
            if let Some((t, _)) = crate::thread_form::resolve(
                f.get("standard")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim(),
            ) {
                let mut v = thread_json(&t);
                // the form it was built with: class and limits, taper, the diameters at the start
                let fid = feature_id(f);
                if let Some((_, rep)) = r
                    .reports
                    .iter()
                    .find(|(id, rep)| *id == fid && rep.get(crate::thread_form::FORM_KEY).is_some())
                {
                    v["form"] = rep[crate::thread_form::FORM_KEY].clone();
                }
                v["tolerance_class"] = f.get("tolerance_class").cloned().unwrap_or(Value::Null);
                v["feature"] = json!(feature_id(f));
                v["name"] = json!(feature_name(f));
                v["purpose"] = json!("face");
                v["modelled"] = json!(f.get("modelled").and_then(Value::as_bool) == Some(true));
                v["thread_length"] = f.get("length").cloned().unwrap_or(Value::Null);
                v["face"] = f.get("face_ref").cloned().unwrap_or(Value::Null);
                extra(&mut v, f);
                out.push(v);
            }
            continue;
        }
        if feature_type(f) != "hole" {
            continue;
        }
        // a feature's fields sit in the feature itself
        let fields = f;
        let designation = fields
            .get("standard")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let Some(t) = Thread::find(designation) else {
            continue;
        };
        let sketch = fields.get("sketch_id").and_then(Value::as_i64).unwrap_or(0);
        let centres: Vec<[f64; 3]> = r
            .sketches
            .get(&sketch)
            .map(|sk| {
                sk.entities
                    .values()
                    .filter(|e| e.kind == "circle" && !e.construction)
                    .filter_map(|e| sk.points.get(e.points.first()?))
                    .map(|p| sk.plane.to_3d(p.x, p.y))
                    .collect()
            })
            .unwrap_or_default();
        let purpose = fields
            .get("purpose")
            .and_then(Value::as_str)
            .unwrap_or("clearance");
        let mut v = thread_json(&t);
        v["feature"] = json!(feature_id(f));
        v["name"] = json!(feature_name(f));
        v["purpose"] = json!(purpose);
        v["modelled"] = json!(fields.get("modelled").and_then(Value::as_bool) == Some(true));
        v["through"] = json!(fields.get("through").and_then(Value::as_bool) != Some(false));
        v["thread_length"] = fields.get("thread_length").cloned().unwrap_or(Value::Null);
        v["hole_diameter"] = json!(if purpose == "tapped" {
            t.tap_drill
        } else {
            let fit = match fields.get("fit").and_then(Value::as_str) {
                Some("close") => sf_standards::Fit::Close,
                Some("coarse") => sf_standards::Fit::Coarse,
                _ => sf_standards::Fit::Medium,
            };
            crate::features::hole::clearance_diameter(&t, fit)
        });
        v["centres"] = json!(centres);
        if purpose == "tapped" {
            extra(&mut v, f);
        }
        out.push(v);
    }
    Ok(Output::new(json!({"doc": id, "threads": out})))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "thread.list",
        CommandKind::Read,
        "List the threads of the tables (metric coarse and fine, unified, pipe, tapered pipe, trapezoidal) with their sizes, pitch, tap drill and the profile of the ridge. Use a designation from it as `standard` in feature.add_hole.",
        list,
    );
    r.add(
        MODULE,
        "part.threads",
        CommandKind::Read,
        "List the threads of the part: the holes made for a thread (a `standard` in feature.add_hole) and the threads put on round faces (feature.add_thread). For each: the thread, whether the hole is tapped or a clearance hole, whether the thread is cut as geometry, its hand (`left_hand`) and `starts`, where the holes are, for a thread on a face its `tolerance_class` and under `form` what it was built with (`callout`, `limits` of the class in mm, `tapered`, `taper_per_length`, the diameters at its start, `internal`, `length`), and under `cosmetic` each thread that is only noted, as the view and a drawing draw it (`start` on the axis, `axis`, `length`, `face_radius`, `line_radius`, `internal`, `callout`).",
        part_threads,
    );
}
