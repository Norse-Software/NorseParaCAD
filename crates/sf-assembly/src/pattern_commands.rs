//! Commands that make more of a component: patterns (remembered), plain copies, mirrored
//! copies, and swapping the file an occurrence refers to.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult};
use sf_core::model::DocKind;
use sf_core::session::Session;
use sf_naming::ShapeRef;

use crate::commands::{
    Ref, Turn, assembly_id, base_dir, compute_asm, effect, find_occurrence, finite3, invalid, load,
    refuse_copy, settle, store,
};
use crate::frames::frame_from_shape;
use crate::library::{key_for, read_document};
use crate::model::{Assembly, Occurrence};
use crate::pattern::{CIRCULAR, Pattern, RECTANGULAR, mirrored_placement, unit};
use crate::placement::{Placement, V3};
use crate::rebuild::{component_path, label_of};

const MODULE: &str = "assembly";
/// The most instances one command makes: a typing slip should not fill the assembly.
const MOST_INSTANCES: i64 = 500;

// ------------------------------------------------------------------ directions

/// A direction in the assembly: an axis by name (`x`, `-y`, `+Z`) or a vector.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Direction {
    Axis(String),
    Vector([f64; 3]),
}

impl Direction {
    fn vector(&self, what: &str) -> Result<V3, CommandError> {
        let v = match self {
            Direction::Vector(v) => *v,
            Direction::Axis(name) => {
                let t = name.trim().to_lowercase();
                let (sign, axis) = match t.strip_prefix('-') {
                    Some(rest) => (-1.0, rest),
                    None => (1.0, t.trim_start_matches('+')),
                };
                match axis {
                    "x" => [sign, 0.0, 0.0],
                    "y" => [0.0, sign, 0.0],
                    "z" => [0.0, 0.0, sign],
                    _ => {
                        return Err(invalid(format!(
                            "{what} `{name}` is not an axis: use x, y, z (with - for the other way) or three numbers."
                        )));
                    }
                }
            }
        };
        let n = v.iter().map(|c| c * c).sum::<f64>().sqrt();
        if !n.is_finite() || n < 1e-12 {
            return Err(invalid(format!("{what} must not be zero.")));
        }
        Ok(unit(v))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Mode {
    /// A grid: `count1` along `direction1`, `count2` along `direction2`.
    Rectangular,
    /// Round an axis: `count` instances over `total_angle_deg`.
    Circular,
}

/// A line in space the circular pattern turns about.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AxisInput {
    /// A point on the axis, in the assembly's coordinates.
    point: [f64; 3],
    /// Its direction: an axis name or a vector.
    direction: Direction,
}

// ------------------------------------------------------------------ copies

/// The name an occurrence is numbered from: `post:1` is a `post`.
fn base_of(name: &str) -> &str {
    match name.rfind(':') {
        Some(i) if name[i + 1..].chars().all(|c| c.is_ascii_digit()) && i > 0 => &name[..i],
        _ => name,
    }
}

/// Another occurrence of the same file as `source`, standing at `placement` and flipped the
/// way `reflect` says. Returns its id.
fn spawn(asm: &mut Assembly, source: &Occurrence, placement: Placement, reflect: [bool; 3]) -> i64 {
    let id = asm.new_id();
    let name = asm.unique_name(base_of(&source.name));
    let mut o = Occurrence {
        id,
        reference: source.reference.clone(),
        name,
        placement,
        grounded_placement: None,
        grounded: false,
        suppressed: source.suppressed,
        visible: source.visible,
        extra: Default::default(),
    };
    o.set_reflect(reflect);
    asm.occurrences.push(o);
    id
}

/// A copy that holds where it is put (the first is not moved by a solver, nor is a copy of
/// a grounded component).
fn spawn_held(
    asm: &mut Assembly,
    source: &Occurrence,
    placement: Placement,
    reflect: [bool; 3],
) -> i64 {
    let id = spawn(asm, source, placement.clone(), reflect);
    if let Some(o) = asm.occurrences.iter_mut().find(|o| o.id == id) {
        o.grounded = source.grounded;
        if source.grounded {
            o.grounded_placement = Some(placement);
        }
    }
    id
}

fn names_of(asm: &Assembly, ids: &[i64]) -> Vec<String> {
    ids.iter()
        .filter_map(|id| asm.occurrence(*id).map(|o| o.name.clone()))
        .collect()
}

pub(crate) fn patterns_json(asm: &Assembly) -> Vec<Value> {
    asm.patterns
        .iter()
        .map(|p| {
            let mut v = json!({
                "id": p.id, "name": p.name, "mode": p.kind, "source": asm.occurrence(p.source).map(|o| o.name.clone()),
                "instances": p.instances(), "copies": names_of(asm, &p.copies), "suppressed": p.suppressed,
            });
            if p.kind == CIRCULAR {
                v["count"] = json!(p.count[0]);
                v["axis"] = json!({"point": p.axis_point, "direction": p.axis_direction});
                v["total_angle_deg"] = json!(p.total_angle_deg);
            } else {
                v["count1"] = json!(p.count[0]);
                v["spacing1"] = json!(p.spacing[0]);
                v["direction1"] = json!(p.direction[0]);
                v["count2"] = json!(p.count[1]);
                v["spacing2"] = json!(p.spacing[1]);
                v["direction2"] = json!(p.direction[1]);
            }
            v
        })
        .collect()
}

fn find_pattern(asm: &Assembly, which: &Ref) -> Result<usize, CommandError> {
    asm.patterns
        .iter()
        .position(|p| match which {
            Ref::Id(i) => p.id == *i,
            Ref::Name(n) => &p.name == n,
        })
        .ok_or_else(|| {
            let names: Vec<String> = asm
                .patterns
                .iter()
                .map(|p| format!("{} ({})", p.id, p.name))
                .collect();
            CommandError::new("unknown_pattern", format!("There is no pattern `{which}`."))
                .with_hint(if names.is_empty() {
                    "This assembly has no patterns; make one with assembly.pattern.".to_owned()
                } else {
                    format!("The patterns are: {}.", names.join(", "))
                })
        })
}

// ------------------------------------------------------------------ the pattern

/// What a pattern's layout is asked to be. Left-out fields keep what the pattern has (an
/// update) or take the defaults (a new one).
#[derive(Default)]
struct Layout {
    mode: Option<Mode>,
    count1: Option<i64>,
    spacing1: Option<f64>,
    direction1: Option<Direction>,
    count2: Option<i64>,
    spacing2: Option<f64>,
    direction2: Option<Direction>,
    axis: Option<AxisInput>,
    count: Option<i64>,
    total_angle_deg: Option<f64>,
}

fn finite(what: &str, v: f64) -> Result<f64, CommandError> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(invalid(format!("{what} must be a number.")))
    }
}

