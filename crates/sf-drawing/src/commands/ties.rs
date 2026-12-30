//! Tying what is written on a view to the model again, when what it was made on is gone.

use super::markup::note_of;
use super::*;
use crate::circles::{pick_round, rounds_of};
use crate::model::CENTRELINE;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TieInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// The dimension, mark or note, by id (also the id of a section or detail view, or of a hole table, with `keep`).
    annotation: i64,
    /// For what is made on one circle or one chamfer: a point on it (or at the circle's middle), in millimetres from the view's middle. Where it stands now when left out.
    at: Option<[f64; 2]>,
    /// For a dimension between points, an angle or a centre line: the new points, as in drawing.add_dimension. The ones it has now when left out.
    points: Option<Vec<PointSpec>>,
    /// Leave it as it stands and take the mark off: it has been checked and is right. It is then tied to nothing, and marked again the next time the model changes.
    #[serde(default)]
    keep: bool,
    /// How near a circle, a corner or a chamfer a point must be, in millimetres. 3 when left out.
    reach: Option<f64>,
}

fn nothing(what: &str, at: (f64, f64), view: &View) -> CommandError {
    CommandError::new(
        "nothing_there",
        format!(
            "There is no {what} of the model at ({:.2}, {:.2}) on {} to tie it to.",
            at.0,
            at.1,
            view.label()
        ),
    )
    .with_hint("Give `at` (or `points`) on the thing it is about, `keep: true` if it is right as it stands, or remove it with drawing.remove_annotation.")
}

