//! The look of a view's lines: the hatching of what a section cuts (pattern, angle, spacing, a
//! fill of its own for each cut region) and how hidden edges, tangent edges and cosmetic threads
//! are drawn. The settings are kept on the view (`crate::viewstyle`); only a change of the hidden
//! edges needs the view drawn again from its model, the rest is how the same lines are painted.

use super::markup::Work;
use super::*;
use crate::model::{BROKEN_OUT, VISIBLE_ONLY};
use crate::projection::{HIDDEN, SMOOTH};
use crate::viewstyle::{
    FillStyle, HIDDEN_MODES, SCALE_RANGE, TANGENT_MODES, ViewStyle, all_patterns, fills, is_dots,
};

/// The fills of a view as they came out, for the answer.
fn fills_json(b: &Built, sheet: usize, id: i64) -> Value {
    let Some(view) = b.drawing.sheets[sheet].view(id) else {
        return json!([]);
    };
    let Some(p) = b.state.get(&id).and_then(|s| s.projection.as_ref()) else {
        return json!([]);
    };
    Value::Array(
        fills(view, p)
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let (angles, spacing) = f
                    .pattern
                    .as_ref()
                    .map_or((vec![], 0.0), |h| (h.angles.clone(), h.spacing));
                json!({"region": i + 1, "pattern": f.key, "angles": angles, "spacing": spacing,
                       "lines": f.lines.len(), "dots": f.dots.len(), "solid": !f.solid.is_empty(),
                       "component": (!f.part.is_empty()).then_some(&f.part)})
            })
            .collect(),
    )
}

fn checked_view(w: &Work) -> Result<View, CommandError> {
    w.d.sheets[w.at]
        .view(w.view)
        .cloned()
        .ok_or_else(|| invalid("The view is not there."))
}

/// An angle as degrees in [0, 180): a run of lines at 225 degrees is the run at 45.
fn half_turn(a: f64) -> f64 {
    let r = a.rem_euclid(180.0);
    if (r - 180.0).abs() < 1e-12 { 0.0 } else { r }
}

// ------------------------------------------------------------------ hatching

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct HatchInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// A section view or a broken-out section.
    view: Ref,
    /// The pattern (see drawing.hatch_patterns): `steel` (lines at 45 degrees), `aluminium`, `plastic`, `plywood`, `concrete`, `glass`, `solid`, `none`, `ansi31`, `ansi37`, `cross` or `dots`; `material` goes back to the pattern of the model's material (for a region: the view's own). Left as it is when left out or blank.
    pattern: Option<String>,
    /// Turn the first run of lines to this angle, degrees anticlockwise from the paper's horizontal (a cross-hatch keeps its runs crossed). Left as it is when left out.
    angle: Option<f64>,
    /// Multiply the pattern's spacing by this, 0.1 to 20. Left as it is when left out.
    scale: Option<f64>,
    /// Give only this cut region (numbered 1 up from the left of the view) the pattern, angle and scale.
    region: Option<f64>,
    /// In a section of an assembly: give only this component the pattern, angle and scale, by name (or a sub-assembly, for everything in it). It keeps them wherever it is cut in the view.
    component: Option<String>,
    /// In a section of an assembly: `different` (each component is hatched its own way, turned or spaced unlike its neighbours; how a section starts) or `same`. Left as it is when left out or blank.
    components: Option<String>,
    /// Hatch neighbouring regions differently by themselves: every second turned a quarter, every third and fourth closer.
    alternate: Option<bool>,
    /// Forget the angle, scale and every region's own fill first.
    reset: Option<bool>,
}

