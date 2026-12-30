//! View options: a break in a long part, a crop to a rectangle or a circle, a broken-out section,
//! shaded faces, and an assembly drawn pulled apart with balloons from its parts list.
//!
//! The settings are kept on the view (see `crate::fx`); changing one draws the view again, and
//! its children, so the sheet shows what the commands say. A change that leaves the view with
//! nothing to show is taken back, and the answer says why.

use super::markup::Work;
use super::*;
use crate::fx::{Break, Crop, ViewFx, circle_polygon, is_convex};
use crate::model::BROKEN_OUT;

/// Forget the lines of a view and of what is drawn from it, so they are made again.
fn forget(
    session: &mut Session,
    doc: &str,
    d: &Drawing,
    at: usize,
    id: i64,
) -> Result<(), CommandError> {
    let mut ids = vec![id];
    let mut queue = vec![id];
    while let Some(x) = queue.pop() {
        for c in d.sheets[at].children_of(x) {
            ids.push(c.id);
            queue.push(c.id);
        }
    }
    let mut cache = session
        .entry(Some(doc))?
        .1
        .doc
        .extra
        .get(CACHE)
        .map_or_else(Default::default, cache_from_json);
    for i in ids {
        cache.shift_remove(&i);
    }
    session
        .document_mut(Some(doc))?
        .extra
        .insert(CACHE.to_owned(), cache_to_json(&cache));
    Ok(())
}

/// Write the drawing, draw the view (and its children) again, and answer with how it came out.
fn redraw(
    session: &mut Session,
    doc: &str,
    d: &Drawing,
    at: usize,
    id: i64,
) -> Result<Built, CommandError> {
    store(session, doc, d)?;
    forget(session, doc, d, at, id)?;
    settle(session, doc, false)
}

/// Draw again after a change; when the view cannot be drawn with it, put the old drawing back
/// and say why.
pub(super) fn redraw_or_undo(
    session: &mut Session,
    doc: &str,
    old: &Drawing,
    new: &Drawing,
    at: usize,
    id: i64,
) -> Result<Built, CommandError> {
    let b = redraw(session, doc, new, at, id)?;
    if let Some(e) = b
        .state
        .get(&id)
        .map(|s| s.error.clone())
        .filter(|e| !e.is_empty())
    {
        redraw(session, doc, old, at, id)?;
        let label = b.drawing.sheets[at]
            .view(id)
            .map_or_else(|| "The view".to_owned(), View::label);
        return Err(CommandError::new(
            "view_not_drawn",
            format!("{label} could not be drawn that way: {e}."),
        )
        .with_hint("Nothing was changed."));
    }
    Ok(b)
}

fn work_view(w: &Work, what: &str) -> Result<View, CommandError> {
    let v = w.d.sheets[w.at]
        .view(w.view)
        .cloned()
        .ok_or_else(|| invalid("The view is not there."))?;
    if v.kind == BROKEN_OUT {
        return Err(invalid(format!(
            "{what} does not apply to a broken-out section: change its parent view."
        )));
    }
    Ok(v)
}

fn set_fx_of(w: &mut Work, fx: &ViewFx) {
    let id = w.view;
    let at = w.at;
    if let Some(v) = w.d.sheets[at].views.iter_mut().find(|v| v.id == id) {
        v.set_fx(fx);
    }
}

fn extent(p: &crate::projection::Projection, horizontal: bool) -> (f64, f64) {
    if horizontal {
        (p.bounds.0, p.bounds.2)
    } else {
        (p.bounds.1, p.bounds.3)
    }
}

// ------------------------------------------------------------------ the break

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct BreakInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    view: Ref,
    /// The direction the cut runs across: `horizontal` (the view is shortened along its width) or `vertical`. `horizontal` when left out.
    axis: Option<String>,
    /// Where the piece taken out starts and ends, in millimetres on the sheet from the view's middle along the axis, as the view would be drawn unbroken (at its scale). Both are needed unless `remove` is true.
    from: Option<f64>,
    to: Option<f64>,
    /// The room left between the two edges, in millimetres on the sheet. 3 when left out.
    gap: Option<f64>,
    /// Take the break off and draw the view whole.
    remove: Option<bool>,
}

