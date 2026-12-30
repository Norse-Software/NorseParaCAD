//! Holding a component by geometry that is not on its body: the three planes, the three axes and
//! the point at its origin, and the work planes, axes and points its part has. The assembly has an
//! origin too, with the same planes, axes and point: a constraint names it as component 0.
//!
//! Such a side of a constraint is kept as an attachment of the kind `datum`, with the name of what
//! it holds in place of a reference to a face. It is looked up by that name at every rebuild, so
//! it follows a work plane that moves; a name that is gone is an error of the constraint, never a
//! guess.

use std::rc::Rc;

use serde_json::{Value, json};
use sf_core::command::CommandError;

use crate::commands::{Built, invalid, refuse_copy};
use crate::model::{AXIS, Assembly, Attachment, Frame, Occurrence, PLANE, POINT};
use crate::placement::V3;

/// The `kind` of an attachment that holds a datum.
pub const KIND: &str = "datum";
/// The component number that means the assembly itself.
pub const ASSEMBLY: i64 = 0;
/// What the assembly is called where a component's name stands.
pub const ASSEMBLY_NAME: &str = "Assembly";
/// The key of the datum's name in the attachment.
const NAME: &str = "datum";

/// The planes, axes and point every component and the assembly have. The planes look the way the
/// planes of a part look.
pub const ORIGIN: [&str; 7] = ["XY", "XZ", "YZ", "X", "Y", "Z", "origin"];

/// The work geometry of a part as it is built: by name, in the part's own coordinates.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WorkSet {
    pub planes: Vec<(String, V3, V3)>,
    pub axes: Vec<(String, V3, V3)>,
    pub points: Vec<(String, V3)>,
}

impl WorkSet {
    pub(crate) fn of(built: &sf_part::Rebuilt) -> WorkSet {
        let mut w = WorkSet::default();
        for (name, p) in &built.planes {
            if !ORIGIN.contains(&name.as_str()) {
                w.planes.push((name.clone(), p.origin, p.normal));
            }
        }
        for (name, a) in &built.work.axes {
            w.axes.push((name.clone(), a.origin, a.dir));
        }
        for (name, p) in &built.work.points {
            w.points.push((name.clone(), *p));
        }
        // a coordinate system has brought its planes already
        for (name, u) in &built.work.ucs {
            for (axis, dir) in [("X", u.x), ("Y", u.y), ("Z", u.z)] {
                w.axes.push((format!("{name} {axis}"), u.origin, dir));
            }
            w.points.push((format!("{name} origin"), u.origin));
        }
        w
    }

    pub fn is_empty(&self) -> bool {
        self.planes.is_empty() && self.axes.is_empty() && self.points.is_empty()
    }

    /// Every piece called this, as a frame.
    fn frames(&self, name: &str) -> Vec<Frame> {
        let mut out = Vec::new();
        for (n, o, d) in &self.planes {
            if n == name {
                out.push(frame(PLANE, *o, *d, format!("work plane {n}")));
            }
        }
        for (n, o, d) in &self.axes {
            if n == name {
                out.push(frame(AXIS, *o, *d, format!("work axis {n}")));
            }
        }
        for (n, o) in &self.points {
            if n == name {
                out.push(frame(POINT, *o, [0.0, 0.0, 1.0], format!("work point {n}")));
            }
        }
        out
    }

    fn names(&self) -> Vec<&str> {
        self.planes
            .iter()
            .map(|p| p.0.as_str())
            .chain(self.axes.iter().map(|a| a.0.as_str()))
            .chain(self.points.iter().map(|p| p.0.as_str()))
            .collect()
    }

    /// The names by sort, for a list to choose from.
    pub(crate) fn to_json(&self) -> Value {
        json!({
            "planes": self.planes.iter().map(|p| &p.0).collect::<Vec<_>>(),
            "axes": self.axes.iter().map(|p| &p.0).collect::<Vec<_>>(),
            "points": self.points.iter().map(|p| &p.0).collect::<Vec<_>>(),
        })
    }
}

fn frame(kind: &str, origin: V3, direction: V3, label: String) -> Frame {
    Frame {
        kind: kind.to_owned(),
        origin,
        direction,
        label,
        ..Frame::default()
    }
}

