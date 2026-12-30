//! Section views and visual styles of the 3D view, as commands (wave 5, agent 5.3).
//!
//! `view.section` cuts the view open with one to four planes square to x, y or z: any plane takes
//! material away (`combine: any`), or only what every plane takes (`all`: two planes make a quarter
//! cut). The cut faces (caps) are open, filled or hatched, and bodies (or the components of an
//! assembly) can be left whole. For a part the answer says, for each body, its volume, what the
//! cut leaves of it and the area of the cap on each plane, worked out by the kernel (the same
//! cut as `view.render`'s section, `cut_open`). `view.style` sets how the view draws faces and
//! edges: shaded, with edges, hidden edges dashed, wireframe (with hidden edges, dashed or
//! removed), x-ray and outline.
//!
//! Both live in a [`ViewLookLink`] the window shares with the session (as `view.set_display`
//! does): a command marks what it set as asked, the window takes it at its next frame and
//! otherwise writes what it shows, so `view.section` and `view.style` with no change say what
//! the window shows.

use std::sync::{Arc, Mutex};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_kernel::{BoolOp, Shape};

use super::view::{Section, cut_open, part_bodies};

const MODULE: &str = "view";

/// The most planes a section view takes.
pub const MAX_CUT_PLANES: usize = 4;

/// The visual styles, by key, with what each draws (the 3D view's `VisualStyle` has the same
/// keys; a test in the window's crate holds the two lists together).
pub const STYLES: [(&str, &str); 8] = [
    ("shaded", "lit faces, edges as the view's switch says"),
    ("shaded_edges", "lit faces with their edges"),
    (
        "shaded_hidden",
        "lit faces, their edges, and the hidden edges dashed",
    ),
    ("wireframe", "every edge, solid, no faces"),
    ("wireframe_hidden", "the edges, the hidden ones dashed"),
    (
        "hidden_line",
        "the edges that are seen, hidden lines removed",
    ),
    ("xray", "faint faces and every edge"),
    ("outline", "lit faces with only the outline of each body"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum CutAxis {
    X,
    Y,
    Z,
}

impl CutAxis {
    pub fn index(self) -> usize {
        match self {
            CutAxis::X => 0,
            CutAxis::Y => 1,
            CutAxis::Z => 2,
        }
    }

    pub fn of(index: usize) -> CutAxis {
        match index {
            0 => CutAxis::X,
            1 => CutAxis::Y,
            _ => CutAxis::Z,
        }
    }

    fn key(self) -> &'static str {
        ["x", "y", "z"][self.index()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum CutKeep {
    /// Keep the smaller coordinates.
    #[default]
    Below,
    Above,
}

/// One cutting plane.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CutPlane {
    /// The axis the plane is square to: x, y or z.
    pub axis: CutAxis,
    /// Where along the axis, in millimetres.
    pub position: f64,
    /// below (keep the smaller coordinates, the default) or above.
    #[serde(default)]
    pub keep: CutKeep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum CutCombine {
    /// Material goes where any plane takes it.
    #[default]
    Any,
    /// Only where every plane takes it (two planes: a quarter cut).
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum CutCaps {
    /// The inside is seen through the cut.
    Off,
    /// The cut faces filled with colour.
    #[default]
    Colour,
    /// Filled and hatched.
    Hatch,
}

/// A section view as the window shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SectionSpec {
    pub planes: Vec<CutPlane>,
    pub combine: CutCombine,
    pub caps: CutCaps,
    /// The distance between hatch lines, in millimetres.
    pub hatch_mm: f64,
    /// Bodies (or components) left whole, by name.
    pub uncut: Vec<String>,
}

/// What the view shows: its section and its style, and whether a command asked for a change.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewLookState {
    pub section: Option<SectionSpec>,
    /// A key of [`STYLES`].
    pub style: String,
    /// The outline drawn over any style.
    pub outline: bool,
    /// How solid the faces of the x-ray style are.
    pub xray_opacity: f64,
    /// A window writes into this link.
    pub window: bool,
    /// A command changed the section; the window takes it at its next frame.
    pub asked_section: bool,
    /// A command changed the style.
    pub asked_style: bool,
}

impl Default for ViewLookState {
    fn default() -> Self {
        ViewLookState {
            section: None,
            style: "shaded_edges".into(),
            outline: false,
            xray_opacity: 0.25,
            window: false,
            asked_section: false,
            asked_style: false,
        }
    }
}

/// The link between the session and the window, kept in the session.
#[derive(Debug, Clone, Default)]
pub struct ViewLookLink(pub Arc<Mutex<ViewLookState>>);

impl ViewLookLink {
    pub fn get(&self) -> ViewLookState {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub fn update(&self, f: impl FnOnce(&mut ViewLookState)) {
        f(&mut self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner));
    }
}

/// Give the session the window's link (on the session's thread). What a command asked for before
/// the window was there is kept.
pub fn install(session: &mut Session, link: ViewLookLink) {
    let before = session.ext::<ViewLookLink>().get();
    if before.asked_section || before.asked_style {
        link.update(|s| {
            if before.asked_section {
                s.section = before.section.clone();
                s.asked_section = true;
            }
            if before.asked_style {
                s.style = before.style.clone();
                s.outline = before.outline;
                s.xray_opacity = before.xray_opacity;
                s.asked_style = true;
            }
        });
    }
    *session.ext::<ViewLookLink>() = link;
}

fn invalid(m: impl Into<String>) -> CommandError {
    CommandError::new("invalid_input", m)
}

fn kernel_error(e: sf_kernel::KernelError) -> CommandError {
    CommandError::new("render_failed", e.to_string())
}

fn single(p: &CutPlane) -> Result<Section, CommandError> {
    serde_json::from_value(json!({
        "axis": p.axis.key(),
        "position": p.position,
        "keep": match p.keep { CutKeep::Below => "below", CutKeep::Above => "above" },
    }))
    .map_err(|e| invalid(e.to_string()))
}

/// What the section leaves of a shape (`None`: nothing). With `any` each plane cuts in turn;
/// with `all` one box is taken away: the part of space past every plane.
pub fn cut_with(
    shape: &Shape,
    planes: &[CutPlane],
    combine: CutCombine,
) -> Result<Option<Shape>, CommandError> {
    match combine {
        CutCombine::Any => {
            let mut left = shape.clone();
            for p in planes {
                match cut_open(&left, &single(p)?)? {
                    Some(s) => left = s,
                    None => return Ok(None),
                }
            }
            Ok(Some(left))
        }
        CutCombine::All => {
            let Some(b) = shape.bounding_box().map_err(kernel_error)? else {
                return Ok(None);
            };
            let pad = 10.0 + b.size().into_iter().fold(0.0_f64, f64::max);
            let (mut lo, mut hi) = (b.min, b.max);
            for i in 0..3 {
                lo[i] -= pad;
                hi[i] += pad;
            }
            for p in planes {
                let a = p.axis.index();
                match p.keep {
                    CutKeep::Below => lo[a] = lo[a].max(p.position),
                    CutKeep::Above => hi[a] = hi[a].min(p.position),
                }
            }
            if (0..3).any(|i| hi[i] - lo[i] <= 1e-9) {
                return Ok(Some(shape.clone()));
            }
            let size = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
            let block =
                sf_kernel::box_shape(size[0], size[1], size[2], lo, false).map_err(kernel_error)?;
            // one body at a time: bodies that run into each other are lost by one boolean
            let mut left = Vec::new();
            for piece in &shape.pieces() {
                match sf_kernel::boolean(piece, &block, BoolOp::Cut) {
                    Ok(cut) => left.push(cut),
                    Err(e) if e.0.contains("removed all material") => {}
                    Err(e) => return Err(kernel_error(e)),
                }
            }
            Ok(match left.len() {
                0 => None,
                1 => left.pop(),
                _ => Some(sf_kernel::compound(&left.iter().collect::<Vec<_>>())),
            })
        }
    }
}

/// The area of the flat faces of `shape` that lie in the plane: the cap the plane left.
pub fn cap_area(shape: &Shape, plane: &CutPlane) -> Result<f64, CommandError> {
    let a = plane.axis.index();
    let scale = shape
        .bounding_box()
        .map_err(kernel_error)?
        .map_or(1.0, |b| b.size().into_iter().fold(1.0_f64, f64::max));
    let mut area = 0.0;
    for f in shape.faces().map_err(kernel_error)? {
        let Some(fp) = f.face_plane().map_err(kernel_error)? else {
            continue;
        };
        if fp.normal[a].abs() < 1.0 - 1e-9 || (fp.origin[a] - plane.position).abs() > 1e-7 * scale {
            continue;
        }
        area += f.area().map_err(kernel_error)?;
    }
    Ok(area)
}

fn describe(s: &ViewLookState) -> Value {
    json!({
        "section": s.section,
        "style": s.style,
        "outline": s.outline,
        "xray_opacity": s.xray_opacity,
        "window": s.window,
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SectionInput {
    /// The document's id. The active document when left out.
    doc: Option<String>,
    /// One to four planes. Left out (and no `off`): say what the view shows now.
    planes: Option<Vec<CutPlane>>,
    /// any (material goes where any plane takes it, the default) or all (only where every plane
    /// takes it: two planes make a quarter cut).
    #[serde(default)]
    combine: CutCombine,
    /// The cut faces: off (the inside is seen), colour (filled, the default) or hatch.
    #[serde(default)]
    caps: CutCaps,
    /// The distance between hatch lines in millimetres (3 when left out).
    hatch_mm: Option<f64>,
    /// Bodies (or components of an assembly) the cut leaves whole, by name.
    #[serde(default)]
    uncut: Vec<String>,
    /// Take the section away.
    #[serde(default)]
    off: bool,
}

fn section(session: &mut Session, i: SectionInput) -> CommandResult {
    let link = session.ext::<ViewLookLink>().clone();
    if i.off {
        link.update(|s| {
            s.section = None;
            s.asked_section = true;
        });
        return Ok(Output::new(describe(&link.get())));
    }
    let Some(planes) = i.planes else {
        return Ok(Output::new(describe(&link.get())));
    };
    if planes.is_empty() || planes.len() > MAX_CUT_PLANES {
        return Err(invalid(format!(
            "Give one to {MAX_CUT_PLANES} planes (or off: true)."
        )));
    }
    if planes.iter().any(|p| !p.position.is_finite()) {
        return Err(invalid("A plane's `position` must be a number."));
    }
    let hatch_mm = i.hatch_mm.unwrap_or(3.0);
    if !(hatch_mm.is_finite() && (0.1..=100.0).contains(&hatch_mm)) {
        return Err(invalid("`hatch_mm` must be from 0.1 to 100."));
    }
    let spec = SectionSpec {
        planes: planes.clone(),
        combine: i.combine,
        caps: i.caps,
        hatch_mm,
        uncut: i.uncut.clone(),
    };
    // what the cut leaves of each body of a part (an assembly is cut in its window only:
    // `assembly.section` keeps a one-plane cut in its file)
    let mut warning = None;
    let bodies = match part_bodies(session, i.doc.as_deref()) {
        Ok(list) => {
            let mut out = Vec::new();
            for (name, shape) in &list {
                let whole = shape.properties().map(|p| p.volume).unwrap_or(0.0);
                if i.uncut.contains(name) {
                    out.push(json!({"name": name, "volume": whole, "kept_volume": whole,
                        "state": "uncut", "caps": []}));
                    continue;
                }
                let left = cut_with(shape, &planes, i.combine)?;
                let (kept, caps) = match &left {
                    Some(s) => {
                        let kept = s.properties().map(|p| p.volume).unwrap_or(0.0);
                        let mut caps = Vec::new();
                        for p in &planes {
                            caps.push(json!({"axis": p.axis.key(), "position": p.position,
                                "area": cap_area(s, p)?}));
                        }
                        (kept, caps)
                    }
                    None => (0.0, Vec::new()),
                };
                let state = if kept <= 1e-9 * whole.max(1.0) {
                    "removed"
                } else if (whole - kept).abs() <= 1e-6 * whole.max(1.0) {
                    "whole"
                } else {
                    "cut"
                };
                out.push(json!({"name": name, "volume": whole, "kept_volume": kept,
                    "state": state, "caps": caps}));
            }
            for n in &i.uncut {
                if !list.iter().any(|(b, _)| b == n) {
                    warning = Some(format!(
                        "No body is called `{n}`; it is kept for the window (a component of an assembly)."
                    ));
                }
            }
            Some(out)
        }
        Err(_) => None,
    };
    link.update(|s| {
        s.section = Some(spec);
        s.asked_section = true;
    });
    let mut v = describe(&link.get());
    v["bodies"] = json!(bodies);
    let mut out = Output::new(v);
    if let Some(w) = warning {
        out = out.with_warning(w);
    }
    if !link.get().window {
        out = out.with_warning("No window shows the view now; the section is kept for one.");
    }
    Ok(out)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct StyleInput {
    /// shaded, shaded_edges, shaded_hidden (hidden edges dashed), wireframe, wireframe_hidden
    /// (hidden edges dashed), hidden_line (hidden lines removed), xray or outline. Left out: kept.
    style: Option<String>,
    /// Draw the outline (silhouette) of every body over any style.
    outline: Option<bool>,
    /// How solid the faces of the x-ray style are, 0.05 to 1.
    xray_opacity: Option<f64>,
}

fn style(session: &mut Session, i: StyleInput) -> CommandResult {
    if let Some(k) = &i.style
        && !STYLES.iter().any(|(key, _)| key == k)
    {
        return Err(
            invalid(format!("There is no style called `{k}`.")).with_hint(format!(
                "The styles are {}.",
                STYLES.map(|(k, _)| k).join(", ")
            )),
        );
    }
    if let Some(o) = i.xray_opacity
        && !(o.is_finite() && (0.05..=1.0).contains(&o))
    {
        return Err(invalid("`xray_opacity` must be from 0.05 to 1."));
    }
    let link = session.ext::<ViewLookLink>().clone();
    let changed = i.style.is_some() || i.outline.is_some() || i.xray_opacity.is_some();
    if changed {
        link.update(|s| {
            if let Some(k) = i.style {
                s.style = k;
            }
            if let Some(o) = i.outline {
                s.outline = o;
            }
            if let Some(o) = i.xray_opacity {
                s.xray_opacity = o;
            }
            s.asked_style = true;
        });
    }
    let now = link.get();
    let mut v = describe(&now);
    v["styles"] = json!(
        STYLES
            .iter()
            .map(|(k, d)| json!({"key": k, "draws": d}))
            .collect::<Vec<_>>()
    );
    let mut out = Output::new(v);
    if changed && !now.window {
        out = out.with_warning("No window shows the view now; the style is kept for one.");
    }
    Ok(out)
}

pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "view.section",
        CommandKind::Session,
        "Cut the 3D view open with one to four planes square to x, y or z (keep below or above each): combine any (material goes where any plane takes it) or all (only where every plane does: two planes make a quarter cut). Caps (the cut faces) off, colour or hatch; uncut lists bodies or components left whole; off: true takes the cut away; with no planes it says what the view shows. For a part the answer gives each body's volume, what the cut leaves and the cap area on each plane. Example: {\"planes\": [{\"axis\": \"x\", \"position\": 10}, {\"axis\": \"y\", \"position\": 5}], \"combine\": \"all\", \"caps\": \"hatch\"}",
        section,
    );
    r.add(
        MODULE,
        "view.style",
        CommandKind::Session,
        "Set how the 3D view draws faces and edges: shaded, shaded_edges, shaded_hidden (hidden edges dashed), wireframe, wireframe_hidden, hidden_line (hidden lines removed), xray (faint faces, every edge; xray_opacity) or outline; outline: true draws the silhouette over any style. With nothing given it says what the view shows and lists the styles. Example: {\"style\": \"hidden_line\"}",
        style,
    );
}