fn set_break(session: &mut Session, i: BreakInput) -> CommandResult {
    let mut w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.view))?;
    let old = w.d.clone();
    let view = work_view(&w, "A break")?;
    if !crate::fx::broken_out_children(&w.d.sheets[w.at], &view).is_empty() {
        return Err(invalid(
            "A broken-out section is on this view: take it off before breaking the view.",
        ));
    }
    let mut fx = view.fx();
    let had = fx.brk.clone();
    let id = w.view;
    if i.remove == Some(true) {
        if had.is_none() {
            return Err(invalid("This view has no break to take off."));
        }
        fx.brk = None;
    } else {
        let horizontal = match i.axis.as_deref() {
            None | Some("horizontal") => true,
            Some("vertical") => false,
            Some(other) => {
                return Err(invalid(format!(
                    "The axis is `horizontal` or `vertical`; `{other}` is neither."
                )));
            }
        };
        let (Some(from), Some(to)) = (i.from, i.to) else {
            return Err(invalid(
                "Say where the cut is: `from` and `to`, in millimetres from the view's middle along the axis.",
            ));
        };
        if !from.is_finite() || !to.is_finite() || from >= to {
            return Err(invalid(format!(
                "`from` must be less than `to` (you gave {from} and {to})."
            )));
        }
        let gap = i.gap.unwrap_or(3.0);
        if !gap.is_finite() || gap < 0.0 || gap >= to - from {
            return Err(invalid(format!(
                "The gap must be 0 or more and less than the piece cut out ({} mm); you gave {gap}.",
                to - from
            )));
        }
        // the view as it would be without a break
        let p = w.projection()?;
        let (mut lo, mut hi) = extent(p, horizontal);
        if let Some(b) = &had
            && b.horizontal == horizontal
        {
            hi += b.removed();
        }
        if had.as_ref().is_some_and(|b| b.horizontal != horizontal) {
            return Err(invalid(
                "The view is already broken the other way: take that break off first (`remove`).",
            ));
        }
        if from <= lo || to >= hi {
            lo = (lo * 100.0).round() / 100.0;
            hi = (hi * 100.0).round() / 100.0;
            return Err(invalid(format!(
                "The break must lie inside the part: along that axis the view runs from {lo} to {hi} mm, and you gave {from} to {to}."
            ))
            .with_hint("Pick `from` and `to` between its two ends."));
        }
        fx.brk = Some(Break {
            horizontal,
            from,
            to,
            gap,
        });
    }
    set_fx_of(&mut w, &fx);
    let at = w.at;
    let b = redraw_or_undo(session, &w.doc, &old, &w.d, at, id)?;
    let scale = b.drawing.view_scale(
        &b.drawing.sheets[at],
        b.drawing.sheets[at]
            .view(id)
            .ok_or_else(|| invalid("The view is not there."))?,
    );
    let p = b.state.get(&id).and_then(|s| s.projection.as_ref());
    let horizontal = fx
        .brk
        .as_ref()
        .or(had.as_ref())
        .is_none_or(|b| b.horizontal);
    let drawn = p.map(|p| {
        let (lo, hi) = extent(p, horizontal);
        hi - lo
    });
    let removed = fx.brk.as_ref().map_or(0.0, Break::removed);
    Ok(effect(
        &b,
        json!({"view": id, "break": fx.brk.as_ref().map(Break::to_json), "removed": removed,
               "drawn_length": drawn, "model_length": drawn.map(|d| (d + removed) / scale)}),
    ))
}

// ------------------------------------------------------------------ the crop

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CropInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    view: Ref,
    /// `rect`, `circle` or `none` (draw the view whole).
    shape: String,
    /// For `rect`: `[x0, y0, x1, y1]` in millimetres on the sheet from the view's middle (after any break).
    #[serde(rename = "box")]
    rect: Option<[f64; 4]>,
    /// For `circle`: its middle, in the same millimetres, and its radius.
    centre: Option<[f64; 2]>,
    radius: Option<f64>,
}