fn set_hatch(session: &mut Session, i: HatchInput) -> CommandResult {
    let mut w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.view))?;
    let view = checked_view(&w)?;
    if !matches!(view.kind.as_str(), SECTION | BROKEN_OUT) {
        return Err(invalid(format!(
            "{} is a {} view and cuts nothing: only a section view or a broken-out section is hatched.",
            view.label(),
            view.kind
        )));
    }
    if !view.hatch {
        return Err(invalid(format!(
            "{} is set not to fill what it cuts: turn `hatch` on with drawing.set_view first.",
            view.label()
        )));
    }
    let patterns = all_patterns();
    // (a dialog sends an empty word for "keep it as it is"; `material` is the model's own)
    let chosen = i.pattern.clone().filter(|p| !p.is_empty());
    if let Some(p) = chosen.as_deref()
        && p != "material"
        && !patterns.contains_key(p)
    {
        let names: Vec<&str> = patterns.keys().map(String::as_str).collect();
        return Err(invalid(format!("There is no hatch pattern `{p}`."))
            .with_hint(format!("The patterns are: {}.", names.join(", "))));
    }
    if let Some(a) = i.angle
        && !a.is_finite()
    {
        return Err(invalid("`angle` must be a number of degrees."));
    }
    if let Some(s) = i.scale
        && !(s.is_finite() && (SCALE_RANGE.0..=SCALE_RANGE.1).contains(&s))
    {
        return Err(invalid(format!(
            "`scale` must lie from {} to {}; {s} does not.",
            SCALE_RANGE.0, SCALE_RANGE.1
        )));
    }
    let mut style = ViewStyle::of(&view);
    if i.reset.unwrap_or(false) {
        style.fill = FillStyle::default();
        style.regions.clear();
        style.alternate = false;
        style.same = false;
        style.parts.clear();
    }
    match i.components.as_deref().unwrap_or("") {
        "" => {}
        "different" => style.same = false,
        "same" => style.same = true,
        other => {
            return Err(invalid(format!(
                "`components` is `different` or `same`; `{other}` is not."
            )));
        }
    }
    if let Some(a) = i.alternate {
        style.alternate = a;
    }
    let angle = i.angle.map(half_turn);
    let region = match i.region {
        None => None,
        Some(n) if n >= 1.0 && n.fract() == 0.0 && n <= 10_000.0 => Some(n as usize),
        Some(_) => return Err(invalid("Regions are numbered 1, 2, 3 and so on.")),
    };
    let chosen = chosen.map(|p| if p == "material" { String::new() } else { p });
    let component = match i.component.as_deref().map(str::trim).unwrap_or("") {
        "" => None,
        _ if region.is_some() => {
            return Err(invalid("Give `region` or `component`, not both."));
        }
        name => {
            let parts: Vec<(String, String)> = w
                .prior
                .state
                .get(&view.id)
                .and_then(|s| s.projection.as_ref())
                .map(|p| p.parts.iter().filter(|c| !c.whole))
                .into_iter()
                .flatten()
                .map(|c| (c.key.clone(), c.name.clone()))
                .collect();
            if parts.is_empty() {
                return Err(invalid(format!(
                    "{} does not tell components apart: it cuts a part, or was drawn before it could (drawing.update with `all` draws it again).",
                    view.label()
                )));
            }
            Some(super::sectionparts::key_named(&parts, name)?)
        }
    };
    let one_only = region.is_some() || component.is_some();
    if let Some(key) = component {
        let own = style.parts.entry(key.clone()).or_default();
        if let Some(p) = &chosen {
            own.pattern = p.clone();
        }
        if angle.is_some() {
            own.angle = angle;
        }
        if let Some(s) = i.scale {
            own.scale = s;
        }
        if *own == FillStyle::default() {
            style.parts.shift_remove(&key);
        }
    }
    match region {
        Some(n) => {
            let have = w
                .prior
                .state
                .get(&view.id)
                .and_then(|s| s.projection.as_ref())
                .map_or(0, |p| fills(&view, p).len());
            if n > have {
                return Err(invalid(format!(
                    "{} has {have} cut region(s); there is no region {n}.",
                    view.label()
                )));
            }
            if style.regions.len() < n {
                style.regions.resize(n, FillStyle::default());
            }
            let r = &mut style.regions[n - 1];
            if let Some(p) = &chosen {
                r.pattern = p.clone();
            }
            if angle.is_some() {
                r.angle = angle;
            }
            if let Some(s) = i.scale {
                r.scale = s;
            }
            // (trailing blank entries say nothing)
            while style.regions.last() == Some(&FillStyle::default()) {
                style.regions.pop();
            }
        }
        None if one_only => {}
        None => {
            if angle.is_some() {
                style.fill.angle = angle;
            }
            if let Some(s) = i.scale {
                style.fill.scale = s;
            }
        }
    }
    let (id, at) = (w.view, w.at);
    if let Some(v) = w.d.sheets[at].views.iter_mut().find(|v| v.id == id) {
        if !one_only && let Some(p) = &chosen {
            v.hatch_pattern = p.clone();
        }
        style.put_on(v);
    }
    store(session, &w.doc, &w.d)?;
    let b = settle(session, &w.doc, false)?;
    let regions = fills_json(&b, at, id);
    Ok(effect(
        &b,
        json!({"view": id, "angle": style.fill.angle, "scale": style.fill.scale,
               "alternate": style.alternate, "components": if style.same { "same" } else { "different" },
               "regions": regions}),
    ))
}

// ------------------------------------------------------------------ edges

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EdgesInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    view: Ref,
    /// Hidden edges: `off` (not drawn), `dashed`, or `inherit` (what the parent view or the sheet does). Left as it is when left out.
    hidden: Option<String>,
    /// Tangent edges (where two faces meet smoothly): `off` (not drawn, the usual), `thin` (the thin pen), `shown` (as a seen edge) or `dashed` (thin and dashed). Left as it is when left out.
    tangent: Option<String>,
    /// Draw the cosmetic threads (the thin lines a drawing uses for a thread). Left as it is when left out.
    threads: Option<bool>,
}

