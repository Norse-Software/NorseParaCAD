//! The commands of the bottom switches (F16.10i, F16.10j): `print.chamfer_brim` and
//! `print.raft`. The options are kept in the print recipe (`extra/print.json`, so undo, redo and
//! save carry them) and worked out against the part every time they are asked about or exported
//! (see [`crate::bottom`]). Registered by [`crate::commands::register`].

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;

use crate::bodies::{body_names, part_bodies};
use crate::bottom::{self, ChamferBrim, RAFT_KINDS, Raft, RaftKind};
use crate::model::MAX_SLOTS;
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

fn check_slot(slot: Option<u32>) -> Result<(), CommandError> {
    if let Some(k) = slot
        && k > MAX_SLOTS
    {
        return Err(invalid(format!(
            "`slot` must be from 1 to {MAX_SLOTS} (0: the body's own), not {k}."
        )));
    }
    Ok(())
}

/// The options as set and as worked out against the part.
fn answer(s: &mut Session, doc: Option<&str>, mut warnings: Vec<String>) -> CommandResult {
    let (id, recipe, _) = store::load(s, doc)?;
    let (_, bodies) = part_bodies(s, Some(&id))?;
    let split = crate::split::split_all(s, Some(&id), &recipe, &bodies)?;
    warnings.extend(split.warnings.iter().cloned());
    let mut v = bottom::options_json(&recipe);
    v["doc"] = json!(id);
    v["worked_out"] = json!(
        split
            .bottoms
            .iter()
            .map(bottom::report_json)
            .collect::<Vec<_>>()
    );
    v["units"] = json!("mm");
    let mut out = Output::new(v);
    out.warnings = warnings;
    Ok(out)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChamferInput {
    doc: Option<String>,
    /// The body; may be left out when the part has one body.
    body: Option<String>,
    /// On or off (on when the option is made).
    enabled: Option<bool>,
    /// The chamfer on the outer edges standing on the plate, mm (recommended 0.5; 45 degrees).
    chamfer: Option<f64>,
    /// The brim's height, mm (recommended 0.2, one layer); lower than the chamfer.
    brim_height: Option<f64>,
    /// How far the brim reaches out from the outer wall, mm (default 5).
    brim_width: Option<f64>,
    /// The brim's filament slot; 0 or left out: the body's own.
    slot: Option<u32>,
    /// Remove the option from the recipe.
    #[serde(default)]
    remove: bool,
}

fn chamfer_brim(s: &mut Session, i: ChamferInput) -> CommandResult {
    check_slot(i.slot)?;
    let names = body_names(s, i.doc.as_deref())?;
    let body = which_body(&names, i.body.as_deref())?;
    let mut warnings = Vec::new();
    let (id, ()) = store::edit(s, i.doc.as_deref(), |r| {
        if i.remove {
            let before = r.chamfer_brims.len();
            r.chamfer_brims.retain(|c| c.body != body);
            if before == r.chamfer_brims.len() {
                return Err(invalid(format!(
                    "`{body}` has no chamfer with brim to remove."
                )));
            }
            return Ok(());
        }
        let at = match r.chamfer_brims.iter().position(|c| c.body == body) {
            Some(at) => at,
            None => {
                r.chamfer_brims.push(ChamferBrim::new(&body));
                r.chamfer_brims.len() - 1
            }
        };
        let c = &mut r.chamfer_brims[at];
        for (name, v) in [
            ("chamfer", i.chamfer),
            ("brim_height", i.brim_height),
            ("brim_width", i.brim_width),
        ] {
            if let Some(v) = v {
                c.set(name, v);
            }
        }
        if let Some(e) = i.enabled {
            c.enabled = e;
        }
        match i.slot {
            Some(0) => c.slot = None,
            Some(k) => c.slot = Some(k),
            None => {}
        }
        if c.enabled
            && let Some(raft) = r.rafts.iter_mut().find(|x| x.body == body && x.enabled)
        {
            raft.enabled = false;
            warnings.push(format!(
                "The raft under `{body}` is switched off: a body on a raft has no edge on the plate to chamfer."
            ));
        }
        let c = &r.chamfer_brims[at];
        warnings.extend(bottom::notes(&c.sizes()));
        r.validate().map_err(invalid)
    })?;
    answer(s, Some(&id), warnings)
}

#[derive(Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
pub struct RaftSizes {
    /// The raft's thickness, mm (anti-warp default 1.0; velcro 4.0, recommended 3 to 5).
    thickness: Option<f64>,
    /// How far the raft reaches past the footprint, mm (default 3; its corners are round).
    margin: Option<f64>,
    /// The air between raft and model, mm (anti-warp recommended 0.2; velcro 0, or 0.1).
    gap: Option<f64>,
    /// Anti-warp: the zipper struts under the outer corners, mm across (recommended 1.0).
    strut_diameter: Option<f64>,
    /// Anti-warp: corners of the footprint sharper than this get a strut, degrees (default 150).
    corner_angle: Option<f64>,
    /// Anti-warp: the circle of the cut-out in the raft's first layer, mm across (default 10).
    cut_diameter: Option<f64>,
    /// Anti-warp: the width of each arm of the X, mm (default 2).
    cut_width: Option<f64>,
    /// Anti-warp: how deep the cut-out goes from below, mm (recommended 0.2).
    cut_depth: Option<f64>,
    /// Anti-warp: the arms stop this far from the raft's edge, mm (default 2).
    cut_rim: Option<f64>,
    /// Velcro: each rib's width, mm (recommended 0.4 to 0.5).
    rib_width: Option<f64>,
    /// Velcro: the ribs' height, mm (default 1).
    rib_height: Option<f64>,
    /// Velcro: from the middle of one rib to the next, mm (default 2).
    rib_pitch: Option<f64>,
    /// Velcro: the ribs' direction on the plate, degrees from +X (default 0).
    rib_angle: Option<f64>,
}

impl RaftSizes {
    fn given(&self) -> Vec<(&'static str, f64)> {
        [
            ("thickness", self.thickness),
            ("margin", self.margin),
            ("gap", self.gap),
            ("strut_diameter", self.strut_diameter),
            ("corner_angle", self.corner_angle),
            ("cut_diameter", self.cut_diameter),
            ("cut_width", self.cut_width),
            ("cut_depth", self.cut_depth),
            ("cut_rim", self.cut_rim),
            ("rib_width", self.rib_width),
            ("rib_height", self.rib_height),
            ("rib_pitch", self.rib_pitch),
            ("rib_angle", self.rib_angle),
        ]
        .into_iter()
        .filter_map(|(n, v)| v.map(|v| (n, v)))
        .collect()
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RaftInput {
    doc: Option<String>,
    /// The body; may be left out when the part has one body.
    body: Option<String>,
    /// `anti_warp` (round corners, 0.2 mm air, zipper struts under the outer corners, a circle
    /// and X cut out of its first layer) or `velcro` (thick, with thin ribs that meet the
    /// model). Needed when the raft is made; giving another one changes the kind (its sizes go
    /// back to the defaults).
    #[serde(rename = "type")]
    kind: Option<String>,
    /// On or off (on when the raft is made).
    enabled: Option<bool>,
    /// The raft's filament slot; 0 or left out: the body's own.
    slot: Option<u32>,
    /// Remove the raft from the recipe.
    #[serde(default)]
    remove: bool,
    #[serde(flatten)]
    sizes: RaftSizes,
}

fn raft(s: &mut Session, i: RaftInput) -> CommandResult {
    check_slot(i.slot)?;
    let kind = match &i.kind {
        Some(k) => Some(RaftKind::new(k).ok_or_else(|| {
            invalid(format!(
                "`type` must be one of {}, not `{k}`.",
                RAFT_KINDS.join(", ")
            ))
        })?),
        None => None,
    };
    let names = body_names(s, i.doc.as_deref())?;
    let body = which_body(&names, i.body.as_deref())?;
    let mut warnings = Vec::new();
    let (id, ()) = store::edit(s, i.doc.as_deref(), |r| {
        if i.remove {
            let before = r.rafts.len();
            r.rafts.retain(|x| x.body != body);
            if before == r.rafts.len() {
                return Err(invalid(format!("`{body}` has no raft to remove.")));
            }
            return Ok(());
        }
        let at = match r.rafts.iter().position(|x| x.body == body) {
            Some(at) => {
                if let Some(k) = &kind
                    && k.name() != r.rafts[at].kind.name()
                {
                    r.rafts[at].kind = k.clone();
                }
                at
            }
            None => {
                let Some(k) = kind.clone() else {
                    return Err(invalid(format!(
                        "`{body}` has no raft yet: say which with `type` ({}).",
                        RAFT_KINDS.join(" or ")
                    )));
                };
                r.rafts.push(Raft {
                    body: body.clone(),
                    enabled: true,
                    kind: k,
                    slot: None,
                });
                r.rafts.len() - 1
            }
        };
        let x = &mut r.rafts[at];
        for (n, v) in i.sizes.given() {
            if !x.kind.set(n, v) {
                let has: Vec<&str> = x.kind.sizes().iter().map(|z| z.name).collect();
                return Err(invalid(format!(
                    "A {} raft has no `{n}`; its sizes are {}.",
                    x.kind.name().replace('_', "-"),
                    has.join(", ")
                )));
            }
        }
        if let Some(e) = i.enabled {
            x.enabled = e;
        }
        match i.slot {
            Some(0) => x.slot = None,
            Some(k) => x.slot = Some(k),
            None => {}
        }
        let on = x.enabled;
        warnings.extend(bottom::notes(&x.kind.sizes()));
        if on
            && let Some(c) = r
                .chamfer_brims
                .iter_mut()
                .find(|c| c.body == body && c.enabled)
        {
            c.enabled = false;
            warnings.push(format!(
                "The chamfer with brim of `{body}` is switched off: the body stands on the raft, not on the plate."
            ));
        }
        if on && r.supports.iter().any(|x| x.body == body && x.include) {
            warnings.push(format!(
                "`{body}` has supports: they stand on the plate, and the raft is there too. The print check says when they touch."
            ));
        }
        r.validate().map_err(invalid)
    })?;
    answer(s, Some(&id), warnings)
}

pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "print.chamfer_brim",
        CommandKind::Write,
        "Chamfer with brim (the quick switch against lifting corners): every outer edge where the body stands on the plate gets a `chamfer` (default 0.5 mm, 45 degrees) and a flat brim `brim_height` high (default 0.2 mm) and `brim_width` wide (default 5 mm) goes round it. The brim fills the chamfer's wedge and meets the model `chamfer - brim_height` (0.3 mm) inside the outer wall, so what is left after tearing it off stays inside the part's outline. Made on the exact solid; the brim is its own object (role support, the body's slot unless `slot`). `enabled: false` switches it off, `remove: true` takes it out. Not with a raft. Example: {\"body\": \"Solid1\"}.",
        chamfer_brim,
    );
    r.add(
        MODULE,
        "print.raft",
        CommandKind::Write,
        "A raft under the body (the quick switches against warping); the body then stands on it. `type` `anti_warp`: round corners (`margin` past the footprint), `gap` 0.2 mm of air to the model, zipper struts (`strut_diameter` 1.0 mm, as high as the gap) under the outer corners sharper than `corner_angle`, and a circle with an X cut out of the raft's first layer from below (`cut_diameter`, `cut_width`, `cut_depth` 0.2, `cut_rim`). `type` `velcro`: `thickness` 3 to 5 mm with ribs `rib_width` 0.4 to 0.5 mm wide, `rib_height` high, `rib_pitch` apart, only under the model, meeting it (`gap` 0, or 0.1). The raft is its own object (role support). A zero-gap interface on it: print.region_interface with `target` `raft`. `enabled: false` switches it off, `remove: true` takes it out. Example: {\"body\": \"Solid1\", \"type\": \"anti_warp\"}.",
        raft,
    );
}
