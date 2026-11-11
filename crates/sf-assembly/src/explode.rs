//! Exploded views (presentations): named sets of steps that move components of an
//! assembly apart, kept in the assembly's model under `explosions` so they travel in the
//! file. They are a picture only: the assembled placements are never touched, so
//! measuring, interference and the parts list all keep working on the assembled state.
//!
//! A step moves exactly the components it lists (not whatever is mated to them) along a
//! direction by a distance, optionally spinning them while they go (unscrewing).
//! A component's exploded pose is its assembled pose with every step's motion applied in
//! order. Steps play one after another: with `n` steps (sorted by `order`) and a
//! parameter `t` in [0, 1], step `k` (counting from 0) is active over `[k/n, (k+1)/n]`
//! and its progress there is linear, so `t` is an animation.
//!
//! Directions: a world vector, one of the world axes (`x`, `-x`, ...), an axis of a named
//! component's own frame (`local:<component>:<axis>`, taken in that component's assembled
//! pose) or `auto` (away from the centre of the grounded components along the dominant
//! world axis of the component's offset from it).
//!
//! A spin turns the component about an axis (a world direction as assembled) through a
//! point (as assembled; the component's own centre when not given). Both are carried
//! along with the component by everything it has done so far in the view, and the spin
//! happens about the point after the step's translation for that moment, so an axis
//! parallel to the step's direction is a true screw motion.
//!
//! "Centre" is the centre of the component's assembled bounding box where the caller knows
//! it, else the component's origin.

use std::collections::HashMap;

use serde_json::{Map, Value, json};

use crate::model::{Assembly, Occurrence, extra_of, finish, flag, float, int, text};
use crate::placement::{Placement, V3, compose};

/// The key in the assembly's model that holds the views.
pub const MODEL_KEY: &str = "explosions";
const NEXT_KEY: &str = "next_explosion_id";

// ------------------------------------------------------------------ small vector helpers

fn norm(v: V3) -> f64 {
    v.iter().map(|c| c * c).sum::<f64>().sqrt()
}

fn unit(v: V3) -> Option<V3> {
    let n = norm(v);
    (n.is_finite() && n > 1e-12).then(|| v.map(|c| c / n))
}

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: V3, k: f64) -> V3 {
    a.map(|c| c * k)
}

// ------------------------------------------------------------------ the data

/// Which way a step moves a component.
#[derive(Debug, Clone, PartialEq)]
pub enum Direction {
    /// A unit vector in the assembly's coordinates.
    World(V3),
    /// A unit axis (`+-x`, `+-y`, `+-z`) of the named component's own frame.
    Local { component: String, axis: V3 },
    /// Away from the grounded components, along the dominant world axis of the offset.
    Auto,
}

fn axis_letter(s: &str) -> Option<V3> {
    let (sign, letter) = match s.as_bytes() {
        [b'-', l] => (-1.0, *l),
        [b'+', l] | [l] => (1.0, *l),
        _ => return None,
    };
    match letter.to_ascii_lowercase() {
        b'x' => Some([sign, 0.0, 0.0]),
        b'y' => Some([0.0, sign, 0.0]),
        b'z' => Some([0.0, 0.0, sign]),
        _ => None,
    }
}

impl Direction {
    /// Read a direction from a JSON value: `[x, y, z]`, `"x"`, `"-z"`, `"auto"` or
    /// `"local:Bolt:1:-z"`.
    pub fn parse(v: &Value) -> Result<Direction, String> {
        const HELP: &str = "A direction is three numbers [x, y, z], a world axis (x, -x, y, -y, z, -z), `auto`, or `local:<component>:<axis>` such as `local:Bolt:1:-z`.";
        match v {
            Value::Array(a) if a.len() == 3 => {
                let mut out = [0.0; 3];
                for (slot, x) in out.iter_mut().zip(a) {
                    *slot = x.as_f64().ok_or_else(|| HELP.to_owned())?;
                }
                if out.iter().any(|c| !c.is_finite()) {
                    return Err(HELP.to_owned());
                }
                unit(out).map(Direction::World).ok_or_else(|| {
                    "The direction is a zero vector; give a direction that points somewhere."
                        .to_owned()
                })
            }
            Value::String(s) => {
                let s = s.trim();
                if s.eq_ignore_ascii_case("auto") {
                    return Ok(Direction::Auto);
                }
                if let Some(a) = axis_letter(s) {
                    return Ok(Direction::World(a));
                }
                if let Some(rest) = s.strip_prefix("local:")
                    && let Some((component, axis)) = rest.rsplit_once(':')
                    && let Some(axis) = axis_letter(axis)
                    && !component.is_empty()
                {
                    return Ok(Direction::Local {
                        component: component.to_owned(),
                        axis,
                    });
                }
                Err(format!("`{s}` is not a direction. {HELP}"))
            }
            _ => Err(HELP.to_owned()),
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            Direction::World(v) => json!(v),
            Direction::Auto => json!("auto"),
            Direction::Local { component, axis } => {
                let letter = ["x", "y", "z"][(0..3).find(|&i| axis[i] != 0.0).unwrap_or(2)];
                let sign = if axis.iter().any(|c| *c < 0.0) {
                    "-"
                } else {
                    ""
                };
                json!(format!("local:{component}:{sign}{letter}"))
            }
        }
    }
}