fn set_crop(session: &mut Session, i: CropInput) -> CommandResult {
    let mut w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.view))?;
    let old = w.d.clone();
    let view = work_view(&w, "A crop")?;
    let mut fx = view.fx();
    fx.crop = match i.shape.as_str() {
        "none" => None,
        "rect" => {
            let Some(b) = i.rect else {
                return Err(invalid(
                    "A rectangular crop needs `box`: [x0, y0, x1, y1] in millimetres from the view's middle.",
                ));
            };
            if !b.iter().all(|v| v.is_finite()) || b[0] == b[2] || b[1] == b[3] {
                return Err(invalid(
                    "The crop rectangle needs four numbers and some width and height.",
                ));
            }
            Some(Crop::Rect([
                b[0].min(b[2]),
                b[1].min(b[3]),
                b[0].max(b[2]),
                b[1].max(b[3]),
            ]))
        }
        "circle" => {
            let (Some(c), Some(r)) = (i.centre, i.radius) else {
                return Err(invalid(
                    "A round crop needs `centre` and `radius`, in millimetres from the view's middle.",
                ));
            };
            finite2("`centre`", c)?;
            if !(r.is_finite() && r > 0.0) {
                return Err(invalid("The crop `radius` must be more than zero."));
            }
            Some(Crop::Circle {
                centre: (c[0], c[1]),
                radius: r,
            })
        }
        other => {
            return Err(invalid(format!(
                "The crop shape is `rect`, `circle` or `none`; `{other}` is none of them."
            )));
        }
    };
    if fx.crop.is_none() && view.fx().crop.is_none() {
        return Err(invalid("This view has no crop to take off."));
    }
    let id = w.view;
    set_fx_of(&mut w, &fx);
    let at = w.at;
    let b = redraw_or_undo(session, &w.doc, &old, &w.d, at, id)?;
    let size = b
        .state
        .get(&id)
        .and_then(|s| s.projection.as_ref())
        .map(|p| json!({"width": p.width(), "height": p.height()}));
    Ok(effect(
        &b,
        json!({"view": id, "crop": fx.crop.as_ref().map(Crop::to_json), "size": size}),
    ))
}

// ------------------------------------------------------------------ shading

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ShadeInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    view: Ref,
    /// Paint the faces in greys from a light above and to the left, under the edges. True when left out; false takes the shading off.
    shaded: Option<bool>,
    /// Look from another direction at the same time (`iso` for an isometric view): `front`, `back`, `left`, `right`, `top`, `bottom`, `iso`. Only a base view can. Left as it is when left out.
    orientation: Option<String>,
    /// `visible` (hidden-line removal) or `hidden` (what the faces hide is drawn dashed). Left as it is when left out.
    display: Option<String>,
}

fn set_shading(session: &mut Session, i: ShadeInput) -> CommandResult {
    let mut w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.view))?;
    let old = w.d.clone();
    let view = work_view(&w, "Shading")?;
    if !matches!(view.kind.as_str(), BASE | PROJECTED | AUXILIARY) {
        return Err(invalid(format!(
            "Only a base, projected or auxiliary view can be shaded; {} is a {} view.",
            view.label(),
            view.kind
        )));
    }
    // (a dialog sends an empty word for "keep it as it is")
    let i = ShadeInput {
        orientation: i.orientation.filter(|s| !s.is_empty()),
        display: i.display.filter(|s| !s.is_empty()),
        ..i
    };
    let mut fx = view.fx();
    fx.shaded = i.shaded.unwrap_or(true);
    if let Some(d) = &i.display
        && !["visible", "hidden"].contains(&d.as_str())
    {
        return Err(invalid(format!(
            "`display` is `visible` or `hidden`; `{d}` is neither."
        )));
    }
    if let Some(o) = &i.orientation {
        if crate::hlr::orientation(o).is_none() {
            let names: Vec<&str> = crate::hlr::ORIENTATIONS.iter().map(|o| o.0).collect();
            return Err(invalid(format!("There is no direction `{o}`."))
                .with_hint(format!("The directions are: {}.", names.join(", "))));
        }
        if view.kind != BASE {
            return Err(invalid(format!(
                "Only a base view can look another way; {} is a {} view.",
                view.label(),
                view.kind
            )));
        }
    }
    let id = w.view;
    set_fx_of(&mut w, &fx);
    let at = w.at;
    if let Some(v) = w.d.sheets[at].views.iter_mut().find(|v| v.id == id) {
        if let Some(o) = i.orientation {
            v.orientation = o;
            v.direction.clear();
            v.up.clear();
        }
        if let Some(d) = i.display {
            v.display = d;
        }
    }
    let b = redraw_or_undo(session, &w.doc, &old, &w.d, at, id)?;
    let faces = b
        .state
        .get(&id)
        .and_then(|s| s.projection.as_ref())
        .map_or(0, |p| p.shade.len());
    Ok(effect(
        &b,
        json!({"view": id, "shaded": fx.shaded, "faces": faces}),
    ))
}