/// Put a layout into a pattern and check that it makes sense as a whole.
fn lay_out(p: &mut Pattern, l: Layout, name: &str) -> Result<(), CommandError> {
    if let Some(m) = l.mode {
        p.kind = match m {
            Mode::Rectangular => RECTANGULAR,
            Mode::Circular => CIRCULAR,
        }
        .to_owned();
    }
    if p.kind == CIRCULAR {
        for (given, what) in [
            (l.count1.is_some(), "count1"),
            (l.spacing1.is_some(), "spacing1"),
            (l.count2.is_some(), "count2"),
            (l.spacing2.is_some(), "spacing2"),
        ] {
            if given {
                return Err(invalid(format!(
                    "`{what}` belongs to a rectangular pattern; a circular one takes `axis`, `count` and `total_angle_deg`."
                )));
            }
        }
        if let Some(c) = l.count {
            p.count[0] = c;
        }
        if let Some(a) = l.axis {
            finite3("`axis.point`", a.point)?;
            p.axis_point = a.point;
            p.axis_direction = a.direction.vector("The axis direction")?;
        }
        if let Some(t) = l.total_angle_deg {
            p.total_angle_deg = finite("`total_angle_deg`", t)?;
        }
        if p.count[0] < 2 {
            return Err(invalid(format!(
                "A circular pattern needs `count` of at least 2 (the source counts as one); `{name}` has {}.",
                p.count[0]
            )));
        }
        if p.total_angle_deg.abs() < 1e-9 {
            return Err(invalid("`total_angle_deg` must not be zero."));
        }
        p.count[1] = 1;
    } else {
        for (given, what) in [
            (l.count.is_some(), "count"),
            (l.axis.is_some(), "axis"),
            (l.total_angle_deg.is_some(), "total_angle_deg"),
        ] {
            if given {
                return Err(invalid(format!(
                    "`{what}` belongs to a circular pattern; a rectangular one takes `count1`, `spacing1`, `direction1` and the same with 2."
                )));
            }
        }
        if let Some(c) = l.count1 {
            p.count[0] = c;
        }
        if let Some(c) = l.count2 {
            p.count[1] = c;
        }
        if let Some(s) = l.spacing1 {
            p.spacing[0] = finite("`spacing1`", s)?;
        }
        if let Some(s) = l.spacing2 {
            p.spacing[1] = finite("`spacing2`", s)?;
        }
        if let Some(d) = l.direction1 {
            p.direction[0] = d.vector("`direction1`")?;
        }
        if let Some(d) = l.direction2 {
            p.direction[1] = d.vector("`direction2`")?;
        }
        if p.count[0] < 1 || p.count[1] < 1 {
            return Err(invalid("`count1` and `count2` must be at least 1."));
        }
        for k in 0..2 {
            if p.count[k] > 1 && p.spacing[k].abs() < 1e-9 {
                return Err(invalid(format!(
                    "`spacing{}` must not be zero when `count{}` is more than 1: the copies would lie on top of each other.",
                    k + 1,
                    k + 1
                )));
            }
        }
        let (d1, d2) = (unit(p.direction[0]), unit(p.direction[1]));
        let parallel = (d1[0] * d2[0] + d1[1] * d2[1] + d1[2] * d2[2]).abs() > 1.0 - 1e-9;
        if p.count[0] > 1 && p.count[1] > 1 && parallel {
            return Err(invalid(
                "`direction1` and `direction2` run the same way, so the grid would fold onto a line.",
            ));
        }
        if p.instances() < 2 {
            return Err(invalid(
                "A pattern of one instance makes no copies: give `count1` or `count2` of at least 2.",
            ));
        }
    }
    if p.instances() > MOST_INSTANCES {
        return Err(invalid(format!(
            "A pattern may have at most {MOST_INSTANCES} instances; this one has {}.",
            p.instances()
        )));
    }
    Ok(())
}