/// A turn made while a component moves.
#[derive(Debug, Clone, PartialEq)]
pub struct Spin {
    /// A unit vector, in the assembly's coordinates as assembled.
    pub axis: V3,
    /// The point the axis passes through, as assembled; the component's centre when `None`.
    pub about: Option<V3>,
    /// How far it has turned when the step is complete.
    pub degrees: f64,
}

impl Spin {
    pub fn from_json(v: &Value) -> Result<Spin, String> {
        let triple = |key: &str| -> Result<Option<V3>, String> {
            match v.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::Array(a)) if a.len() == 3 => {
                    let mut out = [0.0; 3];
                    for (slot, x) in out.iter_mut().zip(a) {
                        *slot = x
                            .as_f64()
                            .filter(|c| c.is_finite())
                            .ok_or_else(|| format!("`rotation.{key}` must be three numbers."))?;
                    }
                    Ok(Some(out))
                }
                _ => Err(format!("`rotation.{key}` must be three numbers.")),
            }
        };
        let axis = triple("axis")?.ok_or("A rotation needs an `axis`.")?;
        let axis = unit(axis).ok_or("A rotation needs an axis that is not zero.")?;
        let degrees = v
            .get("degrees")
            .and_then(Value::as_f64)
            .filter(|d| d.is_finite())
            .ok_or("A rotation needs `degrees`, a number.")?;
        let about = triple("about_point")?;
        Ok(Spin {
            axis,
            about,
            degrees,
        })
    }

    pub fn to_json(&self) -> Value {
        json!({"axis": self.axis, "about_point": self.about, "degrees": self.degrees})
    }
}

/// One move in an exploded view.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub id: i64,
    /// Occurrence names.
    pub components: Vec<String>,
    pub direction: Direction,
    /// Millimetres.
    pub distance: f64,
    /// Steps play in increasing `order` (ties in list order).
    pub order: f64,
    /// Whether a line is drawn from where the step starts to where it takes the component.
    pub trail: bool,
    pub rotation: Option<Spin>,
    pub extra: Map<String, Value>,
}

const STEP_KEYS: [&str; 7] = [
    "id",
    "components",
    "direction",
    "distance",
    "order",
    "trail",
    "rotation",
];

impl Step {
    pub fn from_json(v: &Value) -> Step {
        let components = v
            .get("components")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        Step {
            id: int(v, "id", 0),
            components,
            direction: v
                .get("direction")
                .and_then(|d| Direction::parse(d).ok())
                .unwrap_or(Direction::Auto),
            distance: float(v, "distance", 0.0),
            order: float(v, "order", 0.0),
            trail: flag(v, "trail", false),
            rotation: v
                .get("rotation")
                .filter(|r| r.is_object())
                .and_then(|r| Spin::from_json(r).ok()),
            extra: extra_of(v, &STEP_KEYS),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), json!(self.id));
        m.insert("components".into(), json!(self.components));
        m.insert("direction".into(), self.direction.to_json());
        m.insert("distance".into(), json!(self.distance));
        m.insert("order".into(), json!(self.order));
        m.insert("trail".into(), json!(self.trail));
        m.insert(
            "rotation".into(),
            self.rotation.as_ref().map_or(Value::Null, Spin::to_json),
        );
        finish(m, &self.extra)
    }
}

/// A named exploded view.
#[derive(Debug, Clone, PartialEq)]
pub struct Explosion {
    pub id: i64,
    pub name: String,
    pub steps: Vec<Step>,
    next_step: i64,
    pub extra: Map<String, Value>,
}

impl Explosion {
    pub fn new(id: i64, name: &str) -> Explosion {
        Explosion {
            id,
            name: name.to_owned(),
            steps: Vec::new(),
            next_step: 1,
            extra: Map::new(),
        }
    }

    pub fn new_step_id(&mut self) -> i64 {
        let i = self.next_step;
        self.next_step += 1;
        i
    }

    /// The order a step added now gets: after every step there is.
    pub fn next_order(&self) -> f64 {
        self.steps.iter().map(|s| s.order).fold(0.0, f64::max) + 1.0
    }