// ------------------------------------------------------------------ broken-out sections

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct BrokenOutInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// The view the section goes on (a base, projected or auxiliary view of a part or assembly).
    parent: Ref,
    /// The outline of the cut-away: `rect`, `circle` or `polygon`.
    shape: String,
    /// For `rect`: `[x0, y0, x1, y1]` in millimetres on the sheet from the parent's middle.
    #[serde(rename = "box")]
    rect: Option<[f64; 4]>,
    /// For `circle`: its middle and radius, in the same millimetres.
    centre: Option<[f64; 2]>,
    radius: Option<f64>,
    /// For `polygon`: the corners in order, from the parent's middle. The outline must be convex.
    points: Option<Vec<[f64; 2]>>,
    /// How deep the cutting plane is behind the front of the model, in model millimetres. Half way through when left out.
    depth: Option<f64>,
    /// Fill the faces the cut made. True when left out.
    hatch: Option<bool>,
    hatch_pattern: Option<String>,
}

fn add_broken_out_section(session: &mut Session, i: BrokenOutInput) -> CommandResult {
    let mut w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.parent))?;
    let old = w.d.clone();
    let parent = work_view(&w, "A broken-out section")?;
    if !matches!(parent.kind.as_str(), BASE | PROJECTED | AUXILIARY) {
        return Err(invalid(format!(
            "A broken-out section goes on a base, projected or auxiliary view; {} is a {} view.",
            parent.label(),
            parent.kind
        )));
    }
    let pfx = parent.fx();
    if pfx.brk.is_some() || pfx.crop.is_some() {
        return Err(invalid(
            "A broken-out section cannot go on a view that is broken or cropped: take that off first.",
        ));
    }
    if w.projection().is_err() {
        return Err(CommandError::new(
            "view_not_drawn",
            format!("{} has not been drawn.", parent.label()),
        )
        .with_hint("See drawing.info for why; a view needs its model."));
    }
    let boundary = match i.shape.as_str() {
        "rect" => {
            let Some(b) = i.rect else {
                return Err(invalid(
                    "A rectangular outline needs `box`: [x0, y0, x1, y1] in millimetres from the parent's middle.",
                ));
            };
            if !b.iter().all(|v| v.is_finite()) || b[0] == b[2] || b[1] == b[3] {
                return Err(invalid(
                    "The outline needs four numbers and some width and height.",
                ));
            }
            Crop::Rect([
                b[0].min(b[2]),
                b[1].min(b[3]),
                b[0].max(b[2]),
                b[1].max(b[3]),
            ])
            .polygon()
        }
        "circle" => {
            let (Some(c), Some(r)) = (i.centre, i.radius) else {
                return Err(invalid(
                    "A round outline needs `centre` and `radius`, in millimetres from the parent's middle.",
                ));
            };
            finite2("`centre`", c)?;
            if !(r.is_finite() && r > 0.0) {
                return Err(invalid("The outline `radius` must be more than zero."));
            }
            circle_polygon((c[0], c[1]), r, 64)
        }
        "polygon" => {
            let pts: Vec<(f64, f64)> = i
                .points
                .unwrap_or_default()
                .iter()
                .map(|p| (p[0], p[1]))
                .collect();
            if pts.len() < 3 || pts.iter().any(|p| !p.0.is_finite() || !p.1.is_finite()) {
                return Err(invalid("A polygon outline needs at least three corners."));
            }
            if !is_convex(&pts) {
                return Err(invalid(
                    "The outline must be convex (no corner pointing inwards): use a rectangle, a circle or a convex polygon.",
                ));
            }
            pts
        }
        other => {
            return Err(invalid(format!(
                "The outline is `rect`, `circle` or `polygon`; `{other}` is none of them."
            )));
        }
    };
    if let Some(d) = i.depth
        && !(d.is_finite() && d > 0.0)
    {
        return Err(invalid("`depth` is a distance above zero."));
    }
    let mut v = View::new(BROKEN_OUT);
    v.id = w.d.new_id();
    v.parent = parent.id;
    (v.x, v.y) = (parent.x, parent.y);
    v.hatch = i.hatch.unwrap_or(true);
    v.hatch_pattern = i.hatch_pattern.clone().unwrap_or_default();
    // (a section shows what is cut, not what is hidden in it, whatever its parent shows)
    v.display = "visible".to_owned();
    v.label_visible = false;
    v.set_fx(&ViewFx {
        boundary,
        plane: i.depth,
        ..ViewFx::default()
    });
    let base = base_dir(session, &w.doc)?;
    super::sectionparts::start(&w.d, &w.d.sheets[w.at], &parent, &mut v, &base);
    let id = v.id;
    let at = w.at;
    w.d.sheets[at].views.push(v);
    let b = redraw_or_undo(session, &w.doc, &old, &w.d, at, id)?;
    Ok(effect(&b, json!({"view": id, "parent": parent.id})))
}

