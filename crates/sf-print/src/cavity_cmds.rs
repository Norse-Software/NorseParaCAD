//! The commands of the three internal-cavity switches (F16.10k, experimental):
//! `print.cavity_add`, `print.cavity_set`, `print.cavity_remove` and `print.cavity_list`. The
//! options are kept in the print recipe (`extra/print.json`, so undo, redo and save carry them)
//! and cut into the printed body every time it is worked out or exported (see
//! [`crate::cavity`]). The model itself is never changed.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;

use crate::bodies::{body_names, part_bodies};
use crate::cavity::{self, Cavity, CavityKind, KINDS, Side};
use crate::store::{self, invalid};

const MODULE: &str = "print";

fn which_body(names: &[String], body: Option<&str>) -> Result<String, CommandError> {
    match body {
        Some(b) if names.iter().any(|n| n == b) => Ok(b.to_owned()),
        Some(b) => Err(CommandError::new(
            "unknown_body",
            format!("The part has no body called `{b}`."),
        )
        .with_hint(format!("Bodies: {}.", names.join(", ")))),
        None => match names.len() {
            1 => Ok(names[0].clone()),
            0 => Err(CommandError::new("no_body", "The part has no body.")
                .with_hint("Make the part first (an extrusion or a primitive).")),
            _ => Err(CommandError::new(
                "ambiguous_body",
                "The part has more than one body, so `body` must say which.",
            )
            .with_hint(format!("Bodies: {}.", names.join(", ")))),
        },
    }
}

fn kind_of(text: &Option<String>) -> Result<Option<CavityKind>, CommandError> {
    match text {
        Some(k) => CavityKind::new(k).map(Some).ok_or_else(|| {
            invalid(format!(
                "`type` must be one of {}, not `{k}`.",
                KINDS.join(", ")
            ))
        }),
        None => Ok(None),
    }
}

/// The options as set and as worked out against the part.
fn answer(
    s: &mut Session,
    doc: Option<&str>,
    body: Option<&str>,
    mut warnings: Vec<String>,
) -> CommandResult {
    let (id, recipe, _) = store::load(s, doc)?;
    let (_, bodies) = part_bodies(s, Some(&id))?;
    let split = crate::split::split_all(s, Some(&id), &recipe, &bodies)?;
    warnings.extend(split.warnings.iter().cloned());
    let mut v = json!({
        "doc": id,
        "cavities": cavity::options_json(&recipe),
        "worked_out": split.cavities.iter()
            .filter(|c| body.is_none_or(|b| c.body == b))
            .map(|c| c.to_json()).collect::<Vec<_>>(),
        "experimental": true,
        "units": "mm",
    });
    if let Some(b) = body {
        v["body"] = json!(b);
    }
    let mut out = Output::new(v);
    warnings.dedup();
    out.warnings = warnings;
    Ok(out)
}

#[derive(Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct CavitySizes {
    /// Checkerboard: the slits' width, mm (recommended 0.4 to 0.8, default 0.6).
    slit_width: Option<f64>,
    /// Checkerboard: the slits' height, mm (recommended 0.5).
    height: Option<f64>,
    /// Checkerboard, corrugated: how far over the bottom the cavity starts, mm (checkerboard:
    /// recommended 0.5; corrugated: default 0, from the plate).
    start_z: Option<f64>,
    /// Checkerboard: the most a square between the slits measures across, mm (recommended 20 to 25,
    /// default 25). Corrugated: from one groove's middle to the next, mm (default 10).
    pitch: Option<f64>,
    /// All: the material that is left to the outer wall, round a cavity and behind a groove, mm
    /// (default 1.2).
    wall: Option<f64>,
    /// Stress breakers: the cylinders' diameter, mm (recommended 1 to 2, default 1.5).
    diameter: Option<f64>,
    /// Stress breakers: how many cylinders (recommended 4); a whole number.
    count: Option<f64>,
    /// Stress breakers: how far over the bottom they start, mm (recommended 1.5).
    bottom_margin: Option<f64>,
    /// Stress breakers: how far under the top they end, mm (recommended 1.5). Corrugated: how far under
    /// the top the grooves end (default 0).
    top_margin: Option<f64>,
    /// Corrugated: how deep a groove goes into the wall, mm (recommended 0.5 to 1.0, default 0.6).
    depth: Option<f64>,
    /// Corrugated: a groove's width, mm (recommended 1.0 or less, default 0.8).
    width: Option<f64>,
    /// Corrugated: a wall counts as long from this length, mm (default 30).
    min_length: Option<f64>,
    /// Corrugated: the first and last groove stand at least this far from the wall's ends, mm
    /// (default 5).
    end_margin: Option<f64>,
}