    /// The steps in the order they play.
    pub fn sorted(&self) -> Vec<&Step> {
        let mut v: Vec<&Step> = self.steps.iter().collect();
        v.sort_by(|a, b| a.order.total_cmp(&b.order));
        v
    }

    pub fn from_json(v: &Value) -> Explosion {
        let steps: Vec<Step> = v
            .get("steps")
            .and_then(Value::as_array)
            .map(|a| a.iter().map(Step::from_json).collect())
            .unwrap_or_default();
        let known = steps.iter().map(|s| s.id).max().map_or(1, |m| m + 1);
        Explosion {
            id: int(v, "id", 0),
            name: text(v, "name", ""),
            next_step: int(v, "next_step", 1).max(known),
            steps,
            extra: extra_of(v, &["id", "name", "steps", "next_step"]),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), json!(self.id));
        m.insert("name".into(), json!(self.name));
        m.insert(
            "steps".into(),
            Value::Array(self.steps.iter().map(Step::to_json).collect()),
        );
        m.insert("next_step".into(), json!(self.next_step));
        finish(m, &self.extra)
    }
}

/// Every exploded view of an assembly.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Explosions {
    pub list: Vec<Explosion>,
    next_id: i64,
}

impl Explosions {
    pub fn from_model(model: &Map<String, Value>) -> Explosions {
        let list: Vec<Explosion> = model
            .get(MODEL_KEY)
            .and_then(Value::as_array)
            .map(|a| a.iter().map(Explosion::from_json).collect())
            .unwrap_or_default();
        let known = list.iter().map(|e| e.id).max().map_or(1, |m| m + 1);
        let stored = model.get(NEXT_KEY).and_then(Value::as_i64).unwrap_or(1);
        Explosions {
            list,
            next_id: stored.max(known),
        }
    }

    pub fn write_into(&self, model: &mut Map<String, Value>) {
        model.insert(NEXT_KEY.into(), json!(self.next_id));
        model.insert(
            MODEL_KEY.into(),
            Value::Array(self.list.iter().map(Explosion::to_json).collect()),
        );
    }

    pub fn new_id(&mut self) -> i64 {
        let i = self.next_id.max(1);
        self.next_id = i + 1;
        i
    }
}

// ------------------------------------------------------------------ checking

/// Check a step against the assembly it is for: components exist and are listed once, the
/// distance is a number that is not negative, the direction points somewhere and a local
/// axis names a component.
pub fn validate_step(asm: &Assembly, step: &Step) -> Result<(), String> {
    let valid = || {
        asm.occurrences
            .iter()
            .map(|o| o.name.clone())
            .collect::<Vec<_>>()
            .join(", ")
    };
    if step.components.is_empty() {
        return Err(format!(
            "A step needs at least one component. The components are: {}.",
            valid()
        ));
    }
    for (k, name) in step.components.iter().enumerate() {
        if !asm.occurrences.iter().any(|o| &o.name == name) {
            return Err(format!(
                "There is no component `{name}`. The components are: {}.",
                valid()
            ));
        }
        if step.components[..k].contains(name) {
            return Err(format!(
                "The component `{name}` is listed twice in the step."
            ));
        }
    }
    if !step.distance.is_finite() || step.distance < 0.0 {
        return Err(format!(
            "The distance must be a number that is not negative (got {}); use the opposite direction to move the other way.",
            step.distance
        ));
    }
    if let Direction::Local { component, .. } = &step.direction
        && !asm.occurrences.iter().any(|o| &o.name == component)
    {
        return Err(format!(
            "The direction refers to the component `{component}`, which does not exist. The components are: {}.",
            valid()
        ));
    }
    if let Some(s) = &step.rotation
        && (unit(s.axis).is_none() || !s.degrees.is_finite())
    {
        return Err("A rotation needs an axis that is not zero and a number of degrees.".into());
    }
    Ok(())
}

// ------------------------------------------------------------------ the motion

/// The progress of one step at a parameter.
#[derive(Debug, Clone, PartialEq)]
pub struct StepProgress {
    pub id: i64,
    pub order: f64,
    /// Place in the playing order, from 0.
    pub index: usize,
    /// 0 before the step starts, 1 once it is done.
    pub progress: f64,
}

