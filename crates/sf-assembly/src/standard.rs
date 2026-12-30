//! Change the size of a placed standard part (a bolt M6 to M8, a nut, a washer, a pin), or put a
//! similar standard part in its place (a socket head cap screw for a hex head bolt), keeping the
//! constraints that hold it.
//!
//! A standard part is a file the catalogue made (`catalog.make`); what it is (kind, size, length,
//! thread) is read back from it (`sf_catalog::standard::identify`). The new size is made by the
//! catalogue too, saved beside the old file under the name the catalogue window gives it (and
//! used again when it is there already), and the component is pointed at it.
//!
//! The constraints follow the pieces they held: every face and edge of a catalogue part is made by
//! the same features in every size, so a piece of the old part is found on the new one as the
//! piece of the same sort (flat, round, a line, a circle) facing the same way, with the same rank
//! among those along the part's axis (the underside of the head, the shank, the tip). For a
//! similar kind with another number of such pieces, the one at the nearest place along the part
//! (as a share of the part's length) is taken. When a piece has nothing like it on the new part,
//! or the constraints cannot all be satisfied again, nothing is changed and the reason is said.

use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_catalog::standard::{self as cat, Standard};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::model::DocKind;
use sf_core::session::Session;
use sf_kernel::Shape;
use sf_naming::{RefKind, ShapeRef};
use sf_part::commands::PartShape;

use crate::commands::{
    Ref, assembly_id, base_dir, built, compute_asm, effect, find_occurrence, invalid, refuse_copy,
    settle, store,
};
use crate::frames::frame_from_shape;
use crate::library::read_document;
use crate::model::{Assembly, Attachment, Frame, PLANE, POINT};
use crate::placement::V3;
use crate::rebuild::{component_path, label_of};

const MODULE: &str = "assembly";

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// What a placed component is, when it is a standard part: its file, and what the catalogue made.
fn standard_of(
    session: &Session,
    doc: &str,
    asm: &Assembly,
    at: usize,
) -> Result<(PathBuf, Standard), CommandError> {
    let base = base_dir(session, doc)?;
    let o = &asm.occurrences[at];
    let not = || {
        CommandError::new(
            "not_standard",
            format!(
                "`{}` is not a standard part from the catalogue, so it has no sizes to change to.",
                o.name
            ),
        )
        .with_hint("Only bolts, screws, nuts, washers, pins and the other parts the catalogue made (catalog.make, the Catalogue window) can change size. Use assembly.replace_component for any other file.")
    };
    let path = component_path(o, &base).ok_or_else(|| {
        CommandError::new(
            "file_not_found",
            format!("The file of `{}` is not found.", o.name),
        )
    })?;
    let part = read_document(&path).map_err(|_| not())?;
    if part.kind != DocKind::Part {
        return Err(not());
    }
    let s = cat::identify(&part.model).ok_or_else(not)?;
    Ok((path, s))
}

fn sizes_text(kind: &str) -> String {
    cat::sizes_of(kind).join(", ")
}