fn tie_annotation(session: &mut Session, i: TieInput) -> CommandResult {
    let doc = drawing_id(session, i.doc.as_deref())?;
    let (_, prior) = built(session, Some(&doc))?;
    let mut d = load(session, &doc)?;
    let at = sheet_index(&d, i.sheet.as_ref())?;
    let id = i.annotation;
    let sheet = &mut d.sheets[at];
    let found = sheet.annotations.iter().position(|a| a.id == id);
    if i.keep {
        if let Some(k) = found {
            follow::accept_note(&mut sheet.annotations[k]);
        } else if let Some(v) = sheet.views.iter_mut().find(|v| v.id == id) {
            follow::accept_view(v);
        } else if let Some(t) = sheet.tables.iter_mut().find(|t| t.id == id) {
            follow::accept_table(t);
        } else {
            return Err(unknown(id));
        }
        store(session, &doc, &d)?;
        let b = settle(session, &doc, false)?;
        return Ok(effect(&b, json!({"annotation": id, "kept": true})));
    }
    let Some(k) = found else {
        if sheet.views.iter().any(|v| v.id == id) {
            return Err(invalid(
                "That is a view: give its cut line or its circle again with drawing.set_view (`cut`, `centre`), which ties it to what is there, or say `keep: true`.",
            ));
        }
        return Err(unknown(id));
    };
    let note = sheet.annotations[k].clone();
    if !follow::follows(&note) {
        return Err(invalid(format!(
            "Annotation {id} is a {}, which stays where it is put and is not tied to the model.",
            note.kind
        )));
    }
    let shown = prior
        .drawing
        .sheet(d.sheets[at].id)
        .ok_or_else(|| invalid("The sheet is not there."))?;
    let view = shown
        .view(note.view)
        .ok_or_else(|| invalid("The view it was on is not there any more."))?;
    let tier = tier_of(session, &prior, shown, view).ok_or_else(|| {
        CommandError::new(
            "view_out_of_date",
            format!(
                "{} does not show its model as it is now, so nothing can be tied to it.",
                view.label()
            ),
        )
        .with_hint("Use drawing.update first.")
    })?;
    let reach = i.reach.unwrap_or(SNAP);
    let mut n = note;
    let here = n
        .points
        .first()
        .filter(|p| p.len() >= 2)
        .map_or((0.0, 0.0), |p| (p[0], p[1]));
    if let Some(p) = i.at {
        finite2("`at`", p)?;
    }
    let asked = i.at.map_or(here, |p| (p[0], p[1]));
    let one_circle = matches!(n.kind.as_str(), RADIUS | DIAMETER | CENTRE_MARK | NOTE)
        || n.kind == LEADER && !follow::is_chamfer(&n);
    if one_circle {
        let rounds = prior
            .state
            .get(&view.id)
            .and_then(|s| s.projection.as_ref())
            .map(rounds_of)
            .unwrap_or_default();
        let spot = crate::fx::unbroken(view, asked);
        let round = pick_round(&rounds, spot, reach)
            .ok_or_else(|| nothing("circle or arc", asked, view))?;
        let middle = crate::fx::broken(view, round.centre);
        let r = tier
            .ring(middle, Want::Exactly(round.radius))
            .ok_or_else(|| nothing("circle or arc", asked, view))?;
        n.anchors = vec![Some(r)];
        if matches!(n.kind.as_str(), RADIUS | DIAMETER) {
            // the arrow goes to where the circle was picked; else it stays on the side it was
            let old = match (i.at, n.points.as_slice()) {
                (None, [c, q, ..]) if c.len() >= 2 && q.len() >= 2 => (q[0] - c[0], q[1] - c[1]),
                _ => (asked.0 - middle.0, asked.1 - middle.1),
            };
            let towards = if old.0.hypot(old.1) < 1e-9 {
                (1.0, 0.0)
            } else {
                old
            };
            n.points = vec![
                vec![middle.0, middle.1],
                vec![middle.0 + towards.0, middle.1 + towards.1],
            ];
        }
    } else if n.kind == LEADER {
        let r = tier
            .slope_near(asked, reach)
            .ok_or_else(|| nothing("sloped edge", asked, view))?;
        n.anchors = vec![Some(r)];
    } else {
        let (frame, centre, scale, _, _) = view_frame(&prior, shown, view)?;
        let places: Vec<(f64, f64)> = match &i.points {
            Some(l) => l
                .iter()
                .map(|p| match (p.model, p.at) {
                    (Some(m), None) => {
                        let (x, y) = to_paper(m, &frame, centre);
                        Ok(crate::fx::broken(view, (x * scale, y * scale)))
                    }
                    (None, Some(a)) => finite2("`at`", a).map(|()| (a[0], a[1])),
                    _ => Err(invalid("Each point is either `model` or `at`.")),
                })
                .collect::<Result<_, _>>()?,
            None => {
                let l: Vec<(f64, f64)> = n
                    .points
                    .iter()
                    .filter(|p| p.len() >= 2)
                    .map(|p| (p[0], p[1]))
                    .collect();
                match (n.kind.as_str(), l.as_slice()) {
                    (CENTRELINE, [a, b, ..]) => {
                        follow::inner_ends(*a, *b).map_or(l.clone(), |(a, b)| vec![a, b])
                    }
                    _ => l,
                }
            }
        };
        let need = if n.kind == ANGULAR { 3 } else { 2 };
        if places.len() != need {
            return Err(invalid(format!(
                "A {} has {need} points; {} were given.",
                n.kind.replace('_', " "),
                places.len()
            )));
        }
        n.anchors.clear();
        for p in places {
            let r = if n.kind == CENTRELINE {
                tier.end_near(p, reach)
                    .ok_or_else(|| nothing("end of a hole or a shaft", p, view))?
            } else {
                tier.near(p, reach)
                    .ok_or_else(|| nothing("corner or middle of a hole", p, view))?
            };
            n.anchors.push(Some(r));
        }
    }
    let origin = prior
        .drawing
        .view_model(shown, view)
        .and_then(|o| Some((o.reference.resolve(&prior.base)?, o.variant())))
        .ok_or_else(|| invalid("The view has no model."))?;
    let n = tier.settle(&n, &origin.0, origin.1).ok_or_else(|| {
        invalid("That does not hold it: two of its points fall in one place, or the circle is seen from the side.")
    })?;
    d.sheets[at].annotations[k] = n;
    follow::remember(&mut d, tier.origin, &tier.marks);
    store(session, &doc, &d)?;
    let b = settle(session, &doc, false)?;
    Ok(effect(
        &b,
        json!({"annotation": id, "note": note_of(&b, at, id)}),
    ))
}

fn unknown(id: i64) -> CommandError {
    CommandError::new(
        "unknown_annotation",
        format!("There is no annotation {id} on the sheet."),
    )
    .with_hint("List them with drawing.info.")
}

pub(super) fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "drawing.tie_annotation", CommandKind::Write,
        "Tie a dimension, centre mark or line, hole or chamfer note to the model again when drawing.info says it is `sick` or not `tied`: to the circle, corner or chamfer at the place given (or where it stands), whose size it then reads and which it follows. With `keep` it is left as it stands and its mark is taken off, because somebody has checked it. Example: {\"annotation\": 12, \"at\": [25, 0]}",
        tie_annotation);
}