// ------------------------------------------------------------------ exploded views with balloons

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExplodedInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// The assembly file, as for drawing.add_view.
    file: String,
    /// The exploded view of the assembly (explode.new), by name.
    explosion: String,
    /// How far through it, 0 (assembled) to 1 (fully pulled apart). 1 when left out.
    t: Option<f64>,
    /// `iso` when left out; any direction of a base view.
    orientation: Option<String>,
    at: Option<[f64; 2]>,
    scale: Option<f64>,
    /// `visible` or `hidden`.
    display: Option<String>,
    name: Option<String>,
    /// Paint the faces in greys as well.
    shaded: Option<bool>,
    /// Put a parts list on the sheet (if it has none) and a balloon on every component, numbered from it. True when left out.
    balloons: Option<bool>,
    /// Draw the path of every step as a dashed line with the step's number. True when left out.
    trails: Option<bool>,
}

/// Put a parts list on the sheet when it has none, and a balloon on each component of the view,
/// out from the middle of the view so none sits on another.
fn balloon_every_part(
    session: &mut Session,
    doc: &str,
    at: usize,
    view: i64,
) -> Result<usize, CommandError> {
    let has_list = {
        let d = load(session, doc)?;
        !d.sheets[at].parts_lists.is_empty()
    };
    if !has_list {
        add_parts_list(
            session,
            ListInput {
                doc: Some(doc.to_owned()),
                sheet: Some(Ref::Id(load(session, doc)?.sheets[at].id)),
                view: Some(Ref::Id(view)),
                at: None,
                corner: None,
                columns: None,
                recurse: false,
                heading: None,
            },
        )?;
    }
    // (the drawing as the commands above left it: the cache of finished drawings is for the next call)
    let prior = settle(session, doc, false)?;
    let d0 = load(session, doc)?;
    let sheet = prior
        .drawing
        .sheet(d0.sheets[at].id)
        .ok_or_else(|| invalid("The sheet is not there."))?;
    let v = sheet
        .view(view)
        .ok_or_else(|| invalid("The view is not there."))?;
    let targets: Vec<BalloonTarget> = {
        let mut generator = std::mem::take(&mut session.ext::<DrawCache>().generator);
        let t = generator.balloon_targets(&prior.drawing, sheet, v, &prior.state, &prior.base);
        session.ext::<DrawCache>().generator = generator;
        t
    };
    if targets.is_empty() {
        return Ok(0);
    }
    let n = targets.len() as f64;
    let centre = (
        targets.iter().map(|t| t.middle.0).sum::<f64>() / n,
        targets.iter().map(|t| t.middle.1).sum::<f64>() / n,
    );
    let mut d = load(session, doc)?;
    let mut made = 0;
    for t in &targets {
        let (dx, dy) = (t.middle.0 - centre.0, t.middle.1 - centre.1);
        let len = dx.hypot(dy);
        let dir = if len < 1e-6 {
            (0.7, 0.7)
        } else {
            (dx / len, dy / len)
        };
        let seat = (t.middle.0 + dir.0 * 22.0, t.middle.1 + dir.1 * 22.0);
        let tip = nearest_corner(t, seat);
        let mut note = Annotation::new(BALLOON);
        note.id = d.new_id();
        note.view = view;
        note.points = vec![vec![tip.0, tip.1]];
        note.offset = vec![seat.0 - tip.0, seat.1 - tip.1];
        note.component = t.component();
        d.sheets[at].annotations.push(note);
        made += 1;
    }
    store(session, doc, &d)?;
    settle(session, doc, false)?;
    Ok(made)
}