fn lengths_text(l: &[f64]) -> String {
    l.iter()
        .map(|x| format!("{x}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The standard part asked for, checked against the tables, from what the component is now and
/// what is to change.
fn target(
    now: &Standard,
    kind: Option<&str>,
    size: Option<&str>,
    length: Option<f64>,
) -> Result<Standard, CommandError> {
    let kind = match kind {
        None => now.kind.clone(),
        Some(k) => {
            let Some((id, _, _)) = cat::kind_names(k) else {
                return Err(CommandError::new(
                    "unknown_kind",
                    format!("There is no standard part `{k}` in the catalogue."),
                )
                .with_hint(format!(
                    "Parts that can take its place: {}.",
                    cat::similar_kinds(&now.kind).join(", ")
                )));
            };
            if id != now.kind && !cat::similar_kinds(&now.kind).contains(&id) {
                let (_, name, standard) = cat::kind_names(id).unwrap_or(("", "", ""));
                let (_, was, _) = cat::kind_names(&now.kind).unwrap_or(("", "", ""));
                return Err(CommandError::new(
                    "not_similar",
                    format!(
                        "A {} ({standard}) cannot take the place of a {}.",
                        name.to_lowercase(),
                        was.to_lowercase()
                    ),
                )
                .with_hint(format!(
                    "Parts that can take its place: {}.",
                    cat::similar_kinds(&now.kind).join(", ")
                )));
            }
            id.to_owned()
        }
    };
    let sizes = cat::sizes_of(&kind);
    let size = match size {
        None => now.size.clone(),
        Some(want) => sizes
            .iter()
            .find(|s| s.to_lowercase().replace(' ', "") == want.to_lowercase().replace(' ', ""))
            .cloned()
            .ok_or_else(|| {
                let (_, _, standard) = cat::kind_names(&kind).unwrap_or(("", "", ""));
                CommandError::new("unknown_size", format!("{standard} has no size `{want}`."))
                    .with_hint(format!("The sizes are: {}.", sizes_text(&kind)))
            })?,
    };
    if !sizes.contains(&size) {
        let (_, _, standard) = cat::kind_names(&kind).unwrap_or(("", "", ""));
        return Err(CommandError::new(
            "unknown_size",
            format!("{standard} is not made in {size}."),
        )
        .with_hint(format!(
            "Give `size` too; the sizes are: {}.",
            sizes_text(&kind)
        )));
    }
    let length = if !cat::has_length(&kind) {
        if length.is_some() {
            return Err(invalid(
                "This part has no length: leave `length` out for nuts, washers, bearings, rings and O-rings.",
            ));
        }
        None
    } else if let Some(l) = length {
        let series = cat::lengths_of(&kind, &size);
        let fits = if cat::free_length(&kind) {
            l.is_finite() && l > 0.0
        } else {
            series.iter().any(|x| (x - l).abs() < 1e-9)
        };
        if !fits {
            let (_, _, standard) = cat::kind_names(&kind).unwrap_or(("", "", ""));
            return Err(CommandError::new(
                "unknown_length",
                format!("{standard} {size} is not made {l} long."),
            )
            .with_hint(format!("The lengths are: {}.", lengths_text(&series))));
        }
        Some(l)
    } else {
        // the length it has, or the nearest the new size is made in
        cat::nearest_length(&kind, &size, now.length)
    };
    Ok(Standard {
        kind,
        size,
        length,
        thread: now.thread.clone(),
    })
}

/// Where the file of the new standard part goes: beside the old one; while a dialog only shows
/// what it would do, in a folder of its own among the temporary files, so a size tried and not
/// taken leaves nothing behind.
pub(crate) fn file_for(
    session: &mut Session,
    assembly: &str,
    beside: &Path,
    want: &Standard,
) -> Result<PathBuf, CommandError> {
    let name = cat::file_name(&want.kind, &want.size, want.length, &want.thread)
        .ok_or_else(|| invalid("That kind is not in the catalogue."))?;
    let folder = if session.previewing() {
        let dir = std::env::temp_dir().join(format!(
            "norseparacad-standard-preview-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).map_err(|e| {
            CommandError::new("save_failed", format!("No folder for the preview: {e}"))
        })?;
        dir
    } else {
        beside.parent().map(Path::to_path_buf).unwrap_or_default()
    };
    let path = folder.join(&name);
    if !session.previewing() {
        // written only where the project allows
        session.resolve_path(&path.to_string_lossy(), true)?;
    }
    if path.exists() {
        let same = read_document(&path)
            .ok()
            .and_then(|d| cat::identify(&d.model))
            .is_some_and(|s| {
                s.kind == want.kind
                    && s.size == want.size
                    && s.length
                        .zip(want.length)
                        .is_none_or(|(a, b)| (a - b).abs() < 1e-9)
            });
        if same {
            return Ok(path);
        }
        return Err(CommandError::new(
            "name_taken",
            format!(
                "{} is there already and is not that standard part, so it is not written over.",
                path.display()
            ),
        )
        .with_hint("Move or rename that file, then try again."));
    }
    let Some(reg) = session.registry() else {
        return Err(CommandError::new(
            "no_registry",
            "Changing the size makes the new part with the catalogue, and this session has no command registry attached.",
        ));
    };
    let mut args = json!({"kind": want.kind, "size": want.size, "thread": want.thread});
    if let Some(l) = want.length {
        args["length"] = json!(l);
    }
    let made = reg.run(session, "catalog.make", args)?;
    let id = made.value["doc"].as_str().unwrap_or_default().to_owned();
    let doc = session.entry(Some(&id))?.1.doc.clone();
    session.close_document(&id);
    session.set_active(assembly)?;
    sf_io::sforge::write(&path, &doc).map_err(|e| {
        CommandError::new(
            "save_failed",
            format!("{} could not be written: {e}", path.display()),
        )
    })?;
    Ok(path)
}

// ------------------------------------------------------------------ the pieces again

/// Every face (or edge) of a body with its frame and its centre.
fn pieces(shape: &Shape, edge: bool) -> Vec<(usize, Shape, Frame, V3)> {
    let Ok(part) = PartShape::from_shape(shape.clone()) else {
        return Vec::new();
    };
    let pool = if edge { part.edge_pool } else { part.face_pool };
    pool.into_iter()
        .enumerate()
        .filter_map(|(i, s)| {
            let f = frame_from_shape(&s)?;
            let c = s.centre().ok()?;
            Some((i, s, f, c))
        })
        .collect()
}

/// Whether a flat face across the axis of the part (a side of a hexagon) faces out, away from
/// the axis, rather than in (a side of a socket). A face square to the axis is neither.
fn outward(f: &Frame) -> Option<bool> {
    if f.kind != PLANE || f.direction[2].abs() > 0.9 {
        return None;
    }
    Some(f.origin[0] * f.direction[0] + f.origin[1] * f.direction[1] >= 0.0)
}

/// Whether two frames are the same sort of piece facing the same way.
fn alike(a: &Frame, b: &Frame) -> bool {
    if a.kind != b.kind {
        return false;
    }
    if a.kind == POINT {
        return true;
    }
    let d = dot(a.direction, b.direction);
    if a.kind == PLANE {
        d > 0.99 && outward(a) == outward(b)
    } else {
        d.abs() > 0.99
    }
}

/// The candidates of the sort of `like`, in order along the axis of the part (z) and then by
/// radius: the key a piece is ranked by.
fn ranked<'a>(
    all: &'a [(usize, Shape, Frame, V3)],
    like: &Frame,
) -> Vec<&'a (usize, Shape, Frame, V3)> {
    let mut out: Vec<_> = all.iter().filter(|p| alike(&p.2, like)).collect();
    out.sort_by(|a, b| {
        a.3[2]
            .total_cmp(&b.3[2])
            .then(a.2.radius.total_cmp(&b.2.radius))
            .then(a.3[0].total_cmp(&b.3[0]))
            .then(a.3[1].total_cmp(&b.3[1]))
    });
    out
}

fn share(z: f64, lo: f64, hi: f64) -> f64 {
    if hi - lo < 1e-9 {
        0.5
    } else {
        (z - lo) / (hi - lo)
    }
}

/// The attachment found again on the new body, or why it cannot be.
fn remap(att: &Attachment, old: &Shape, new: &Shape, who: &str) -> Result<Attachment, String> {
    // a plane, axis or point of the component is not on its body: it is found by name
    if crate::datum::name_of(att).is_some() {
        return Ok(att.clone());
    }
    let edge = att.kind == "edge";
    let before = pieces(old, edge);
    let after = pieces(new, edge);
    // the piece it holds on the old body
    let mut r = att.reference.clone();
    let found = r.as_mut().and_then(|r| r.resolve(old).ok().flatten());
    let mine = found
        .as_ref()
        .and_then(|f| before.iter().find(|p| p.1.same_as(f)))
        .or_else(|| {
            before.iter().find(|p| {
                alike(&p.2, &att.frame)
                    && (0..3).all(|k| (p.2.origin[k] - att.frame.origin[k]).abs() < 1e-6)
            })
        })
        .ok_or_else(|| format!("the {} it holds on {who} is not found", att.kind))?;
    let old_rank = ranked(&before, &mine.2);
    let new_rank = ranked(&after, &mine.2);
    let what = match mine.2.kind.as_str() {
        PLANE => "flat face",
        "axis" => "round face",
        "circle" => "circular edge",
        _ => "piece",
    };
    if new_rank.is_empty() {
        return Err(format!(
            "the new part has no {what} like the one of {who} it holds (facing the same way)"
        ));
    }
    let k = old_rank
        .iter()
        .position(|p| p.0 == mine.0)
        .ok_or_else(|| "the piece it holds is not ranked".to_owned())?;
    let chosen = if old_rank.len() == new_rank.len() {
        new_rank[k]
    } else {
        // another kind: the piece at the nearest place along the part
        let span = |list: &[&(usize, Shape, Frame, V3)]| {
            let lo = list.iter().map(|p| p.3[2]).fold(f64::INFINITY, f64::min);
            let hi = list
                .iter()
                .map(|p| p.3[2])
                .fold(f64::NEG_INFINITY, f64::max);
            (lo, hi)
        };
        let (lo, hi) = span(&old_rank);
        let at = share(mine.3[2], lo, hi);
        let (nlo, nhi) = span(&new_rank);
        new_rank
            .iter()
            .min_by(|a, b| {
                (share(a.3[2], nlo, nhi) - at)
                    .abs()
                    .total_cmp(&(share(b.3[2], nlo, nhi) - at).abs())
            })
            .copied()
            .ok_or_else(|| format!("the new part has no {what} like it"))?
    };
    let reference = ShapeRef::capture(
        &chosen.1,
        if edge { RefKind::Edge } else { RefKind::Face },
        chosen.0,
        None,
    )
    .map_err(|e| e.to_string())?;
    Ok(Attachment {
        occurrence: att.occurrence,
        kind: att.kind.clone(),
        reference: Some(reference),
        frame: chosen.2.clone(),
        extra: att.extra.clone(),
    })
}

// ------------------------------------------------------------------ the commands

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ResizeInput {
    doc: Option<String>,
    /// The placed standard part, by id or name.
    component: Ref,
    /// The new size, as the tables write it (`M8`, `6204`, `8x7`). The size it has when left out.
    size: Option<String>,
    /// For a bolt, screw, pin or key: the new length, one its size is made in. The length it has
    /// (or the nearest the new size is made in) when left out.
    length: Option<f64>,
    /// Put a similar standard part in its place: a kind of the same family (a bolt or a screw for
    /// a bolt, a nut for a nut), by id or standard (`iso4762`). The kind it is when left out.
    kind: Option<String>,
}

fn resize(session: &mut Session, i: ResizeInput) -> CommandResult {
    if i.size.is_none() && i.length.is_none() && i.kind.is_none() {
        return Err(invalid(
            "Give `size`, `length` or `kind`: what is to change.",
        ));
    }
    let doc = assembly_id(session, i.doc.as_deref())?;
    let (_, now) = built(session, Some(&doc))?;
    let mut asm = now.assembly.clone();
    let at = find_occurrence(&asm, &i.component)?;
    let id = asm.occurrences[at].id;
    refuse_copy(&asm, id, "change size on its own")?;
    let (old_file, was) = standard_of(session, &doc, &asm, at)?;
    let want = target(&was, i.kind.as_deref(), i.size.as_deref(), i.length)?;
    let title = |s: &Standard| cat::file_title(&s.kind, &s.size, s.length).unwrap_or_default();
    let name = asm.occurrences[at].name.clone();
    if want.kind == was.kind
        && want.size == was.size
        && want
            .length
            .zip(was.length)
            .is_none_or(|(a, b)| (a - b).abs() < 1e-9)
    {
        return Err(CommandError::new(
            "same_size",
            format!("`{name}` is {} already.", title(&was)),
        )
        .with_hint(format!("Pick another size: {}.", sizes_text(&want.kind))));
    }
    let Some(old_shape) = now.rebuild.state(id).and_then(|s| s.shape.clone()) else {
        return Err(CommandError::new(
            "no_body",
            format!("`{name}` has no body to change."),
        ));
    };
    let file = file_for(session, &doc, &old_file, &want)?;

    // the component and the copies of its patterns get the new file
    let base = base_dir(session, &doc)?;
    let mut which = vec![id];
    for p in asm.patterns.iter().filter(|p| p.source == id) {
        which.extend(p.copies.iter().copied());
    }
    let stem = file
        .file_stem()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let old_label = asm.occurrences[at].reference.label.clone();
    let mut renamed = Vec::new();
    for k in 0..asm.occurrences.len() {
        if !which.contains(&asm.occurrences[k].id) {
            continue;
        }
        let o = &mut asm.occurrences[k];
        o.reference.path = sf_io::paths::relative_path(&file, &base);
        o.reference.name = file
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        o.reference.label = stem.clone();
    }
    // a name the catalogue gave follows the new part: `ISO 4017 M6x30:1` becomes `... M8x30:1`
    for k in 0..asm.occurrences.len() {
        let o = &asm.occurrences[k];
        if !which.contains(&o.id) || old_label.is_empty() {
            continue;
        }
        if o.name.starts_with(&format!("{old_label}:")) {
            let fresh = asm.unique_name(&stem);
            renamed.push(json!({"from": o.name, "to": fresh}));
            asm.occurrences[k].name = fresh;
        }
    }

    // the new body, to find the pieces the constraints held on
    let tried = compute_asm(session, &doc, asm.clone())?;
    let Some(new_shape) = tried.rebuild.state(id).and_then(|s| s.shape.clone()) else {
        let why = tried
            .rebuild
            .state(id)
            .map_or_else(String::new, |s| s.error.clone());
        return Err(CommandError::new(
            "no_body",
            format!("The new part {} has no body: {why}", title(&want)),
        ));
    };
    let who = label_of(&asm.occurrences[at]);
    let mut kept = Vec::new();
    for c in asm.constraints.iter_mut().filter(|c| c.uses(id)) {
        for side in [&mut c.a, &mut c.b] {
            if side.occurrence != id {
                continue;
            }
            match remap(side, &old_shape, &new_shape, &who) {
                Ok(new) => *side = new,
                Err(why) if c.suppressed => {
                    let _ = why;
                }
                Err(why) => {
                    return Err(CommandError::new(
                        "constraint_does_not_fit",
                        format!(
                            "{} cannot take the place of {}: constraint `{}` would not fit, {why}. Nothing was changed.",
                            title(&want),
                            title(&was),
                            c.name
                        ),
                    )
                    .with_hint(
                        "Suppress or delete that constraint first (assembly.set_constraint), or pick another size or kind.",
                    ));
                }
            }
        }
        if !c.suppressed {
            kept.push(c.name.clone());
        }
    }
    // and they must all be met again
    let check = compute_asm(session, &doc, asm.clone())?;
    let mut unmet: Vec<(String, String)> = Vec::new();
    for c in asm
        .constraints
        .iter()
        .filter(|c| c.uses(id) && !c.suppressed)
    {
        let why = check
            .rebuild
            .constraint_errors
            .get(&c.id)
            .cloned()
            .or_else(|| {
                check
                    .rebuild
                    .report
                    .stale
                    .contains(&c.name)
                    .then(|| "the piece it holds is not found on the new part".to_owned())
            });
        if let Some(why) = why {
            unmet.push((c.name.clone(), why));
        }
    }
    if !unmet.is_empty() {
        let said: Vec<String> = unmet
            .iter()
            .map(|(n, why)| format!("`{n}` {why}"))
            .collect();
        return Err(CommandError::new(
            "constraint_does_not_fit",
            format!(
                "{} cannot take the place of {}: {} {}. Nothing was changed.",
                title(&want),
                title(&was),
                if unmet.len() == 1 {
                    "constraint"
                } else {
                    "constraints"
                },
                said.join("; ")
            ),
        )
        .with_hint(
            "Change or suppress one of those constraints first, or pick another size or kind.",
        ));
    }
    store(session, &doc, &asm)?;
    let b = settle(session, &doc)?;
    let now_name = b
        .assembly
        .occurrence(id)
        .map_or_else(String::new, |o| o.name.clone());
    Ok(effect(
        &b,
        json!({
            "component": now_name, "from": title(&was), "to": title(&want),
            "kind": want.kind, "size": want.size, "length": want.length,
            "file": b.assembly.occurrence(id).map(|o| o.reference.path.clone()),
            "constraints_kept": kept, "renamed": renamed,
            "copies": which.len() - 1,
        }),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SizesInput {
    doc: Option<String>,
    /// The placed standard part, by id or name.
    component: Ref,
    /// List the sizes of this similar kind instead of the part's own kind.
    kind: Option<String>,
}

/// What a standard part is, and what it can be changed to.
fn sizes(session: &mut Session, i: SizesInput) -> CommandResult {
    let doc = assembly_id(session, i.doc.as_deref())?;
    let asm = crate::commands::load(session, &doc)?;
    let at = find_occurrence(&asm, &i.component)?;
    let (_, s) = standard_of(session, &doc, &asm, at)?;
    let kind = match &i.kind {
        Some(k) => target(
            &s,
            Some(k),
            Some(&cat::sizes_of(k).first().cloned().unwrap_or_default()),
            None,
        )
        .map(|t| t.kind)?,
        None => s.kind.clone(),
    };
    let names = |k: &str| cat::kind_names(k).unwrap_or(("", "", ""));
    let (_, name, standard) = names(&kind);
    let sizes = cat::sizes_of(&kind);
    let lengths: serde_json::Map<String, Value> = sizes
        .iter()
        .map(|z| (z.clone(), json!(cat::lengths_of(&kind, z))))
        .collect();
    let similar: Vec<Value> = cat::similar_kinds(&s.kind)
        .into_iter()
        .map(|k| {
            let (id, n, st) = names(k);
            json!({"kind": id, "name": n, "standard": st, "sizes": cat::sizes_of(k)})
        })
        .collect();
    Ok(Output::new(json!({
        "component": asm.occurrences[at].name,
        "kind": s.kind, "size": s.size, "length": s.length, "thread": s.thread,
        "title": cat::file_title(&s.kind, &s.size, s.length),
        "listed_kind": kind, "name": name, "standard": standard,
        "sizes": sizes, "lengths": lengths, "has_length": cat::has_length(&kind),
        "similar": similar,
    })))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "assembly.standard_sizes", CommandKind::Read,
        "What a placed standard part (made by the catalogue) is: its kind, size, length and thread, the sizes its kind is made in (with the lengths of each), and the similar kinds that can take its place (bolts and screws for a bolt, nuts for a nut). Give `kind` to list the sizes of one of those. Use it to choose a value for assembly.resize_standard.",
        sizes);
    r.add(MODULE, "assembly.resize_standard", CommandKind::Write,
        "Change a placed standard part to another size (and length), or put a similar standard part in its place with `kind`, keeping its constraints: each face or edge a constraint holds is found again on the new part (the same sort of piece, facing the same way, in the same place along the part) and the assembly is solved again. Refused, with nothing changed, when a constraint would not fit. The new part is made by the catalogue and saved beside the old one. The copies of a pattern follow. Example: {\"component\": \"ISO 4017 M6x30:1\", \"size\": \"M8\"}",
        resize);
    r.mark_writes_files("assembly.resize_standard");
}
