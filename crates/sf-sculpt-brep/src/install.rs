//! The hooks that let the sculpt commands (`sf-sculpt`) hang a skin on a body of a part.
//! `install` is called once by the program that builds the command registry.

use crate::BrepFrame;
use serde_json::Value;
use sf_core::command::CommandError;
use sf_core::session::Session;
use sf_kernel::Shape;
use sf_sculpt::{BrepBinding, BrepHooks, Frame};
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

/// A frame made, with the hash of the part's model it was made for and the features that were
/// building the part then (see `features_of`).
struct Cached {
    hash: u64,
    frame: Rc<BrepFrame>,
    features: Vec<i64>,
}

/// The frames made so far, by document and skin number. A look at a sculpt does not rebuild the
/// part unless the part has changed.
#[derive(Default)]
struct FrameCache {
    map: HashMap<(String, u64), Cached>,
}

/// The ids of the features of the part that are building it (not suppressed), so that a feature
/// that was added since a skin was made can be told from a feature that was only edited.
fn features_of(s: &Session, doc: &str) -> Result<Vec<i64>, CommandError> {
    let (_, entry) = s.entry(Some(doc))?;
    Ok(entry
        .doc
        .model
        .get("features")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter(|f| {
                    !f.get("suppressed")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                })
                .filter_map(|f| f.get("id").and_then(Value::as_i64))
                .collect()
        })
        .unwrap_or_default())
}

static NEXT_UID: AtomicU64 = AtomicU64::new(0);

fn new_uid() -> u64 {
    let base = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64);
    // clear of the previous skin's number even within one clock tick
    let mut last = NEXT_UID.load(Ordering::Relaxed);
    loop {
        let next = base.max(last + 1);
        match NEXT_UID.compare_exchange(last, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return next,
            Err(seen) => last = seen,
        }
    }
}

fn model_hash(s: &Session, doc: &str) -> Result<u64, CommandError> {
    let (_, entry) = s.entry(Some(doc))?;
    let mut h = DefaultHasher::new();
    serde_json::to_string(&entry.doc.model)
        .unwrap_or_default()
        .hash(&mut h);
    Ok(h.finish())
}

/// A body of the part as a skin sees it: the shape the skin is made on, the bodies that shape is
/// the union of (the body itself among them) and the touching bodies whose union failed.
#[derive(Clone)]
pub struct Skinned {
    pub name: String,
    pub shape: Shape,
    pub covers: Vec<String>,
    pub not_fused: Vec<String>,
}

/// One shape for a body made of several solids that touch or overlap (their union), so that the
/// skin has no inner walls. Solids that are apart are left as they are (the body is then
/// several pieces, each with its own closed skin).
fn solid_union(shape: &Shape) -> Shape {
    let Ok(solids) = shape.solids() else {
        return shape.clone();
    };
    if solids.len() < 2 {
        return shape.clone();
    }
    let any_touch = (0..solids.len())
        .any(|i| (i + 1..solids.len()).any(|j| bodies_touch(&solids[i], &solids[j])));
    if !any_touch {
        return shape.clone();
    }
    let refs: Vec<&Shape> = solids.iter().collect();
    sf_kernel::fuse_all(&refs).map_or_else(|| shape.clone(), |f| sf_kernel::unify(&f))
}

/// The valid bodies of the part, each with the shape its skin is made on. Bodies that touch or
/// overlap each other (a wing that pokes into a body, a box made as a new body on top of another
/// box) are one shape for the skin: every one of them is given the union of the group, so one
/// skin covers all of them, there is no inner material under it, and the sculpt on one body
/// goes on in the other. A body that touches none is its own shape (its own solids fused).
pub(crate) fn bodies(s: &mut Session, doc: &str) -> Result<Vec<Skinned>, CommandError> {
    let (_, built) = sf_part::commands::rebuilt(s, Some(doc))?;
    let live: Vec<(String, Shape)> = built
        .bodies
        .iter()
        .filter(|b| b.valid())
        .map(|b| (b.name.clone(), b.shape.clone()))
        .collect();
    Ok(skin_bodies(live))
}