/// A line from where a step starts to where it has taken a component.
#[derive(Debug, Clone, PartialEq)]
pub struct Trail {
    pub component: String,
    pub step: i64,
    /// The component's centre when the step begins (earlier steps done).
    pub start: V3,
    /// The centre at the step's current progress.
    pub end: V3,
    /// The centre when the step is complete.
    pub full_end: V3,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Playback {
    /// Every occurrence by name with the pose it has at this moment.
    pub poses: Vec<(String, Placement)>,
    pub trails: Vec<Trail>,
    pub steps: Vec<StepProgress>,
    /// Things in the view that no longer match the assembly (a component renamed away).
    pub warnings: Vec<String>,
}

fn centre_of(centres: &HashMap<String, V3>, o: &Occurrence) -> V3 {
    centres
        .get(&o.name)
        .copied()
        .unwrap_or(o.placement.position)
}

/// The centre of the grounded components (all of them when none is grounded).
pub fn base_centre(asm: &Assembly, centres: &HashMap<String, V3>) -> V3 {
    let mut pick: Vec<&Occurrence> = asm
        .occurrences
        .iter()
        .filter(|o| o.grounded && !o.suppressed)
        .collect();
    if pick.is_empty() {
        pick = asm.occurrences.iter().filter(|o| !o.suppressed).collect();
    }
    if pick.is_empty() {
        return [0.0; 3];
    }
    let sum = pick
        .iter()
        .fold([0.0; 3], |acc, o| add(acc, centre_of(centres, o)));
    scale(sum, 1.0 / pick.len() as f64)
}

/// The nearest world axis (with sign) to an offset; `+z` for no offset at all.
fn dominant_axis(off: V3) -> V3 {
    if norm(off) < 1e-9 {
        return [0.0, 0.0, 1.0];
    }
    let mut k = 0;
    for i in 1..3 {
        if off[i].abs() > off[k].abs() {
            k = i;
        }
    }
    let mut out = [0.0; 3];
    out[k] = if off[k] < 0.0 { -1.0 } else { 1.0 };
    out
}

/// One step's motion applied to a motion so far, at a progress in [0, 1].
fn advance(m: &Placement, dir: V3, step: &Step, centre: V3, progress: f64) -> Placement {
    let mut next = m.translated(scale(dir, step.distance * progress));
    if let Some(spin) = &step.rotation
        && progress > 0.0
    {
        let pivot = next.apply_point(spin.about.unwrap_or(centre));
        let axis = m.apply_direction(spin.axis);
        let w = scale(axis, (spin.degrees * progress).to_radians());
        next = next.rotated(w, Some(pivot));
    }
    next
}

fn pose(assembled: &Placement, m: &Placement) -> Placement {
    let rotation = if m.rotation == [0.0; 3] {
        assembled.rotation
    } else {
        compose(m.rotation, assembled.rotation)
    };
    Placement::new(m.apply_point(assembled.position), rotation)
}

/// Play an exploded view to the parameter `t` (clamped to [0, 1]): where every component is,
/// the trails and how far each step has got. `centres` gives each component's centre by
/// name; one that is missing is taken at the component's origin.
pub fn play(
    asm: &Assembly,
    explosion: &Explosion,
    t: f64,
    centres: &HashMap<String, V3>,
) -> Playback {
    let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
    let steps = explosion.sorted();
    let n = steps.len();
    let mut now: HashMap<&str, Placement> = HashMap::new();
    let mut full: HashMap<&str, Placement> = HashMap::new();
    let mut out = Playback::default();
    let base = base_centre(asm, centres);
    for (k, step) in steps.iter().enumerate() {
        let progress = (t * n as f64 - k as f64).clamp(0.0, 1.0);
        out.steps.push(StepProgress {
            id: step.id,
            order: step.order,
            index: k,
            progress,
        });
        for name in &step.components {
            let Some(o) = asm.occurrences.iter().find(|o| &o.name == name) else {
                out.warnings.push(format!(
                    "Step {} moves `{name}`, which is no longer in the assembly; it is skipped.",
                    step.id
                ));
                continue;
            };
            let centre = centre_of(centres, o);
            let dir = match &step.direction {
                Direction::World(v) => unit(*v),
                Direction::Auto => Some(dominant_axis(sub(centre, base))),
                Direction::Local { component, axis } => {
                    match asm.occurrences.iter().find(|c| &c.name == component) {
                        Some(c) => Some(c.placement.apply_direction(*axis)),
                        None => {
                            out.warnings.push(format!(
                                "Step {} takes its direction from `{component}`, which is no longer in the assembly; `{name}` is not moved by it.",
                                step.id
                            ));
                            None
                        }
                    }
                }
            };
            let Some(dir) = dir else { continue };
            let before = full.get(name.as_str()).cloned().unwrap_or_default();
            if step.trail {
                let mid = advance(&before, dir, step, centre, progress);
                let after = advance(&before, dir, step, centre, 1.0);
                out.trails.push(Trail {
                    component: name.clone(),
                    step: step.id,
                    start: before.apply_point(centre),
                    end: mid.apply_point(centre),
                    full_end: after.apply_point(centre),
                });
            }
            let cur = now.get(name.as_str()).cloned().unwrap_or_default();
            now.insert(name, advance(&cur, dir, step, centre, progress));
            full.insert(name, advance(&before, dir, step, centre, 1.0));
        }
    }
    for o in &asm.occurrences {
        let p = match now.get(o.name.as_str()) {
            Some(m) => pose(&o.placement, m),
            None => o.placement.clone(),
        };
        out.poses
            .push((o.name.clone(), Placement::new(p.position, p.rotation)));
    }
    out
}

/// Where every component stands in an exploded view at the parameter `t` (clamped to
/// [0, 1]; 0 is the assembled state, 1 fully exploded), taking each component's origin as
/// its centre. The assembly itself is not changed.
pub fn exploded_transforms(
    asm: &Assembly,
    explosion: &Explosion,
    t: f64,
) -> Vec<(String, Placement)> {
    play(asm, explosion, t, &HashMap::new()).poses
}

/// How [`auto_steps`] chooses a direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoMode {
    /// Along the vector from the centre to the component.
    Radial,
    /// Along the nearest world axis to that vector.
    Axis,
}

