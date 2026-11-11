//! Editing what is drawn in a sketch: offset, trim, extend, split, mirror,
//! patterns, move, copy, rotate, scale, fillet and chamfer. The geometry is in
//! `sf-sketch`; these commands read the sketch feature, let it change, solve and
//! write it back, like the drawing commands.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry};
use sf_core::session::Session;
use sf_sketch::{Edit, MirrorAxis, Move, OpError, Side, Sketch};

use super::sketch::{Pt, edit, finite, invalid, made, positive};
use super::types::FeatureRef;

const MODULE: &str = "sketch";

macro_rules! sketch_input {
    ($(#[$m:meta])* $name:ident { $($(#[$fm:meta])* $f:ident : $t:ty),* $(,)? }) => {
        $(#[$m])*
        #[derive(Deserialize, JsonSchema)]
        #[serde(deny_unknown_fields)]
        struct $name {
            /// The part's document id. The active document when left out.
            doc: Option<String>,
            /// The sketch feature, by id or name.
            sketch: FeatureRef,
            $($(#[$fm])* $f: $t,)*
        }
    };
}

#[derive(Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum SideName {
    /// Left of the chain, walking it from its end with the lowest point id. A circle's left is inside.
    Left,
    Right,
    /// Both sides: two copies.
    Both,
    /// Into a closed loop.
    Inside,
    /// Out of a closed loop.
    Outside,
}

#[derive(Deserialize, JsonSchema)]
#[serde(untagged)]
enum EndPick {
    /// `"start"` or `"end"` of the line or arc.
    Name(String),
    /// A place: the end nearer to it is extended.
    Near(Pt),
}

#[derive(Deserialize, JsonSchema)]
#[serde(untagged)]
enum AxisPick {
    /// A line of the sketch, by entity id.
    Line(u64),
    /// `"x"` or `"y"`: the sketch's own axis.
    Axis(String),
}

sketch_input!(OffsetInput {
    /// The lines, arcs, circles, parabolas and hyperbolas to offset. Entities that are joined are
    /// offset as one chain; a parabola or hyperbola on its own.
    entities: Vec<u64>,
    /// How far, in mm (positive).
    distance: f64,
    /// Which side. `left` when left out.
    side: Option<SideName>,
    /// A place on the side the copy should go to; it replaces `side`.
    toward: Option<Pt>,
    /// Make the copies construction geometry. (`keep_construction` is the same flag.)
    #[serde(default, alias = "keep_construction")]
    construction: bool,
});
sketch_input!(TrimInput {
    /// The line, arc or circle to cut.
    entity: u64,
    /// A place on the piece to remove: it goes, between the nearest crossings on either side.
    at: Pt,
});
sketch_input!(ExtendInput {
    /// The line or arc to make longer.
    entity: u64,
    /// `"start"`, `"end"`, or a place `[u, v]` (the end nearer to it).
    end: EndPick,
});
sketch_input!(SplitInput {
    /// The line or arc to cut in two.
    entity: u64,
    /// Where: the point of the entity nearest to this place.
    at: Pt,
});
sketch_input!(MirrorInput {
    entities: Vec<u64>,
    /// A line of the sketch (entity id), or `"x"` or `"y"` for the sketch's axes.
    axis_line: AxisPick,
    /// Hold the copies symmetric to the originals (needs a line as axis) and equal in radius.
    #[serde(default)]
    constrain: bool,
});
sketch_input!(PatternLinearInput {
    entities: Vec<u64>,
    /// How many in all, the original included (at least 2).
    count: usize,
    /// The step from one to the next, `[dx, dy]` in mm.
    spacing: Option<Pt>,
    /// Instead of `spacing`: a direction `[x, y]` (any length) ...
    direction: Option<Pt>,
    /// ... and the step along it, in mm.
    distance: Option<f64>,
});
sketch_input!(PatternCircularInput {
    entities: Vec<u64>,
    /// How many in all, the original included (at least 2).
    count: usize,
    /// The point to turn about.
    center: Pt,
    /// The angle the whole pattern covers, degrees. 360 when left out: the copies are then evenly round the full circle.
    total_angle_deg: Option<f64>,
});
sketch_input!(ShiftInput {
    entities: Vec<u64>,
    /// `[dx, dy]` in mm.
    delta: Pt,
});
sketch_input!(RotateInput {
    entities: Vec<u64>,
    /// Counter-clockwise, degrees.
    angle_deg: f64,
    about: Pt,
    /// Leave the originals and make rotated copies.
    #[serde(default)]
    copy: bool,
});
sketch_input!(ScaleInput {
    entities: Vec<u64>,
    /// Positive; 2 doubles the size, 0.5 halves it.
    factor: f64,
    about: Pt,
    /// Leave the originals and make scaled copies.
    #[serde(default)]
    copy: bool,
});
sketch_input!(FilletInput {
    /// The corner as a place: the nearest point where exactly two lines end.
    corner: Option<Pt>,
    /// Or the corner as its two lines (entity ids that share an end point).
    entities: Option<Vec<u64>>,
    /// The radius of the round, in mm.
    radius: f64,
    /// Also give the arc a radius dimension.
    #[serde(default)]
    dimension: bool,
});
sketch_input!(ChamferInput {
    corner: Option<Pt>,
    entities: Option<Vec<u64>>,
    /// How far along the first line, in mm, and along the second too unless `distance2` is given.
    distance: f64,
    distance2: Option<f64>,
});

fn failed(e: OpError) -> CommandError {
    invalid(e.0)
}

/// What an operation did, in the form the commands answer with.
fn report(sk: &Sketch, e: &Edit) -> Value {
    let mut v = made(sk, &e.created);
    v["changed"] = json!(e.changed);
    v["removed"] = json!(e.removed);
    v["constraints"] = json!(e.constraints);
    v["dropped_constraints"] = json!(e.dropped_constraints);
    v
}

fn lines_of(entities: &Option<Vec<u64>>) -> Result<Option<[u64; 2]>, CommandError> {
    match entities.as_deref() {
        None => Ok(None),
        Some([a, b]) => Ok(Some([*a, *b])),
        Some(other) => Err(invalid(format!(
            "A corner is two lines: `entities` needs 2 ids, not {}.",
            other.len()
        ))),
    }
}

fn corner_given(corner: &Option<Pt>, lines: &Option<[u64; 2]>) -> Result<(), CommandError> {
    match (corner, lines) {
        (None, None) => Err(invalid(
            "Say which corner: `corner` (a place) or `entities` (its two lines).",
        )),
        (Some(_), Some(_)) => Err(invalid("Give `corner` or `entities`, not both.")),
        (Some(p), None) => finite("`corner`", *p),
        _ => Ok(()),
    }
}

fn entities_given(ids: &[u64]) -> Result<(), CommandError> {
    if ids.is_empty() {
        return Err(invalid("`entities` is empty: name at least one entity."));
    }
    Ok(())
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "sketch.offset", CommandKind::Write,
        "Offset lines, arcs and circles by a distance. Entities that are joined are offset as one chain: lines move parallel, arcs keep their centre and gain or lose the distance in radius, corners are where the neighbouring copies meet, so a closed chain stays closed. `side` is left or right (walking the chain from its end with the lowest point id), both, or inside / outside for a closed loop; `toward` picks the side by a place instead. A parabola or hyperbola is offset on its own (not joined to other chosen curves), walked from its end with the lower point id, as a chain of tangent arcs that stays within 0.01 mm of the true offset curve; refused when the distance on its inside reaches its tightest radius. Refused, with the entity named, when an arc would shrink to nothing or a line would be squeezed out. The copies are new geometry; the originals stay. Returns the new entity ids.",
        |s: &mut Session, i: OffsetInput| {
            entities_given(&i.entities)?;
            positive("`distance`", i.distance)?;
            if let Some(p) = i.toward {
                finite("`toward`", p)?;
            }
            let side = match i.side.unwrap_or(SideName::Left) {
                SideName::Left => Side::Left,
                SideName::Right => Side::Right,
                SideName::Both => Side::Both,
                SideName::Inside => Side::Inside,
                SideName::Outside => Side::Outside,
            };
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let e = sk.offset(&i.entities, i.distance, side, i.toward, i.construction).map_err(failed)?;
                Ok(report(sk, &e))
            })
        });
    r.add(MODULE, "sketch.trim", CommandKind::Write,
        "Remove the piece of a line, arc, circle, parabola or hyperbola at a picked place, between its nearest crossings with other entities on either side. A line, arc or conic cut in the middle becomes two (a conic's pieces share its frame, so they stay one curve); one cut at an end is shortened; a circle crossed at two places or more becomes an arc. New ends are joined to a point already there or held on the entity that cuts them. Refused when the entity crosses nothing. Returns the new entities (the second piece), the changed ones, and the constraints that no longer fit and were dropped.",
        |s: &mut Session, i: TrimInput| {
            finite("`at`", i.at)?;
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let e = sk.trim(i.entity, i.at).map_err(failed)?;
                Ok(report(sk, &e))
            })
        });
    r.add(MODULE, "sketch.extend", CommandKind::Write,
        "Make a line, arc, parabola or hyperbola longer at one end, up to the nearest entity it would meet. `end` is \"start\", \"end\" or a place (the end nearer to it). The new end is held on the entity it reaches. Refused when nothing is in the way.",
        |s: &mut Session, i: ExtendInput| {
            let at = match &i.end {
                EndPick::Near(p) => {
                    finite("`end`", *p)?;
                    None
                }
                EndPick::Name(n) => match n.as_str() {
                    "start" => Some(true),
                    "end" => Some(false),
                    other => {
                        return Err(invalid(format!("`end` is \"start\", \"end\" or a place [u, v], not \"{other}\".")));
                    }
                },
            };
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let start = match (at, &i.end) {
                    (Some(b), _) => b,
                    (None, EndPick::Near(p)) => sk.nearer_start(i.entity, *p).map_err(failed)?,
                    _ => unreachable!("a name or a place"),
                };
                let e = sk.extend(i.entity, start).map_err(failed)?;
                Ok(report(sk, &e))
            })
        });
    r.add(MODULE, "sketch.split", CommandKind::Write,
        "Cut a line, arc, parabola or hyperbola in two at the point of it nearest a place. The halves share a new point. Refused at an end, and for a circle (trim it instead).",
        |s: &mut Session, i: SplitInput| {
            finite("`at`", i.at)?;
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let e = sk.split(i.entity, i.at).map_err(failed)?;
                Ok(report(sk, &e))
            })
        });
    r.add(MODULE, "sketch.mirror", CommandKind::Write,
        "Make mirrored copies of entities across a line of the sketch or across the sketch's X or Y axis. Copies that touch the axis are joined to what is there; a mirrored arc keeps its direction. With `constrain` (and a line as axis) the copied points are held symmetric to the old ones and equal radii held equal. Returns the new entities.",
        |s: &mut Session, i: MirrorInput| {
            entities_given(&i.entities)?;
            let axis = match &i.axis_line {
                AxisPick::Line(id) => MirrorAxis::Line(*id),
                AxisPick::Axis(n) => match n.to_ascii_lowercase().as_str() {
                    "x" => MirrorAxis::X,
                    "y" => MirrorAxis::Y,
                    other => return Err(invalid(format!("`axis_line` is a line's entity id, \"x\" or \"y\", not \"{other}\"."))),
                },
            };
            if i.constrain && !matches!(axis, MirrorAxis::Line(_)) {
                return Err(invalid("`constrain` needs a line of the sketch as the axis: symmetry is held about a line, and the X and Y axes are not lines."));
            }
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let mv = sk.mirror_move(&axis).map_err(failed)?;
                let held = match (i.constrain, axis) {
                    (true, MirrorAxis::Line(id)) => Some(id),
                    _ => None,
                };
                let e = sk.copy_moved(&i.entities, &mv, held).map_err(failed)?;
                Ok(report(sk, &e))
            })
        });
    r.add(MODULE, "sketch.pattern_linear", CommandKind::Write,
        "Repeat entities along a straight line: `count` instances in all (the original and count-1 copies), each a step further, given as `spacing` [dx, dy] or as `direction` and `distance`. Returns the new entities.",
        |s: &mut Session, i: PatternLinearInput| {
            entities_given(&i.entities)?;
            if !(2..=500).contains(&i.count) {
                return Err(invalid(format!("`count` is from 2 to 500, not {}.", i.count)));
            }
            let step: Pt = match (i.spacing, i.direction, i.distance) {
                (Some(sp), None, None) => sp,
                (None, Some(d), Some(dist)) => {
                    finite("`direction`", d)?;
                    positive("`distance`", dist)?;
                    let n = d[0].hypot(d[1]);
                    if n < sf_sketch::TOL {
                        return Err(invalid("`direction` has no length."));
                    }
                    [d[0] / n * dist, d[1] / n * dist]
                }
                _ => return Err(invalid("Give `spacing` [dx, dy], or `direction` together with `distance`.")),
            };
            finite("`spacing`", step)?;
            if step[0].hypot(step[1]) < sf_sketch::TOL {
                return Err(invalid("The step between the copies is zero."));
            }
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let mut all = Edit::default();
                for k in 1..i.count {
                    let k = k as f64;
                    let e = sk.copy_moved(&i.entities, &Move::Shift([step[0] * k, step[1] * k]), None).map_err(failed)?;
                    all.created.extend(e.created);
                }
                Ok(report(sk, &all))
            })
        });
    r.add(MODULE, "sketch.pattern_circular", CommandKind::Write,
        "Repeat entities round a point: `count` instances in all, turned `total_angle_deg` (360 by default: evenly round the full circle, so 5 copies are 72 degrees apart; for less than 360 the last instance is at the full angle). Returns the new entities.",
        |s: &mut Session, i: PatternCircularInput| {
            entities_given(&i.entities)?;
            finite("`center`", i.center)?;
            if !(2..=500).contains(&i.count) {
                return Err(invalid(format!("`count` is from 2 to 500, not {}.", i.count)));
            }
            let total = i.total_angle_deg.unwrap_or(360.0);
            if !total.is_finite() || total.abs() < 1e-9 {
                return Err(invalid("`total_angle_deg` must be a non-zero number."));
            }
            let step = if total.abs() >= 360.0 - 1e-9 {
                total / i.count as f64
            } else {
                total / (i.count - 1) as f64
            };
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let mut all = Edit::default();
                for k in 1..i.count {
                    let mv = Move::Rotate { about: i.center, angle: (step * k as f64).to_radians() };
                    let e = sk.copy_moved(&i.entities, &mv, None).map_err(failed)?;
                    all.created.extend(e.created);
                }
                Ok(report(sk, &all))
            })
        });
    r.add(MODULE, "sketch.move", CommandKind::Write,
        "Move entities by [dx, dy] where they are. Points they share with other entities come along; constraints still hold, so the result goes as close to the new place as they allow. Refused when a point is fixed.",
        |s: &mut Session, i: ShiftInput| {
            finite("`delta`", i.delta)?;
            if i.delta[0].hypot(i.delta[1]) < sf_sketch::TOL {
                return Err(invalid("`delta` is zero: nothing would move."));
            }
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let e = sk.transform(&i.entities, &Move::Shift(i.delta)).map_err(failed)?;
                Ok(report(sk, &e))
            })
        });
    r.add(MODULE, "sketch.copy", CommandKind::Write,
        "Copy entities, the copy shifted by [dx, dy]. Copies that touch something are joined to it. Returns the new entities.",
        |s: &mut Session, i: ShiftInput| {
            finite("`delta`", i.delta)?;
            if i.delta[0].hypot(i.delta[1]) < sf_sketch::TOL {
                return Err(invalid("`delta` is zero: the copy would lie on the original."));
            }
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let e = sk.copy_moved(&i.entities, &Move::Shift(i.delta), None).map_err(failed)?;
                Ok(report(sk, &e))
            })
        });
    r.add(
        MODULE,
        "sketch.rotate",
        CommandKind::Write,
        "Turn entities about a point, counter-clockwise, in place or (with `copy`) as copies.",
        |s: &mut Session, i: RotateInput| {
            finite("`about`", i.about)?;
            finite("`angle_deg`", [i.angle_deg, 0.0])?;
            if i.angle_deg
                .rem_euclid(360.0)
                .min(360.0 - i.angle_deg.rem_euclid(360.0))
                < 1e-9
            {
                return Err(invalid(
                    "The angle is a whole number of turns: nothing would change.",
                ));
            }
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let mv = Move::Rotate {
                    about: i.about,
                    angle: i.angle_deg.to_radians(),
                };
                let e = if i.copy {
                    sk.copy_moved(&i.entities, &mv, None)
                } else {
                    sk.transform(&i.entities, &mv)
                }
                .map_err(failed)?;
                Ok(report(sk, &e))
            })
        },
    );
    r.add(MODULE, "sketch.scale", CommandKind::Write,
        "Scale entities about a point by a factor, in place or (with `copy`) as copies. Circle and arc radii scale with them.",
        |s: &mut Session, i: ScaleInput| {
            finite("`about`", i.about)?;
            positive("`factor`", i.factor)?;
            if (i.factor - 1.0).abs() < 1e-12 {
                return Err(invalid("`factor` is 1: nothing would change."));
            }
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let mv = Move::Scale { about: i.about, factor: i.factor };
                let e = if i.copy { sk.copy_moved(&i.entities, &mv, None) } else { sk.transform(&i.entities, &mv) }.map_err(failed)?;
                Ok(report(sk, &e))
            })
        });
    r.add(MODULE, "sketch.fillet", CommandKind::Write,
        "Round the corner where two lines meet with a tangent arc: the lines are shortened to the tangent points and tangent constraints hold the arc to them (dimensions and constraints on the old corner point are dropped and listed). Name the corner by a place (`corner`) or by its two lines (`entities`). Refused when the radius needs more than the length of a line.",
        |s: &mut Session, i: FilletInput| {
            let lines = lines_of(&i.entities)?;
            corner_given(&i.corner, &lines)?;
            positive("`radius`", i.radius)?;
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let e = sk.fillet_corner(lines, i.corner, i.radius, i.dimension).map_err(failed)?;
                Ok(report(sk, &e))
            })
        });
    r.add(MODULE, "sketch.chamfer", CommandKind::Write,
        "Cut the corner where two lines meet with a straight line, `distance` along the first line and `distance2` (the same when left out) along the second, both from the corner. Name the corner by a place or by its two lines.",
        |s: &mut Session, i: ChamferInput| {
            let lines = lines_of(&i.entities)?;
            corner_given(&i.corner, &lines)?;
            positive("`distance`", i.distance)?;
            let second = i.distance2.unwrap_or(i.distance);
            positive("`distance2`", second)?;
            edit(s, i.doc.as_deref(), &i.sketch, |sk, _| {
                let e = sk.chamfer_corner(lines, i.corner, i.distance, second).map_err(failed)?;
                Ok(report(sk, &e))
            })
        });
}