fn add_exploded_view(session: &mut Session, i: ExplodedInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let t = i.t.unwrap_or(1.0);
    if !(t.is_finite() && (0.0..=1.0).contains(&t)) {
        return Err(invalid(format!(
            "`t` must be between 0 and 1 (you gave {t}); 0 is assembled and 1 is fully pulled apart."
        )));
    }
    // the assembly and its exploded view are looked at first, so a mistake changes nothing
    let target = session.resolve_path(&i.file, false)?;
    if !target.exists() {
        return Err(CommandError::new(
            "file_not_found",
            format!("{} does not exist.", target.display()),
        )
        .with_hint("Give an assembly file, relative to the project folder or absolute."));
    }
    let document = sf_assembly::read_document(&target)
        .map_err(|e| CommandError::new("unsupported_format", e.0))?;
    if document.kind != DocKind::Assembly {
        return Err(CommandError::new(
            "not_an_assembly",
            format!(
                "{} is a {}, not an assembly.",
                target.display(),
                document.kind.as_str()
            ),
        )
        .with_hint("Only an assembly has exploded views; use drawing.add_view for a part."));
    }
    let explosions = sf_assembly::explode::Explosions::from_model(&document.model);
    let wanted = i.explosion.trim().to_lowercase();
    if !explosions
        .list
        .iter()
        .any(|e| e.name.to_lowercase() == wanted || e.id.to_string() == wanted)
    {
        let names: Vec<String> = explosions.list.iter().map(|e| e.name.clone()).collect();
        return Err(CommandError::new(
            "unknown_explosion",
            format!(
                "The assembly has no exploded view called `{}`.",
                i.explosion
            ),
        )
        .with_hint(if names.is_empty() {
            "It has none yet: make one with explode.new and explode.add_step.".to_owned()
        } else {
            format!("It has: {}.", names.join(", "))
        }));
    }
    let old = load(session, &doc)?;
    let sheet_ref = i.sheet.clone();
    let at = sheet_index(&old, sheet_ref.as_ref())?;
    let sheet_id = old.sheets[at].id;
    let out = add_view(
        session,
        ViewInput {
            doc: Some(doc.clone()),
            sheet: Some(Ref::Id(sheet_id)),
            kind: Kind::Base,
            file: Some(i.file.clone()),
            parent: None,
            orientation: Some(i.orientation.clone().unwrap_or_else(|| "iso".into())),
            direction: None,
            up: None,
            side: None,
            at: i.at,
            scale: i.scale,
            display: i.display.clone(),
            name: Some(i.name.clone().unwrap_or_else(|| "Exploded View".into())),
            cut: None,
            centre: None,
            radius: None,
            angle: None,
            hatch: None,
            hatch_pattern: None,
            variant: None,
        },
    )?;
    let view = out
        .value
        .get("view")
        .and_then(Value::as_i64)
        .ok_or_else(|| invalid("The view was not made."))?;
    let mut d = load(session, &doc)?;
    let at = sheet_index(&d, Some(&Ref::Id(sheet_id)))?;
    if let Some(v) = d.sheets[at].views.iter_mut().find(|v| v.id == view) {
        v.set_fx(&ViewFx {
            exploded: Some((i.explosion.trim().to_owned(), t)),
            shaded: i.shaded == Some(true),
            no_trails: i.trails == Some(false),
            ..ViewFx::default()
        });
    }
    // (if it cannot be drawn pulled apart, the sheet is put back as it was)
    redraw_or_undo(session, &doc, &old, &d, at, view)?;
    let balloons = if i.balloons == Some(false) {
        0
    } else {
        balloon_every_part(session, &doc, at, view)?
    };
    let b = settle(session, &doc, false)?;
    Ok(effect(
        &b,
        json!({"view": view, "explosion": i.explosion, "t": t, "balloons": balloons}),
    ))
}