fn set_edges(session: &mut Session, i: EdgesInput) -> CommandResult {
    let mut w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.view))?;
    let old = w.d.clone();
    let view = checked_view(&w)?;
    let hidden = i.hidden.filter(|s| !s.is_empty());
    let tangent = i.tangent.filter(|s| !s.is_empty());
    if let Some(h) = &hidden
        && !HIDDEN_MODES.contains(&h.as_str())
    {
        return Err(invalid(format!(
            "`hidden` is one of {}; `{h}` is not.",
            HIDDEN_MODES.join(", ")
        )));
    }
    if let Some(t) = &tangent
        && !TANGENT_MODES.contains(&t.as_str())
    {
        return Err(invalid(format!(
            "`tangent` is one of {}; `{t}` is not.",
            TANGENT_MODES.join(", ")
        )));
    }
    if hidden.is_some() && view.kind == BROKEN_OUT {
        return Err(invalid(
            "A broken-out section draws hidden edges as its parent does: change the parent view.",
        ));
    }
    let mut style = ViewStyle::of(&view);
    // (tangent edges are made with the lines only when they are drawn: turning them on or off
    // draws the view again)
    let was_off = style.tangent == "off";
    if let Some(t) = tangent {
        style.tangent = t;
    }
    if let Some(t) = i.threads {
        style.threads = t;
    }
    let (id, at) = (w.view, w.at);
    let mut display_changed = false;
    if let Some(v) = w.d.sheets[at].views.iter_mut().find(|v| v.id == id) {
        style.put_on(v);
        if let Some(h) = &hidden {
            let d = match h.as_str() {
                "off" => VISIBLE_ONLY,
                "dashed" => WITH_HIDDEN,
                _ => "",
            };
            display_changed = v.display != d;
            v.display = d.to_owned();
        }
    }
    let b = if display_changed || was_off != (style.tangent == "off") {
        super::viewfx::redraw_or_undo(session, &w.doc, &old, &w.d, at, id)?
    } else {
        store(session, &w.doc, &w.d)?;
        settle(session, &w.doc, false)?
    };
    let p = b.state.get(&id).and_then(|s| s.projection.as_ref());
    let count = |k: &str| p.map_or(0, |p| p.of_kind(k).len());
    let threads = count(crate::threads::THREAD) + count(crate::threads::THREAD_HIDDEN);
    let display = b.drawing.sheets[at]
        .view(id)
        .map(|v| b.drawing.view_display(&b.drawing.sheets[at], v))
        .unwrap_or_default();
    Ok(effect(
        &b,
        json!({"view": id, "display": display, "tangent": style.tangent, "threads": style.threads,
        "drawn": {
            "hidden": count(HIDDEN),
            "tangent": if style.tangent == "off" { 0 } else { count(SMOOTH) },
            "thread": if style.threads { threads } else { 0 },
        }}),
    ))
}

// ------------------------------------------------------------------ patterns

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PatternsInput {}

fn hatch_patterns_list(_session: &mut Session, _i: PatternsInput) -> CommandResult {
    let list: Vec<Value> = all_patterns()
        .iter()
        .map(|(k, h)| {
            let kind = if h.solid {
                "solid"
            } else if is_dots(h) {
                "dots"
            } else if h.angles.is_empty() {
                "none"
            } else {
                "lines"
            };
            json!({"key": k, "name": h.name, "kind": kind, "angles": h.angles, "spacing": h.spacing})
        })
        .collect();
    Ok(Output::new(json!({"patterns": list})))
}

pub(super) fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "drawing.set_hatch", CommandKind::Write,
        "Change the hatching of a section view or broken-out section: the `pattern` (drawing.hatch_patterns lists them: lines, cross-hatch, dots, solid), its `angle` in degrees and a `scale` on its spacing. With `region` (1 up from the left of the view) only that cut region changes, and with `component` only the regions of that component of an assembly. The components of an assembly are hatched unlike their neighbours by themselves (`components: \"same\"` stops that; a hatch you give a region or a component is kept as it is); `alternate` turns every second region a quarter by itself. The answer gives each region's pattern, angles, spacing and how many lines it came to. Example: {\"view\": 3, \"pattern\": \"cross\", \"angle\": 30, \"scale\": 1.5}",
        set_hatch);
    r.add(MODULE, "drawing.set_edges", CommandKind::Write,
        "Choose how a view draws hidden edges (`off`, `dashed`, `inherit`), tangent edges where faces meet smoothly (`off`, `thin`, `shown`, `dashed`) and whether it draws cosmetic threads. The answer says how many of each are drawn. Example: {\"view\": 2, \"hidden\": \"dashed\", \"tangent\": \"off\", \"threads\": true}",
        set_edges);
    r.add(MODULE, "drawing.hatch_patterns", CommandKind::Read,
        "List the hatch patterns a section can be filled with: their key, name, kind (lines, dots, solid, none), the angles of their runs of lines and the spacing in paper millimetres.",
        hatch_patterns_list);
}