/// The frame of an origin plane, axis or point.
fn origin_frame(name: &str) -> Option<Frame> {
    let o = [0.0; 3];
    Some(match name {
        "XY" => frame(PLANE, o, [0.0, 0.0, 1.0], "XY plane".to_owned()),
        "XZ" => frame(PLANE, o, [0.0, -1.0, 0.0], "XZ plane".to_owned()),
        "YZ" => frame(PLANE, o, [1.0, 0.0, 0.0], "YZ plane".to_owned()),
        "X" => frame(AXIS, o, [1.0, 0.0, 0.0], "X axis".to_owned()),
        "Y" => frame(AXIS, o, [0.0, 1.0, 0.0], "Y axis".to_owned()),
        "Z" => frame(AXIS, o, [0.0, 0.0, 1.0], "Z axis".to_owned()),
        "origin" => frame(POINT, o, [0.0, 0.0, 1.0], "origin point".to_owned()),
        _ => return None,
    })
}

/// The name of what an attachment of this kind holds; `None` for a face or an edge.
pub(crate) fn name_of(att: &Attachment) -> Option<&str> {
    if att.kind != KIND {
        return None;
    }
    att.extra.get(NAME).and_then(Value::as_str)
}

/// Whether an attachment is on the assembly itself.
pub(crate) fn on_assembly(att: &Attachment) -> bool {
    att.kind == KIND && att.occurrence == ASSEMBLY
}

fn attachment(occurrence: i64, name: &str, frame: Frame) -> Attachment {
    Attachment {
        occurrence,
        kind: KIND.to_owned(),
        reference: None,
        frame,
        extra: [(NAME.to_owned(), json!(name))].into_iter().collect(),
    }
}

/// Make the attachment for a datum of a component, or (`None`) of the assembly.
pub(crate) fn attach(
    asm: &Assembly,
    b: &Built,
    occurrence: Option<&Occurrence>,
    name: &str,
) -> Result<Attachment, CommandError> {
    let name = name.trim();
    let Some(o) = occurrence else {
        return origin_frame(name)
            .map(|f| attachment(ASSEMBLY, name, f))
            .ok_or_else(|| {
                CommandError::new(
                    "unknown_datum",
                    format!("The assembly has nothing called `{name}` to hold to."),
                )
                .with_hint(format!(
                    "The assembly has {}. Work planes and axes belong to parts: name the component too.",
                    ORIGIN.join(", ")
                ))
            });
    };
    refuse_copy(asm, o.id, "be held by a constraint")?;
    if let Some(f) = origin_frame(name) {
        return Ok(attachment(o.id, name, f));
    }
    let work = b.rebuild.state(o.id).and_then(|s| s.work.clone());
    let work = work.unwrap_or_default();
    let mut found = work.frames(name);
    match found.len() {
        1 if crate::adaptive::adaptive(o) => Err(CommandError::new(
            "adaptive_work",
            format!(
                "`{}` is adaptive, so its work geometry moves while the assembly looks for its size.",
                o.name
            ),
        )
        .with_hint("Hold it by a face, or by its origin.")),
        1 => Ok(attachment(o.id, name, found.remove(0))),
        0 => {
            let names = work.names();
            let own = if names.is_empty() {
                "no work planes, axes or points of its own".to_owned()
            } else {
                format!("the work geometry {}", names.join(", "))
            };
            Err(CommandError::new(
                "unknown_datum",
                format!("`{}` has nothing called `{name}` to hold to.", o.name),
            )
            .with_hint(format!(
                "Every component has {}; this one has {own}.",
                ORIGIN.join(", ")
            )))
        }
        _ => Err(invalid(format!(
            "`{}` has more than one piece of work geometry called `{name}`: rename one of them in the part.",
            o.name
        ))),
    }
}

/// The frame of a datum attachment as the component is now, or why there is none.
pub(crate) fn lookup(
    att: &mut Attachment,
    occurrence: Option<&Occurrence>,
    work: Option<&Rc<WorkSet>>,
) -> Result<Frame, String> {
    let name = name_of(att)
        .ok_or_else(|| "it does not say what it holds on to".to_owned())?
        .to_owned();
    let who = occurrence.map_or_else(|| "the assembly".to_owned(), crate::rebuild::label_of);
    if let Some(f) = origin_frame(&name) {
        att.frame = f.clone();
        return Ok(f);
    }
    if occurrence.is_some_and(crate::adaptive::adaptive) {
        return Err(format!(
            "{who} is adaptive now, and cannot be held by its work geometry ({name})"
        ));
    }
    // of two pieces with one name, the one of the sort it held
    let found = work
        .map(|w| w.frames(&name))
        .unwrap_or_default()
        .into_iter()
        .find(|f| f.kind == att.frame.kind)
        .ok_or_else(|| {
            let what = match att.frame.kind.as_str() {
                PLANE => "work plane",
                AXIS => "work axis",
                _ => "work point",
            };
            format!("{who} has no {what} called {name} any more")
        })?;
    att.frame = found.clone();
    Ok(found)
}