/// One step per component that is not grounded or suppressed, pushing it away from the
/// centre of the grounded components. They are taken nearest first (ties by name) and
/// the `i`-th (from 1) goes `distance * i`, so parts do not run into each other. The steps
/// have ids and orders 1, 2, 3 ...
pub fn auto_steps(
    asm: &Assembly,
    centres: &HashMap<String, V3>,
    distance: f64,
    mode: AutoMode,
    trail: bool,
) -> Vec<Step> {
    let base = base_centre(asm, centres);
    let mut movers: Vec<(f64, &Occurrence, V3)> = asm
        .occurrences
        .iter()
        .filter(|o| !o.grounded && !o.suppressed)
        .map(|o| {
            let off = sub(centre_of(centres, o), base);
            (norm(off), o, off)
        })
        .collect();
    movers.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));
    movers
        .iter()
        .enumerate()
        .map(|(i, (_, o, off))| {
            let dir = match mode {
                AutoMode::Radial => unit(*off).unwrap_or([0.0, 0.0, 1.0]),
                AutoMode::Axis => dominant_axis(*off),
            };
            Step {
                id: i as i64 + 1,
                components: vec![o.name.clone()],
                direction: Direction::World(dir),
                distance: distance * (i + 1) as f64,
                order: (i + 1) as f64,
                trail,
                rotation: None,
                extra: Map::new(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn asm(parts: &[(&str, V3, bool)]) -> Assembly {
        let mut a = Assembly::new();
        for (name, at, grounded) in parts {
            let id = a.new_id();
            a.occurrences.push(Occurrence {
                id,
                reference: crate::model::ComponentRef::default(),
                name: (*name).to_owned(),
                placement: Placement::new(*at, [0.0; 3]),
                grounded_placement: None,
                grounded: *grounded,
                suppressed: false,
                visible: true,
                extra: Map::new(),
            });
        }
        a
    }

    fn step(components: &[&str], direction: Direction, distance: f64) -> Step {
        Step {
            id: 0,
            components: components.iter().map(|s| (*s).to_owned()).collect(),
            direction,
            distance,
            order: 0.0,
            trail: false,
            rotation: None,
            extra: Map::new(),
        }
    }

    fn view(steps: Vec<Step>) -> Explosion {
        let mut e = Explosion::new(1, "v");
        for (i, mut s) in steps.into_iter().enumerate() {
            s.id = i as i64 + 1;
            s.order = i as f64 + 1.0;
            e.steps.push(s);
        }
        e
    }

    fn pos(v: &[(String, Placement)], name: &str) -> V3 {
        v.iter().find(|(n, _)| n == name).unwrap().1.position
    }

    fn close(a: V3, b: V3) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-9)
    }

    #[test]
    fn it_leaves_everything_alone_at_zero_and_moves_by_distance_at_one() {
        let a = asm(&[("a", [0.0; 3], true), ("b", [1.0, 2.0, 3.0], false)]);
        let e = view(vec![step(&["b"], Direction::World([0.0, 0.0, 1.0]), 25.0)]);
        let t0 = exploded_transforms(&a, &e, 0.0);
        assert_eq!(pos(&t0, "b"), [1.0, 2.0, 3.0]);
        let t1 = exploded_transforms(&a, &e, 1.0);
        assert!(close(pos(&t1, "b"), [1.0, 2.0, 28.0]));
        assert_eq!(pos(&t1, "a"), [0.0; 3]);
        let half = exploded_transforms(&a, &e, 0.5);
        assert!(close(pos(&half, "b"), [1.0, 2.0, 15.5]));
    }

    #[test]
    fn steps_play_one_after_another() {
        let a = asm(&[("a", [0.0; 3], true), ("b", [0.0; 3], false)]);
        let e = view(vec![
            step(&["b"], Direction::World([1.0, 0.0, 0.0]), 10.0),
            step(&["b"], Direction::World([0.0, 1.0, 0.0]), 20.0),
        ]);
        // a quarter through: the first step is half done, the second not begun
        assert!(close(
            pos(&exploded_transforms(&a, &e, 0.25), "b"),
            [5.0, 0.0, 0.0]
        ));
        // three quarters: the first is done, the second half done
        assert!(close(
            pos(&exploded_transforms(&a, &e, 0.75), "b"),
            [10.0, 10.0, 0.0]
        ));
        assert!(close(
            pos(&exploded_transforms(&a, &e, 1.0), "b"),
            [10.0, 20.0, 0.0]
        ));
    }

    #[test]
    fn the_order_field_decides_the_playing_order_not_the_list_position() {
        let a = asm(&[("a", [0.0; 3], true), ("b", [0.0; 3], false)]);
        let mut e = view(vec![
            step(&["b"], Direction::World([1.0, 0.0, 0.0]), 10.0),
            step(&["b"], Direction::World([0.0, 1.0, 0.0]), 20.0),
        ]);
        e.steps[0].order = 5.0;
        e.steps[1].order = 2.0;
        // the y step now plays first
        assert!(close(
            pos(&exploded_transforms(&a, &e, 0.25), "b"),
            [0.0, 10.0, 0.0]
        ));
    }

    #[test]
    fn t_outside_the_range_is_clamped() {
        let a = asm(&[("a", [0.0; 3], true), ("b", [0.0; 3], false)]);
        let e = view(vec![step(&["b"], Direction::World([1.0, 0.0, 0.0]), 10.0)]);
        assert!(close(
            pos(&exploded_transforms(&a, &e, 3.0), "b"),
            [10.0, 0.0, 0.0]
        ));
        assert!(close(
            pos(&exploded_transforms(&a, &e, -1.0), "b"),
            [0.0; 3]
        ));
    }

    #[test]
    fn a_local_axis_follows_the_named_components_pose() {
        let mut a = asm(&[("a", [0.0; 3], true), ("b", [5.0, 0.0, 0.0], false)]);
        // a is turned a quarter turn about z, so its local x points along world y
        a.occurrences[0].placement.rotation = [0.0, 0.0, std::f64::consts::FRAC_PI_2];
        let e = view(vec![step(
            &["b"],
            Direction::Local {
                component: "a".into(),
                axis: [1.0, 0.0, 0.0],
            },
            7.0,
        )]);
        assert!(close(
            pos(&exploded_transforms(&a, &e, 1.0), "b"),
            [5.0, 7.0, 0.0]
        ));
    }

    #[test]
    fn a_spin_turns_about_the_axis_through_its_point() {
        let a = asm(&[("a", [0.0; 3], true), ("b", [10.0, 0.0, 0.0], false)]);
        let mut s = step(&["b"], Direction::World([0.0, 0.0, 1.0]), 8.0);
        s.rotation = Some(Spin {
            axis: [0.0, 0.0, 1.0],
            about: Some([0.0; 3]),
            degrees: 90.0,
        });
        let e = view(vec![s]);
        let t = exploded_transforms(&a, &e, 1.0);
        // up 8, and a quarter turn about the z axis through the origin takes (10,0) to (0,10)
        assert!(close(pos(&t, "b"), [0.0, 10.0, 8.0]));
        let r = t.iter().find(|(n, _)| n == "b").unwrap().1.rotation;
        assert!((r[2] - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
        let half = exploded_transforms(&a, &e, 0.5);
        let r = half.iter().find(|(n, _)| n == "b").unwrap().1.rotation;
        assert!((r[2] - std::f64::consts::FRAC_PI_4).abs() < 1e-9);
    }

    #[test]
    fn a_spin_about_the_components_own_centre_travels_with_the_step() {
        let a = asm(&[("a", [0.0; 3], true), ("b", [10.0, 0.0, 0.0], false)]);
        let mut s = step(&["b"], Direction::World([1.0, 0.0, 0.0]), 10.0);
        s.rotation = Some(Spin {
            axis: [0.0, 0.0, 1.0],
            about: None,
            degrees: 90.0,
        });
        let e = view(vec![s]);
        // it turns about its own origin as it goes, so it ends up 10 further along x
        // having turned a quarter
        let t = exploded_transforms(&a, &e, 1.0);
        assert!(close(pos(&t, "b"), [20.0, 0.0, 0.0]));
        let r = t.iter().find(|(n, _)| n == "b").unwrap().1.rotation;
        assert!((r[2] - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
    }

    #[test]
    fn a_later_spin_axis_is_carried_by_the_turns_before_it() {
        let a = asm(&[("a", [0.0; 3], true), ("b", [10.0, 0.0, 0.0], false)]);
        let mut s1 = step(&["b"], Direction::World([0.0, 0.0, 1.0]), 0.0);
        s1.rotation = Some(Spin {
            axis: [0.0, 0.0, 1.0],
            about: Some([0.0; 3]),
            degrees: 90.0,
        });
        let mut s2 = step(&["b"], Direction::World([0.0, 0.0, 1.0]), 0.0);
        s2.rotation = Some(Spin {
            axis: [1.0, 0.0, 0.0],
            about: None,
            degrees: 90.0,
        });
        let e = view(vec![s1, s2]);
        let t = exploded_transforms(&a, &e, 1.0);
        // the first turn takes the component's x axis to y and its position to (0, 10, 0); the
        // second turns about that carried axis (now y), which leaves the x direction of the
        // component pointing along y
        assert!(close(pos(&t, "b"), [0.0, 10.0, 0.0]));
        let p = &t.iter().find(|(n, _)| n == "b").unwrap().1;
        assert!(close(p.apply_direction([1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]));
        // and its z axis, turned a quarter about y, points along x
        assert!(close(p.apply_direction([0.0, 0.0, 1.0]), [1.0, 0.0, 0.0]));
    }

    #[test]
    fn auto_pushes_each_component_away_along_the_dominant_axis() {
        let a = asm(&[
            ("base", [0.0; 3], true),
            ("p", [10.0, 3.0, 1.0], false),
            ("q", [-2.0, -9.0, 4.0], false),
            ("r", [0.0, 0.0, 0.0], false),
        ]);
        let e = view(vec![step(&["p", "q", "r"], Direction::Auto, 5.0)]);
        let t = exploded_transforms(&a, &e, 1.0);
        assert!(close(pos(&t, "p"), [15.0, 3.0, 1.0]));
        assert!(close(pos(&t, "q"), [-2.0, -14.0, 4.0]));
        // no offset at all goes up
        assert!(close(pos(&t, "r"), [0.0, 0.0, 5.0]));
    }

    #[test]
    fn auto_steps_are_nearest_first_with_growing_distance_and_deterministic() {
        let a = asm(&[
            ("base", [0.0; 3], true),
            ("far", [0.0, 0.0, 30.0], false),
            ("near", [0.0, 0.0, 10.0], false),
            ("mid", [20.0, 0.0, 0.0], false),
        ]);
        let steps = auto_steps(&a, &HashMap::new(), 12.0, AutoMode::Radial, true);
        let names: Vec<&str> = steps.iter().map(|s| s.components[0].as_str()).collect();
        assert_eq!(names, ["near", "mid", "far"]);
        let d: Vec<f64> = steps.iter().map(|s| s.distance).collect();
        assert_eq!(d, [12.0, 24.0, 36.0]);
        assert_eq!(steps[1].direction, Direction::World([1.0, 0.0, 0.0]));
        assert!(steps.iter().all(|s| s.trail));
        assert_eq!(
            steps,
            auto_steps(&a, &HashMap::new(), 12.0, AutoMode::Radial, true)
        );
        // axis mode snaps an oblique offset to its dominant axis
        let b = asm(&[("base", [0.0; 3], true), ("x", [10.0, 6.0, -2.0], false)]);
        let s = auto_steps(&b, &HashMap::new(), 4.0, AutoMode::Axis, false);
        assert_eq!(s[0].direction, Direction::World([1.0, 0.0, 0.0]));
        let r = auto_steps(&b, &HashMap::new(), 4.0, AutoMode::Radial, false);
        let n = (100.0f64 + 36.0 + 4.0).sqrt();
        match &r[0].direction {
            Direction::World(v) => assert!(close(*v, [10.0 / n, 6.0 / n, -2.0 / n])),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn trails_run_from_the_start_of_the_step_to_where_it_has_got() {
        let a = asm(&[("a", [0.0; 3], true), ("b", [1.0, 1.0, 1.0], false)]);
        let mut s1 = step(&["b"], Direction::World([1.0, 0.0, 0.0]), 10.0);
        s1.trail = true;
        let mut s2 = step(&["b"], Direction::World([0.0, 1.0, 0.0]), 4.0);
        s2.trail = true;
        let e = view(vec![s1, s2]);
        let p = play(&a, &e, 0.25, &HashMap::new());
        assert_eq!(p.trails.len(), 2);
        assert!(close(p.trails[0].start, [1.0, 1.0, 1.0]));
        assert!(close(p.trails[0].end, [6.0, 1.0, 1.0]));
        assert!(close(p.trails[0].full_end, [11.0, 1.0, 1.0]));
        // the second step starts where the first ends and has not begun
        assert!(close(p.trails[1].start, [11.0, 1.0, 1.0]));
        assert!(close(p.trails[1].end, [11.0, 1.0, 1.0]));
        assert!(close(p.trails[1].full_end, [11.0, 5.0, 1.0]));
    }

    #[test]
    fn progress_is_reported_per_step() {
        let a = asm(&[("a", [0.0; 3], true), ("b", [0.0; 3], false)]);
        let e = view(vec![
            step(&["b"], Direction::World([1.0, 0.0, 0.0]), 1.0),
            step(&["b"], Direction::World([1.0, 0.0, 0.0]), 1.0),
        ]);
        let p = play(&a, &e, 0.75, &HashMap::new());
        let got: Vec<f64> = p.steps.iter().map(|s| s.progress).collect();
        assert_eq!(got, [1.0, 0.5]);
    }

    #[test]
    fn a_missing_component_is_skipped_with_a_warning() {
        let a = asm(&[("a", [0.0; 3], true)]);
        let e = view(vec![step(
            &["gone"],
            Direction::World([1.0, 0.0, 0.0]),
            1.0,
        )]);
        let p = play(&a, &e, 1.0, &HashMap::new());
        assert_eq!(p.warnings.len(), 1);
        assert!(p.warnings[0].contains("gone"));
    }

    #[test]
    fn steps_are_checked() {
        let a = asm(&[("a", [0.0; 3], true), ("b", [0.0; 3], false)]);
        let ok = step(&["b"], Direction::World([1.0, 0.0, 0.0]), 1.0);
        assert!(validate_step(&a, &ok).is_ok());
        let e = validate_step(&a, &step(&["zz"], Direction::Auto, 1.0)).unwrap_err();
        assert!(e.contains("`zz`") && e.contains("a, b"), "{e}");
        assert!(validate_step(&a, &step(&[], Direction::Auto, 1.0)).is_err());
        assert!(validate_step(&a, &step(&["b", "b"], Direction::Auto, 1.0)).is_err());
        assert!(validate_step(&a, &step(&["b"], Direction::Auto, -1.0)).is_err());
        assert!(validate_step(&a, &step(&["b"], Direction::Auto, f64::NAN)).is_err());
        let local = Direction::Local {
            component: "nope".into(),
            axis: [0.0, 0.0, 1.0],
        };
        assert!(validate_step(&a, &step(&["b"], local, 1.0)).is_err());
    }

    #[test]
    fn directions_parse_and_print() {
        assert_eq!(
            Direction::parse(&json!([0, 0, 2])).unwrap(),
            Direction::World([0.0, 0.0, 1.0])
        );
        assert_eq!(
            Direction::parse(&json!("-y")).unwrap(),
            Direction::World([0.0, -1.0, 0.0])
        );
        assert_eq!(Direction::parse(&json!("auto")).unwrap(), Direction::Auto);
        let l = Direction::parse(&json!("local:Bolt:1:-z")).unwrap();
        assert_eq!(
            l,
            Direction::Local {
                component: "Bolt:1".into(),
                axis: [0.0, 0.0, -1.0]
            }
        );
        assert_eq!(l.to_json(), json!("local:Bolt:1:-z"));
        assert!(Direction::parse(&json!([0, 0, 0])).is_err());
        assert!(Direction::parse(&json!("sideways")).is_err());
    }

    #[test]
    fn views_round_trip_through_the_model_and_keep_unknown_keys() {
        let mut ex = Explosions::default();
        let id = ex.new_id();
        let mut e = Explosion::new(id, "Service");
        e.extra.insert("note".into(), json!("kept"));
        let sid = e.new_step_id();
        let mut s = step(&["b"], Direction::World([0.0, 0.0, 1.0]), 3.0);
        s.id = sid;
        s.order = 1.0;
        s.rotation = Some(Spin {
            axis: [0.0, 0.0, 1.0],
            about: None,
            degrees: 360.0,
        });
        s.extra.insert("future".into(), json!(1));
        e.steps.push(s);
        ex.list.push(e);
        let mut model = Map::new();
        ex.write_into(&mut model);
        let back = Explosions::from_model(&model);
        assert_eq!(back, ex);
        assert_eq!(back.list[0].extra["note"], "kept");
    }
}