/// The shapes skins are made on for the valid bodies of a part, by name, in the same order (as
/// `bodies` gives them for an open part). For a part that is not open in a session (a component of an assembly read from
/// its file) the same grouping and union, so its skins are found again on the same shapes.
pub fn skin_bodies(bodies: Vec<(String, Shape)>) -> Vec<Skinned> {
    let live: Vec<(String, Shape)> = bodies
        .into_iter()
        .map(|(name, shape)| (name, solid_union(&shape)))
        .collect();
    let n = live.len();
    // groups of bodies that touch, found by walking from each body not yet in a group
    let mut group: Vec<Option<usize>> = vec![None; n];
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for first in 0..n {
        if group[first].is_some() {
            continue;
        }
        let g = groups.len();
        group[first] = Some(g);
        let mut members = vec![first];
        let mut at = 0;
        while at < members.len() {
            let a = members[at];
            at += 1;
            for b in 0..n {
                if group[b].is_none() && bodies_touch(&live[a].1, &live[b].1) {
                    group[b] = Some(g);
                    members.push(b);
                }
            }
        }
        groups.push(members);
    }
    let mut united: Vec<Option<Shape>> = vec![None; groups.len()];
    for (g, members) in groups.iter().enumerate() {
        if members.len() > 1 {
            let parts: Vec<&Shape> = members.iter().map(|&i| &live[i].1).collect();
            united[g] = sf_kernel::fuse_all(&parts).map(|f| sf_kernel::unify(&f));
        }
    }
    let names: Vec<String> = live.iter().map(|(n, _)| n.clone()).collect();
    live.into_iter()
        .enumerate()
        .map(|(i, (name, shape))| {
            let g = group[i].expect("every body is in a group");
            let members: Vec<String> = groups[g].iter().map(|&k| names[k].clone()).collect();
            match &united[g] {
                Some(u) => Skinned {
                    name,
                    shape: u.clone(),
                    covers: members,
                    not_fused: Vec::new(),
                },
                None => {
                    // alone, or the union failed: the body keeps its own shape
                    let not_fused = members.iter().filter(|m| **m != name).cloned().collect();
                    Skinned {
                        covers: vec![name.clone()],
                        name,
                        shape,
                        not_fused,
                    }
                }
            }
        })
        .collect()
}

/// Whether two bodies meet or overlap (to within a millionth of their size).
fn bodies_touch(a: &Shape, b: &Shape) -> bool {
    let (Ok(Some(x)), Ok(Some(y))) = (a.bounding_box(), b.bounding_box()) else {
        return false;
    };
    let size = x
        .size()
        .iter()
        .chain(y.size().iter())
        .fold(0.0f64, |m, v| m.max(*v));
    let tolerance = 1e-6 * size.max(1.0);
    if (0..3).any(|k| x.max[k] + tolerance < y.min[k] || y.max[k] + tolerance < x.min[k]) {
        return false;
    }
    sf_kernel::shapes_touch(a, b, tolerance)
}