/// Bring a pattern's copies to the number its layout has: make the missing ones, drop the
/// surplus from the end.
fn resize(asm: &mut Assembly, at: usize) {
    let wanted = usize::try_from(asm.patterns[at].instances() - 1).unwrap_or(0);
    let source = asm.occurrence(asm.patterns[at].source).cloned();
    let Some(source) = source else { return };
    while asm.patterns[at].copies.len() > wanted {
        if let Some(id) = asm.patterns[at].copies.pop() {
            asm.occurrences.retain(|o| o.id != id);
            asm.constraints.retain(|c| !c.uses(id));
        }
    }
    while asm.patterns[at].copies.len() < wanted {
        let id = spawn(asm, &source, source.placement.clone(), source.reflect());
        asm.patterns[at].copies.push(id);
    }
    let on = !asm.patterns[at].suppressed;
    let ids = asm.patterns[at].copies.clone();
    for o in asm.occurrences.iter_mut().filter(|o| ids.contains(&o.id)) {
        o.suppressed = !on || source.suppressed;
    }
    crate::pattern::place_copies(asm);
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PatternInput {
    doc: Option<String>,
    /// The component to repeat, by id or name. It stays where it is and counts as the first instance.
    component: Ref,
    mode: Mode,
    /// Rectangular: instances along the first direction, the component included.
    count1: Option<i64>,
    /// Rectangular: the distance between instances along the first direction, millimetres.
    spacing1: Option<f64>,
    /// Rectangular: an axis name (`x`, `-y`) or a vector. `x` when left out.
    direction1: Option<Direction>,
    /// Rectangular: instances along the second direction. 1 when left out.
    count2: Option<i64>,
    spacing2: Option<f64>,
    /// `y` when left out.
    direction2: Option<Direction>,
    /// Circular: the line the instances turn about.
    axis: Option<AxisInput>,
    /// Circular: how many instances there are, the component included.
    count: Option<i64>,
    /// Circular: the angle they are spread over, degrees. 360 (a full circle, the last one a
    /// step short of the first) when left out; less than that puts the last instance at the end of the angle.
    total_angle_deg: Option<f64>,
    /// A name. `Pattern:1`, `Pattern:2` … when left out.
    name: Option<String>,
}

fn pattern(session: &mut Session, i: PatternInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut asm = load(session, &doc)?;
    let at = find_occurrence(&asm, &i.component)?;
    let source = asm.occurrences[at].clone();
    refuse_copy(&asm, source.id, "be patterned again")?;
    if let Some(p) = asm.patterns.iter().find(|p| p.source == source.id) {
        return Err(CommandError::new(
            "already_patterned",
            format!("`{}` already has the pattern `{}`.", source.name, p.name),
        )
        .with_hint(
            "Change it with assembly.update_pattern, or take it away with assembly.remove_pattern.",
        ));
    }
    let name = match &i.name {
        Some(n) if n.trim().is_empty() => return Err(invalid("`name` must not be empty.")),
        Some(n) if asm.patterns.iter().any(|p| &p.name == n) => {
            return Err(CommandError::new(
                "name_taken",
                format!("A pattern is already called `{n}`."),
            ));
        }
        Some(n) => n.clone(),
        None => {
            let mut k = asm.patterns.len() + 1;
            while asm
                .patterns
                .iter()
                .any(|p| p.name == format!("Pattern:{k}"))
            {
                k += 1;
            }
            format!("Pattern:{k}")
        }
    };
    let mut p = Pattern {
        id: asm.new_id(),
        name: name.clone(),
        source: source.id,
        kind: match i.mode {
            Mode::Rectangular => RECTANGULAR.to_owned(),
            Mode::Circular => CIRCULAR.to_owned(),
        },
        count: [1, 1],
        spacing: [0.0, 0.0],
        direction: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        axis_point: [0.0; 3],
        axis_direction: [0.0, 0.0, 1.0],
        total_angle_deg: 360.0,
        copies: Vec::new(),
        suppressed: false,
        extra: Default::default(),
    };
    if i.mode == Mode::Circular && i.axis.is_none() {
        return Err(invalid(
            "A circular pattern needs an `axis`: {\"point\": [x, y, z], \"direction\": \"z\"}.",
        ));
    }
    if i.mode == Mode::Rectangular && i.count1.is_none() && i.count2.is_none() {
        return Err(invalid(
            "A rectangular pattern needs `count1` (and `spacing1`), and `count2` for a grid.",
        ));
    }
    lay_out(
        &mut p,
        Layout {
            mode: None,
            count1: i.count1,
            spacing1: i.spacing1,
            direction1: i.direction1,
            count2: i.count2,
            spacing2: i.spacing2,
            direction2: i.direction2,
            axis: i.axis,
            count: i.count,
            total_angle_deg: i.total_angle_deg,
        },
        &name,
    )?;
    asm.patterns.push(p);
    let last = asm.patterns.len() - 1;
    resize(&mut asm, last);
    let made = asm.patterns[last].copies.clone();
    let copies = names_of(&asm, &made);
    let id = asm.patterns[last].id;
    store(session, &doc, &asm)?;
    let b = settle(session, &doc)?;
    Ok(effect(
        &b,
        json!({"pattern": id, "name": name, "source": source.name, "copies": copies,
               "instances": copies.len() + 1}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct UpdatePatternInput {
    doc: Option<String>,
    /// The pattern, by id or name.
    pattern: Ref,
    /// Switch between `rectangular` and `circular`; the fields of the new mode are then needed.
    mode: Option<Mode>,
    count1: Option<i64>,
    spacing1: Option<f64>,
    direction1: Option<Direction>,
    count2: Option<i64>,
    spacing2: Option<f64>,
    direction2: Option<Direction>,
    axis: Option<AxisInput>,
    count: Option<i64>,
    total_angle_deg: Option<f64>,
    /// True to leave the copies out of the assembly (the pattern is kept), false to bring them back.
    suppressed: Option<bool>,
    name: Option<String>,
}

fn update_pattern(session: &mut Session, i: UpdatePatternInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut asm = load(session, &doc)?;
    let at = find_pattern(&asm, &i.pattern)?;
    if let Some(n) = &i.name {
        if n.trim().is_empty() {
            return Err(invalid("`name` must not be empty."));
        }
        if asm
            .patterns
            .iter()
            .enumerate()
            .any(|(k, p)| k != at && &p.name == n)
        {
            return Err(CommandError::new(
                "name_taken",
                format!("Another pattern is already called `{n}`."),
            ));
        }
    }
    let was = asm.patterns[at].clone();
    let changed_layout = i.mode.is_some()
        || i.count1.is_some()
        || i.spacing1.is_some()
        || i.direction1.is_some()
        || i.count2.is_some()
        || i.spacing2.is_some()
        || i.direction2.is_some()
        || i.axis.is_some()
        || i.count.is_some()
        || i.total_angle_deg.is_some();
    if !changed_layout && i.suppressed.is_none() && i.name.is_none() {
        return Err(invalid(
            "Give something to change: the layout (`count1`, `spacing1`, `count`, `axis` ...), `suppressed` or `name`.",
        ));
    }
    let name = i.name.clone().unwrap_or_else(|| was.name.clone());
    if i.mode == Some(Mode::Circular) && was.kind != CIRCULAR && i.axis.is_none() {
        return Err(invalid(
            "Turning the pattern circular needs an `axis` (and `count`).",
        ));
    }
    {
        let p = &mut asm.patterns[at];
        // a pattern that changes mode starts its counts from what the new mode asks for
        if i.mode
            .is_some_and(|m| (m == Mode::Circular) != (p.kind == CIRCULAR))
        {
            p.count = [1, 1];
        }
        p.name = name.clone();
        lay_out(
            p,
            Layout {
                mode: i.mode,
                count1: i.count1,
                spacing1: i.spacing1,
                direction1: i.direction1,
                count2: i.count2,
                spacing2: i.spacing2,
                direction2: i.direction2,
                axis: i.axis,
                count: i.count,
                total_angle_deg: i.total_angle_deg,
            },
            &name,
        )?;
        if let Some(s) = i.suppressed {
            p.suppressed = s;
        }
    }
    resize(&mut asm, at);
    let copies = names_of(&asm, &asm.patterns[at].copies.clone());
    store(session, &doc, &asm)?;
    let b = settle(session, &doc)?;
    Ok(effect(
        &b,
        json!({"pattern": name, "copies": copies, "instances": copies.len() + 1,
               "suppressed": asm.patterns[at].suppressed}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RemovePatternInput {
    doc: Option<String>,
    /// The pattern, by id or name.
    pattern: Ref,
}

fn remove_pattern(session: &mut Session, i: RemovePatternInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut asm = load(session, &doc)?;
    let at = find_pattern(&asm, &i.pattern)?;
    let gone = asm.patterns.remove(at);
    let removed = names_of(&asm, &gone.copies);
    asm.occurrences.retain(|o| !gone.copies.contains(&o.id));
    asm.constraints
        .retain(|c| !gone.copies.iter().any(|id| c.uses(*id)));
    store(session, &doc, &asm)?;
    let b = settle(session, &doc)?;
    Ok(effect(
        &b,
        json!({"removed": gone.name, "copies_removed": removed}),
    ))
}

// ------------------------------------------------------------------ plain copies

/// A step of copying: a turn about a point, then a shift.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct StepInput {
    /// Shift each copy this far from the one before, millimetres.
    translate: Option<[f64; 3]>,
    /// Turn each copy this far from the one before.
    rotate: Option<Turn>,
    /// The point the turn goes about. The component's own origin when left out.
    about: Option<[f64; 3]>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CopyInput {
    doc: Option<String>,
    /// The component to copy, by id or name.
    component: Ref,
    /// Shift the copy this far, millimetres.
    offset: Option<[f64; 3]>,
    /// Or a shift and/or a turn.
    transform: Option<StepInput>,
    /// How many copies. 1 when left out; copy k is the step applied k times.
    count: Option<i64>,
}

fn copy_component(session: &mut Session, i: CopyInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut asm = load(session, &doc)?;
    let at = find_occurrence(&asm, &i.component)?;
    let source = asm.occurrences[at].clone();
    let count = i.count.unwrap_or(1);
    if !(1..=MOST_INSTANCES).contains(&count) {
        return Err(invalid(format!(
            "`count` must be between 1 and {MOST_INSTANCES}."
        )));
    }
    let (translate, turn, about) = match (&i.offset, &i.transform) {
        (Some(_), Some(_)) | (None, None) => {
            return Err(invalid("Give either `offset` or `transform`."));
        }
        (Some(o), None) => (*o, None, None),
        (None, Some(t)) => {
            if t.translate.is_none() && t.rotate.is_none() {
                return Err(invalid(
                    "A `transform` needs `translate`, `rotate` or both.",
                ));
            }
            (
                t.translate.unwrap_or([0.0; 3]),
                t.rotate.as_ref().map(Turn::vector).transpose()?,
                t.about,
            )
        }
    };
    finite3("The shift", translate)?;
    if let Some(a) = about {
        finite3("`about`", a)?;
    }
    if translate == [0.0; 3] && turn.is_none() {
        return Err(invalid(
            "A copy that is shifted by nothing would lie on top of the original.",
        ));
    }
    let mut ids = Vec::new();
    let mut pose = source.placement.clone();
    for _ in 0..count {
        if let Some(w) = turn {
            pose = pose.rotated(w, Some(about.unwrap_or(pose.position)));
        }
        pose = pose.translated(translate);
        ids.push(spawn_held(
            &mut asm,
            &source,
            pose.clone(),
            source.reflect(),
        ));
    }
    let names = names_of(&asm, &ids);
    store(session, &doc, &asm)?;
    let b = settle(session, &doc)?;
    Ok(effect(&b, json!({"source": source.name, "copies": names})))
}

// ------------------------------------------------------------------ mirror

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
enum PlaneName {
    /// The plane z = offset.
    XY,
    /// The plane y = offset.
    XZ,
    /// The plane x = offset.
    YZ,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MirrorInput {
    doc: Option<String>,
    /// The components to mirror, by id or name. Each stays; a mirrored copy is added.
    components: Vec<Ref>,
    /// The mirror plane: `XY`, `XZ` or `YZ`.
    plane: PlaneName,
    /// How far the plane is from the origin along its normal, millimetres. 0 when left out.
    offset: Option<f64>,
}

fn mirror_components(session: &mut Session, i: MirrorInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let mut asm = load(session, &doc)?;
    if i.components.is_empty() {
        return Err(invalid("`components` must name at least one component."));
    }
    let offset = finite("`offset`", i.offset.unwrap_or(0.0))?;
    let axis = match i.plane {
        PlaneName::YZ => 0,
        PlaneName::XZ => 1,
        PlaneName::XY => 2,
    };
    let mut sources = Vec::new();
    for c in &i.components {
        let at = find_occurrence(&asm, c)?;
        let o = asm.occurrences[at].clone();
        if !sources.iter().any(|s: &Occurrence| s.id == o.id) {
            sources.push(o);
        }
    }
    let mut made = Vec::new();
    for source in &sources {
        let placement = mirrored_placement(&source.placement, axis, offset);
        let mut mask = source.reflect();
        mask[axis] = !mask[axis];
        let id = spawn_held(&mut asm, source, placement, mask);
        made.push((source.name.clone(), id));
    }
    let pairs: Vec<Value> = made
        .iter()
        .map(|(from, id)| json!({"from": from, "mirror": asm.occurrence(*id).map(|o| o.name.clone())}))
        .collect();
    store(session, &doc, &asm)?;
    let b = settle(session, &doc)?;
    Ok(effect(&b, json!({"mirrored": pairs})))
}

// ------------------------------------------------------------------ replace

/// The file to swap in: it has to exist and be something with a body.
fn target_file(session: &Session, path: &str) -> Result<std::path::PathBuf, CommandError> {
    let target = session.resolve_path(path, false)?;
    if !target.exists() {
        return Err(CommandError::new(
            "file_not_found",
            format!("{} does not exist.", target.display()),
        )
        .with_hint("Give a part or assembly file, relative to the project folder or absolute."));
    }
    let kind = read_document(&target)
        .map_err(|e| CommandError::new("unsupported_format", e.0))?
        .kind;
    if !matches!(kind, DocKind::Part | DocKind::Assembly) {
        return Err(CommandError::new(
            "not_placeable",
            format!(
                "{} is a {}, which has no body to place.",
                target.display(),
                kind.as_str()
            ),
        ));
    }
    Ok(target)
}

/// Swap the file of the occurrences in `which`, and see which of their constraints still
/// have their geometry. Returns what was broken, as sentences.
fn swap(
    session: &mut Session,
    doc: &str,
    asm: &mut Assembly,
    which: &[i64],
    target: &std::path::Path,
    keep: bool,
) -> Result<Vec<String>, CommandError> {
    let base = base_dir(session, doc)?;
    let stem = target
        .file_stem()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let file = target
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    for o in asm.occurrences.iter_mut().filter(|o| which.contains(&o.id)) {
        o.reference.path = sf_io::paths::relative_path(target, &base);
        o.reference.name = file.clone();
        o.reference.label = stem.clone();
    }
    let mut broken = Vec::new();
    if !keep {
        let gone: Vec<i64> = asm
            .constraints
            .iter()
            .filter(|c| which.iter().any(|id| c.uses(*id)))
            .map(|c| c.id)
            .collect();
        asm.constraints.retain(|c| !gone.contains(&c.id));
        asm.joints
            .retain(|j| !j.constraints.iter().any(|c| gone.contains(c)));
        return Ok(broken);
    }
    // the new bodies, to look the constraints' geometry up in
    let tried = compute_asm(session, doc, asm.clone())?;
    for ci in 0..asm.constraints.len() {
        let c = asm.constraints[ci].clone();
        if c.suppressed || !which.iter().any(|id| c.uses(*id)) {
            continue;
        }
        let mut why: Option<String> = None;
        for att in [&c.a, &c.b] {
            if !which.contains(&att.occurrence) {
                continue;
            }
            let name = asm
                .occurrence(att.occurrence)
                .map_or_else(String::new, label_of);
            let Some(shape) = tried
                .rebuild
                .state(att.occurrence)
                .and_then(|s| s.shape.as_ref())
            else {
                why = Some(format!("{name} has no body in the new file"));
                break;
            };
            let Some(reference) = &att.reference else {
                continue;
            };
            let mut r: ShapeRef = reference.clone();
            let found = r.resolve(shape).ok().flatten();
            let same = found
                .as_ref()
                .and_then(frame_from_shape)
                .is_some_and(|f| f.kind == att.frame.kind);
            if !same {
                why = Some(format!(
                    "the {} number {} that {name} was held by is not in the new file{}",
                    att.kind,
                    reference.index,
                    if found.is_some() {
                        " (what is there is another kind of piece)"
                    } else {
                        ""
                    }
                ));
                break;
            }
        }
        if let Some(why) = why {
            asm.constraints[ci].suppressed = true;
            broken.push(format!(
                "Constraint `{}` was suppressed: {why}. Pick the geometry again with assembly.constrain.",
                c.name
            ));
        }
    }
    Ok(broken)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReplaceInput {
    doc: Option<String>,
    /// The component whose file is swapped, by id or name.
    component: Ref,
    /// The part or assembly file to put in its place.
    path: String,
    /// Keep the constraints whose faces and edges the new file also has (by number and
    /// kind); a constraint that lost its geometry is suppressed and reported. False drops
    /// every constraint on the component. True when left out.
    keep_constraints: Option<bool>,
}

fn replace_component(session: &mut Session, i: ReplaceInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let target = target_file(session, &i.path)?;
    let mut asm = load(session, &doc)?;
    let at = find_occurrence(&asm, &i.component)?;
    let id = asm.occurrences[at].id;
    refuse_copy(&asm, id, "be replaced on its own")?;
    let mut which = vec![id];
    for p in asm.patterns.iter().filter(|p| p.source == id) {
        which.extend(p.copies.iter().copied());
    }
    let name = asm.occurrences[at].name.clone();
    let broken = swap(
        session,
        &doc,
        &mut asm,
        &which,
        &target,
        i.keep_constraints.unwrap_or(true),
    )?;
    store(session, &doc, &asm)?;
    let b = settle(session, &doc)?;
    let mut out = effect(
        &b,
        json!({"replaced": [name], "file": asm.occurrences[at].reference.path, "broken": broken}),
    );
    for w in &broken {
        out = out.with_warning(w.clone());
    }
    Ok(out)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ReplaceAllInput {
    doc: Option<String>,
    /// The file to replace wherever it is placed.
    from_path: String,
    /// The file to put in its place.
    to_path: String,
    /// As for assembly.replace_component. True when left out.
    keep_constraints: Option<bool>,
}

fn replace_all(session: &mut Session, i: ReplaceAllInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let target = target_file(session, &i.to_path)?;
    let from = session.resolve_path(&i.from_path, false)?;
    let mut asm = load(session, &doc)?;
    let base = base_dir(session, &doc)?;
    let wanted = key_for(&from);
    let which: Vec<i64> = asm
        .occurrences
        .iter()
        .filter(|o| component_path(o, &base).is_some_and(|p| key_for(&p) == wanted))
        .map(|o| o.id)
        .collect();
    if which.is_empty() {
        return Err(CommandError::new(
            "unknown_component_file",
            format!(
                "No component in this assembly is placed from {}.",
                from.display()
            ),
        )
        .with_hint("Compare with the `file` of each component in assembly.info."));
    }
    let names = names_of(&asm, &which);
    let broken = swap(
        session,
        &doc,
        &mut asm,
        &which,
        &target,
        i.keep_constraints.unwrap_or(true),
    )?;
    store(session, &doc, &asm)?;
    let b = settle(session, &doc)?;
    let mut out = effect(&b, json!({"replaced": names, "broken": broken}));
    for w in &broken {
        out = out.with_warning(w.clone());
    }
    Ok(out)
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "assembly.pattern", CommandKind::Write,
        "Repeat a component in a pattern and remember it. Rectangular: `count1` instances `spacing1` apart along `direction1`, and the same with 2 for a grid. Circular: `count` instances round an `axis` ({point, direction}) over `total_angle_deg` (360 spreads them round a full circle). The component counts as the first instance; the others are new occurrences of the same file (post:2, post:3 ...) placed by the pattern, so moving the component or changing the pattern (assembly.update_pattern) re-places them. A parts list counts every instance.",
        pattern);
    r.add(MODULE, "assembly.update_pattern", CommandKind::Write,
        "Change a pattern's counts, spacing, directions, axis or angle, suppress it (leave its copies out) or bring it back. Copies are added or dropped to match.",
        update_pattern);
    r.add(
        MODULE,
        "assembly.remove_pattern",
        CommandKind::Write,
        "Take a pattern away, with all the copies it made. The source component stays.",
        remove_pattern,
    );
    r.mark_destructive("assembly.remove_pattern");
    r.add(MODULE, "assembly.copy_component", CommandKind::Write,
        "Copy a component: a new occurrence of the same file shifted by `offset`, or moved by a `transform` ({translate, rotate, about}); with `count`, each copy is one more step on. Plain copies are not remembered (use assembly.pattern for that).",
        copy_component);
    r.add(MODULE, "assembly.mirror_components", CommandKind::Write,
        "Add a mirror image of each named component in the plane `XY`, `XZ` or `YZ` (moved `offset` along its normal). A mirrored copy is the same file placed with a flip, so it follows the file; its box, volume, interference and parts-list line are those of the mirrored body. A mirror image of a part is not the part turned round: handed parts are what this is for.",
        mirror_components);
    r.add(MODULE, "assembly.replace_component", CommandKind::Write,
        "Swap the file a component refers to for another part or assembly. Constraints whose faces and edges (by number and kind) exist in the new file stay; a constraint that lost its geometry is suppressed and listed in `broken` and in the warnings. keep_constraints false drops them all. The copies of a pattern follow their source.",
        replace_component);
    r.add(MODULE, "assembly.replace_all", CommandKind::Write,
        "Swap `from_path` for `to_path` in every component placed from that file, as assembly.replace_component does.",
        replace_all);
}