impl CavitySizes {
    fn given(&self) -> Vec<(&'static str, f64)> {
        [
            ("slit_width", self.slit_width),
            ("height", self.height),
            ("start_z", self.start_z),
            ("pitch", self.pitch),
            ("wall", self.wall),
            ("diameter", self.diameter),
            ("count", self.count),
            ("bottom_margin", self.bottom_margin),
            ("top_margin", self.top_margin),
            ("depth", self.depth),
            ("width", self.width),
            ("min_length", self.min_length),
            ("end_margin", self.end_margin),
        ]
        .into_iter()
        .filter_map(|(n, v)| v.map(|v| (n, v)))
        .collect()
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CavityInput {
    doc: Option<String>,
    /// The body; may be left out when the part has one body.
    body: Option<String>,
    /// `checkerboard` (slits just over the bottom), `stress_breakers` (hidden vertical
    /// cylinders) or `corrugated` (grooves in long straight walls).
    #[serde(rename = "type")]
    kind: Option<String>,
    /// On or off (on when it is made).
    enabled: Option<bool>,
    /// Corrugated: `outside` (default), `inside` (walls of pockets and holes) or `both`.
    side: Option<String>,
    /// Stress breakers: where the cylinders stand, as [x, y] offsets in mm from the middle of the
    /// footprint on the plate; `[]` goes back to an even pattern.
    positions: Option<Vec<[f64; 2]>>,
    #[serde(flatten)]
    sizes: CavitySizes,
}

fn apply(s: &mut Session, i: CavityInput, adding: bool) -> CommandResult {
    let kind = kind_of(&i.kind)?.ok_or_else(|| {
        invalid(format!(
            "Say which cavity with `type`: {}.",
            KINDS.join(", ")
        ))
    })?;
    let names = body_names(s, i.doc.as_deref())?;
    let body = which_body(&names, i.body.as_deref())?;
    let side = match &i.side {
        Some(t) => Some(Side::parse(t).ok_or_else(|| {
            invalid(format!(
                "`side` must be outside, inside or both, not `{t}`."
            ))
        })?),
        None => None,
    };
    let mut warnings = Vec::new();
    let sculpt = {
        let (_, recipe, _) = store::load(s, i.doc.as_deref())?;
        recipe.sculpt_printed(&body).map(str::to_owned)
    };
    if let Some(sc) = &sculpt
        && i.enabled != Some(false)
    {
        return Err(CommandError::new(
            "sculpt_body",
            format!(
                "`{body}` is printed as its sculpted shape (sculpt `{sc}`): cavities are cut in the CAD solid, so they are refused."
            ),
        )
        .with_hint("Switch `Use sculpt shape` off for the body (print.set_sculpt), or leave the cavities out."));
    }
    let (id, ()) = store::edit(s, i.doc.as_deref(), |r| {
        let at = r
            .cavities
            .iter()
            .position(|c| c.body == body && c.kind.name() == kind.name());
        let at = match (at, adding) {
            (Some(_), true) => {
                return Err(invalid(format!(
                    "`{body}` already has a {} cavity: change it with print.cavity_set.",
                    kind.name().replace('_', " ")
                )));
            }
            (None, false) => {
                return Err(invalid(format!(
                    "`{body}` has no {} cavity yet: make it with print.cavity_add.",
                    kind.name().replace('_', " ")
                )));
            }
            (Some(at), false) => at,
            (None, true) => {
                r.cavities.push(Cavity {
                    body: body.clone(),
                    enabled: true,
                    kind: kind.clone(),
                });
                r.cavities.len() - 1
            }
        };
        let c = &mut r.cavities[at];
        for (n, v) in i.sizes.given() {
            if !c.kind.set(n, v) {
                let has: Vec<&str> = c.kind.sizes().iter().map(|z| z.name).collect();
                return Err(invalid(format!(
                    "A {} cavity has no `{n}`; its sizes are {}.",
                    c.kind.name().replace('_', " "),
                    has.join(", ")
                )));
            }
        }
        if let Some(e) = i.enabled {
            c.enabled = e;
        }
        if let Some(sd) = side {
            match &mut c.kind {
                CavityKind::Corrugated(g) => g.side = sd,
                _ => return Err(invalid("`side` is only for corrugated cavities.")),
            }
        }
        if let Some(p) = &i.positions {
            match &mut c.kind {
                CavityKind::StressBreakers(x) => x.positions = p.clone(),
                _ => return Err(invalid("`positions` is only for stress breakers.")),
            }
        }
        warnings.extend(crate::bottom::notes(&c.kind.sizes()));
        r.validate().map_err(invalid)
    })?;
    warnings.push(
        "Cavities are experimental: they are cut only in the printed object, and a slicer may close thin slits (see docs/PRINT-SUPPORT.md)."
            .to_owned(),
    );
    answer(s, Some(&id), Some(&body), warnings)
}

fn add(s: &mut Session, i: CavityInput) -> CommandResult {
    apply(s, i, true)
}

fn set(s: &mut Session, i: CavityInput) -> CommandResult {
    apply(s, i, false)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemoveInput {
    doc: Option<String>,
    /// The body; may be left out when the part has one body.
    body: Option<String>,
    /// Which cavity to take out: `checkerboard`, `stress_breakers` or `corrugated`.
    #[serde(rename = "type")]
    kind: String,
}

fn remove(s: &mut Session, i: RemoveInput) -> CommandResult {
    let kind = kind_of(&Some(i.kind))?.ok_or_else(|| invalid("Say `type`."))?;
    let names = body_names(s, i.doc.as_deref())?;
    let body = which_body(&names, i.body.as_deref())?;
    let (id, ()) = store::edit(s, i.doc.as_deref(), |r| {
        let before = r.cavities.len();
        r.cavities
            .retain(|c| !(c.body == body && c.kind.name() == kind.name()));
        if before == r.cavities.len() {
            return Err(invalid(format!(
                "`{body}` has no {} cavity to remove.",
                kind.name().replace('_', " ")
            )));
        }
        Ok(())
    })?;
    answer(s, Some(&id), Some(&body), Vec::new())
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListInput {
    doc: Option<String>,
    /// Only this body's.
    body: Option<String>,
}

fn list(s: &mut Session, i: ListInput) -> CommandResult {
    answer(s, i.doc.as_deref(), i.body.as_deref(), Vec::new())
}

pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "print.cavity_add",
        CommandKind::Write,
        "EXPERIMENTAL (the three internal-cavity switches; cut only in the printed object, the model stays as modelled; not printed yet, and a slicer may close thin slits). `type` `checkerboard`: a grid of slits `slit_width` 0.4 to 0.8 mm wide and `height` 0.5 mm high from `start_z` 0.5 mm over the bottom, squares at most `pitch` 20 to 25 mm across, kept `wall` from the outer wall; `type` `stress_breakers`: `count` 4 closed vertical cylinders `diameter` 1 to 2 mm from `bottom_margin` 1.5 mm over the bottom to `top_margin` 1.5 mm under the top, hidden inside (optional `positions` as [x, y] offsets from the footprint's middle); `type` `corrugated`: vertical grooves `depth` 0.5 to 1.0 mm, `width` up to 1.0 mm, every `pitch` along long straight walls (`min_length`), `side` outside, inside or both. Sizes outside the recommended ranges warn; nonsense is refused. Refused for a body printed as its sculpted shape. The answer says what was cut (volumes, positions) and the share of the cross-section left at the weakest layer. Example: {\"body\": \"Solid1\", \"type\": \"checkerboard\"}.",
        add,
    );
    r.add(
        MODULE,
        "print.cavity_set",
        CommandKind::Write,
        "Change a cavity of a body (same fields as print.cavity_add; `type` says which one): sizes, `enabled`, `side`, `positions`. Example: {\"body\": \"Solid1\", \"type\": \"stress_breakers\", \"count\": 9, \"diameter\": 1.2}.",
        set,
    );
    r.add(
        MODULE,
        "print.cavity_remove",
        CommandKind::Write,
        "Take a cavity out of the recipe. Example: {\"body\": \"Solid1\", \"type\": \"corrugated\"}.",
        remove,
    );
    r.add(
        MODULE,
        "print.cavity_list",
        CommandKind::Read,
        "The cavities of the part as set and as worked out against the bodies as they stand: for each, whether it was made, why not, what was removed (mm3), where, and the share of the cross-section left at the weakest layer (`strength`). Example: {}.",
        list,
    );
}