// ------------------------------------------------------------------ trails on an exploded view

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TrailsInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// The exploded view (or a view projected from it).
    view: Ref,
    /// Draw the dashed path of every step with its number. True when left out; false takes them off.
    show: Option<bool>,
}

fn set_exploded_trails(session: &mut Session, i: TrailsInput) -> CommandResult {
    let mut w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.view))?;
    let old = w.d.clone();
    let view = work_view(&w, "Trails")?;
    // (a projected view takes its trails from the view it comes from)
    let label = view.label();
    let mut origin = view;
    let sheet = w.sheet_of_work();
    while origin.kind != BASE && origin.parent != 0 {
        match sheet.view(origin.parent) {
            Some(p) => origin = p.clone(),
            None => break,
        }
    }
    if origin.fx().exploded.is_none() {
        return Err(invalid(format!(
            "{} is not an exploded view: trails belong to a view made with drawing.add_exploded_view.",
            label
        )));
    }
    let origin_id = origin.id;
    let mut fx = origin.fx();
    fx.no_trails = i.show == Some(false);
    let (id, at) = (w.view, w.at);
    if let Some(v) = w.d.sheets[at].views.iter_mut().find(|v| v.id == origin_id) {
        v.set_fx(&fx);
    }
    let b = redraw_or_undo(session, &w.doc, &old, &w.d, at, id)?;
    let n = b
        .state
        .get(&id)
        .and_then(|s| s.projection.as_ref())
        .map_or(0, |p| p.trails.len());
    Ok(effect(
        &b,
        json!({"view": id, "show": !fx.no_trails, "trails": n}),
    ))
}

pub(super) fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "drawing.set_exploded_trails", CommandKind::Write,
        "Show or hide the trails of an exploded view on a drawing: the path of every step of the exploded view as a dashed line from where the component starts to where the step puts it, with the step's number past its end. Projected views of the exploded view follow it. Example: {\"view\": 2, \"show\": false}",
        set_exploded_trails);
    r.add(MODULE, "drawing.set_break", CommandKind::Write,
        "Break a view: take the piece between `from` and `to` (millimetres on the sheet from the view's middle, along the horizontal or vertical `axis`) out of the middle of a long part and close up the two edges with a gap and a break line. Dimensions across the break keep the true length of the part. `remove` takes the break off. Example: {\"view\": 2, \"axis\": \"horizontal\", \"from\": -15, \"to\": 15, \"gap\": 4}",
        set_break);
    r.add(MODULE, "drawing.set_crop", CommandKind::Write,
        "Crop a view to a rectangle (`box`) or a circle (`centre`, `radius`), in millimetres on the sheet from the view's middle: only what lies inside is drawn. `shape: none` draws the view whole again. Example: {\"view\": 2, \"shape\": \"circle\", \"centre\": [0, 0], \"radius\": 20}",
        set_crop);
    r.add(MODULE, "drawing.set_shading", CommandKind::Write,
        "Paint the faces of a base, projected or auxiliary view in greys (flat shading from a light above and to the left) under its edges, for an isometric or any other view. `shaded: false` takes the shading off. Hidden lines are the view's `display`. Example: {\"view\": 2, \"shaded\": true, \"orientation\": \"iso\"}",
        set_shading);
    r.add(MODULE, "drawing.add_broken_out_section", CommandKind::Write,
        "Add a broken-out section to a view: inside a closed outline (a rectangle, a circle or a convex polygon on the parent) the model is cut by a plane parallel to the paper at `depth` behind its front and drawn over the parent, with the cut faces hatched; the parent's lines under it are not drawn. Example: {\"parent\": 2, \"shape\": \"rect\", \"box\": [-10, -10, 10, 10], \"depth\": 5}",
        add_broken_out_section);
    r.add(MODULE, "drawing.add_exploded_view", CommandKind::Write,
        "Put an assembly on the sheet as one of its exploded views (explode.new): the components stand where the steps of the exploded view put them, `t` of the way through. Unless `trails` is false the path of every step is drawn as a dashed line with its number. Unless `balloons` is false it also puts a parts list on the sheet (if there is none) and a balloon on every component, numbered from the list. Example: {\"file\": \"stack.sforge\", \"explosion\": \"Service\", \"t\": 1, \"orientation\": \"iso\"}",
        add_exploded_view);
}