fn body_error(names: &[Skinned], what: String) -> CommandError {
    CommandError::new("unknown_body", what).with_hint(if names.is_empty() {
        "The part has no bodies yet.".to_owned()
    } else {
        format!(
            "The bodies are: {}.",
            names
                .iter()
                .map(|b| b.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )
    })
}

fn pick(names: Vec<Skinned>, which: Option<&Value>) -> Result<Skinned, CommandError> {
    match which {
        None | Some(Value::Null) => match names.len() {
            // the one body of the part is the one the skin hangs on
            1 => Ok(names.into_iter().next().expect("one body")),
            0 => Err(body_error(
                &names,
                "No 3D body found. Extrude a sketch in 3D Model first.".to_owned(),
            )),
            _ if names.iter().all(|b| b.shape.same_as(&names[0].shape)) => {
                // bodies that touch carry one skin: any of them names it
                Ok(names.into_iter().next().expect("bodies"))
            }
            _ => Err(body_error(
                &names,
                "The part has several bodies: say which one the skin hangs on with `body`."
                    .to_owned(),
            )),
        },
        Some(Value::String(n)) => match names.iter().position(|b| b.name == *n) {
            Some(k) => Ok(names.into_iter().nth(k).expect("found")),
            None => Err(body_error(
                &names,
                format!("The part has no body called `{n}`."),
            )),
        },
        Some(v) => match v.as_u64() {
            Some(k) if (k as usize) < names.len() => {
                Ok(names.into_iter().nth(k as usize).expect("in range"))
            }
            _ => Err(body_error(
                &names,
                format!("`body` must be the name of a body or its number, not {v}."),
            )),
        },
    }
}

fn kernel_error(e: crate::BrepError) -> CommandError {
    CommandError::new("body_frame", format!("The body cannot carry a skin: {e}"))
}

fn longest_side(shape: &Shape) -> Result<f64, CommandError> {
    let b = shape
        .bounding_box()
        .map_err(|e| kernel_error(e.into()))?
        .ok_or_else(|| kernel_error(crate::BrepError("the body has no extent".to_owned())))?;
    Ok(b.size().iter().fold(0.0f64, |m, v| m.max(*v)))
}

fn make(
    s: &mut Session,
    doc: &str,
    body: Skinned,
    cells: u32,
) -> Result<(BrepBinding, Rc<dyn Frame>), CommandError> {
    let edge = longest_side(&body.shape)? / f64::from(cells.max(1));
    let mut frame = BrepFrame::new(body.shape, edge).map_err(kernel_error)?;
    frame.set_covers(body.covers, body.not_fused);
    let binding = frame.to_binding(&body.name, new_uid());
    let hash = model_hash(s, doc)?;
    let features = features_of(s, doc)?;
    let frame = Rc::new(frame);
    s.ext::<FrameCache>().map.insert(
        (doc.to_owned(), binding.uid),
        Cached {
            hash,
            frame: Rc::clone(&frame),
            features,
        },
    );
    Ok((binding, frame))
}

fn bind(
    s: &mut Session,
    doc: &str,
    body: Option<&Value>,
    cells: u32,
) -> Result<(BrepBinding, Rc<dyn Frame>), CommandError> {
    let body = pick(bodies(s, doc)?, body)?;
    make(s, doc, body, cells)
}

fn rebind(
    s: &mut Session,
    doc: &str,
    body: &str,
    cells: u32,
) -> Result<(BrepBinding, Rc<dyn Frame>), CommandError> {
    let body = pick(bodies(s, doc)?, Some(&Value::String(body.to_owned())))?;
    make(s, doc, body, cells)
}

fn frame(
    s: &mut Session,
    doc: &str,
    _sculpt: &str,
    b: &BrepBinding,
) -> Result<Rc<dyn Frame>, CommandError> {
    let hash = model_hash(s, doc)?;
    if let Some(c) = s.ext::<FrameCache>().map.get(&(doc.to_owned(), b.uid))
        && c.hash == hash
    {
        return Ok(Rc::clone(&c.frame) as Rc<dyn Frame>);
    }
    let names = bodies(s, doc)?;
    let Some(body) = names.iter().find(|x| x.name == b.body) else {
        return Err(body_error(
            &names,
            format!(
                "The body `{}` the sculpt hangs on is not in the part.",
                b.body
            ),
        ));
    };
    let (mut f, _lost) = BrepFrame::restore(b, body.shape.clone()).map_err(kernel_error)?;
    f.set_covers(body.covers.clone(), body.not_fused.clone());
    let f = Rc::new(f);
    let features = features_of(s, doc)?;
    s.ext::<FrameCache>().map.insert(
        (doc.to_owned(), b.uid),
        Cached {
            hash,
            frame: Rc::clone(&f),
            features,
        },
    );
    Ok(f as Rc<dyn Frame>)
}

/// After a command changed a part: every sculpt on one of its bodies follows the body. When the
/// body has other faces than the skin was made for (see `grow`) the skin is made anew and the
/// sculpt carried onto it, and the new skin is stored in the sculpt (inside the undo step of the
/// command); otherwise the frame is only found again on the new body, which keeps the cache right
/// for the next change. Returns what to tell the person.
pub(crate) fn regrow(s: &mut Session, doc: &str) -> Result<Vec<String>, CommandError> {
    let mut store = {
        let (_, entry) = s.entry(Some(doc))?;
        sf_sculpt::commands::store::Store::read(&entry.doc)?
    };
    let todo = crate::grow::on_bodies(&store);
    if todo.is_empty() {
        return Ok(Vec::new());
    }
    let hash = model_hash(s, doc)?;
    let mut notes = Vec::new();
    let mut changed = false;
    for k in todo {
        let name = store.sculpts[k].name.clone();
        let Some(b) = store.sculpts[k].sculpt.brep.clone() else {
            continue;
        };
        let (old, old_features) = match s.ext::<FrameCache>().map.get(&(doc.to_owned(), b.uid)) {
            Some(c) if c.hash != hash => (Rc::clone(&c.frame), c.features.clone()),
            // nothing has changed in the part, or this skin was never looked at
            _ => continue,
        };
        let Some(body) = bodies(s, doc)?.into_iter().find(|x| x.name == b.body) else {
            continue;
        };
        let shape = body.shape;
        let added = features_of(s, doc)?
            .iter()
            .any(|id| !old_features.contains(id));
        if !(crate::grow::topology_changed(&old, &shape).map_err(kernel_error)?
            || (added && crate::grow::reshaped(&old, &shape).map_err(kernel_error)?))
        {
            // the same faces: found again on the new body, as the next look at the sculpt would
            frame(s, doc, &name, &b)?;
            continue;
        }
        let (mut fresh, layers, cells) =
            crate::grow::grow(&old, shape, &store.sculpts[k].sculpt.layers)
                .map_err(kernel_error)?;
        fresh.set_covers(body.covers, body.not_fused);
        let binding = fresh.to_binding(&b.body, new_uid());
        let features = features_of(s, doc)?;
        s.ext::<FrameCache>().map.insert(
            (doc.to_owned(), binding.uid),
            Cached {
                hash,
                frame: Rc::new(fresh),
                features,
            },
        );
        let e = &mut store.sculpts[k].sculpt;
        e.layers = layers;
        e.n = cells;
        e.brep = Some(binding.into());
        notes.push(format!(
            "The sculpt `{name}` was made anew over the changed body `{}`; what was sculpted on the faces that stayed is kept.",
            b.body
        ));
        changed = true;
    }
    if changed {
        let d = s.document_mut(Some(doc))?;
        store.write(d)?;
    }
    Ok(notes)
}

/// Let the sculpt commands make skins on the bodies of parts. Safe to call more than once.
pub fn install() {
    sf_sculpt::install_brep(BrepHooks {
        bind,
        frame,
        rebind,
    });
}
