//! What is written on a view and follows the model: dimensions anchored to the model's corners,
//! balloons that read their number from the parts list, and the parts list itself.

use std::path::Path;

use sf_assembly::variants::{read_variant, variant_key, variant_of};
use sf_assembly::{Assembly, DEFAULT_COLUMNS, Row, key_for, placed, property, rows_for};
use sf_core::model::{DocKind, Document};
use sf_kernel::Shape;
use sf_naming::{RefKind, ShapeRef};

use crate::generate::{Generator, Loaded, Models, State, resolved_orientation};
use crate::hlr::{V3, camera, to_paper};
use crate::model::{BALLOON, Drawing, Sheet, View};

/// Every model vertex, where it lands on this view's paper (scaled), with the index it had in
/// the model, because that index plus a fingerprint is what makes a reference that survives a
/// rebuild.
pub fn projected_vertices(
    shape: &Shape,
    direction: V3,
    up: V3,
    centre: (f64, f64),
    scale: f64,
) -> Vec<((f64, f64), usize)> {
    let frame = camera(direction, up);
    let Ok(vertices) = shape.vertices() else {
        return vec![];
    };
    vertices
        .iter()
        .enumerate()
        .filter_map(|(i, v)| {
            let c = v.centre().ok()?;
            let (x, y) = to_paper(c, &frame, centre);
            Some(((x * scale, y * scale), i))
        })
        .collect()
}

/// Which vertices (by index) are only the place where a line runs on into an arc, or an arc into
/// the next, without a change of direction: the end of a round at a corner. Such a point is not a
/// corner of the part; a dimension that meant the corner would be measured to a point the round
/// only starts at, short by as much as the round's radius.
fn smooth_vertices(shape: &Shape, direction: V3, up: V3) -> Vec<bool> {
    use sf_kernel::EdgeKind;
    let frame = camera(direction, up);
    let key = |p: V3| -> [i64; 3] { p.map(|c| (c * 1e5).round() as i64) };
    let sub = |a: V3, b: V3| -> V3 { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] };
    let dot = |a: V3, b: V3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    // a direction in space as it lies on the paper (an edge along the line of sight has none)
    let flat = |v: V3| -> Option<[f64; 2]> {
        let (x, y) = (dot(v, frame.x), dot(v, frame.y));
        let n = x.hypot(y);
        (n > 1e-6).then(|| [x / n, y / n])
    };
    // the directions the edges leave each end point in on the paper
    let mut leaving: std::collections::HashMap<[i64; 3], Vec<Option<[f64; 2]>>> =
        std::collections::HashMap::new();
    for edge in shape.edges().unwrap_or_default() {
        let Ok(g) = edge.edge_geometry() else {
            continue;
        };
        let (from, to) = (g.first, g.last);
        // the way the edge runs at each end, exactly for a line and a circle
        let (at_first, at_last): (Option<V3>, Option<V3>) = match g.kind {
            EdgeKind::Line => {
                let d = sub(to, from);
                (Some(d), Some(d))
            }
            EdgeKind::Circle => {
                let turn = |p: V3| -> V3 {
                    let r = sub(p, g.centre);
                    [
                        g.axis[1] * r[2] - g.axis[2] * r[1],
                        g.axis[2] * r[0] - g.axis[0] * r[2],
                        g.axis[0] * r[1] - g.axis[1] * r[0],
                    ]
                };
                // (which way round the circle the edge runs is read off its first sample)
                let sign = match (g.samples.first(), g.samples.get(1)) {
                    (Some(a), Some(b)) if dot(sub(*b, *a), turn(from)) < 0.0 => -1.0,
                    _ => 1.0,
                };
                (
                    Some(turn(from).map(|c| c * sign)),
                    Some(turn(to).map(|c| c * sign)),
                )
            }
            EdgeKind::Other => (None, None),
        };
        let first = at_first.and_then(flat);
        let last = at_last.and_then(flat).map(|t| [-t[0], -t[1]]);
        // (an edge that is only a point on the paper takes no part in the junction)
        if g.kind != EdgeKind::Other && first.is_none() && last.is_none() {
            continue;
        }
        // (a closed edge, whose two ends are one vertex, is not a corner between two edges)
        if key(from) == key(to) {
            leaving.entry(key(from)).or_default().push(None);
            continue;
        }
        leaving.entry(key(from)).or_default().push(first);
        leaving.entry(key(to)).or_default().push(last);
    }
    let Ok(vertices) = shape.vertices() else {
        return vec![];
    };
    vertices
        .iter()
        .map(|v| {
            let Ok(c) = v.centre() else {
                return false;
            };
            match leaving.get(&key(c)).map(Vec::as_slice) {
                Some([Some(a), Some(b)]) => a[0] * b[0] + a[1] * b[1] < -0.9995,
                _ => false,
            }
        })
        .collect()
}

/// The model vertex nearest a point on the paper, and a reference to it. When nothing is near
/// enough the point stays where it was, without a reference: an unanchored dimension is still a
/// perfectly good dimension, it just will not follow the model.
pub fn snap(
    shape: &Shape,
    direction: V3,
    up: V3,
    point: (f64, f64),
    centre: (f64, f64),
    scale: f64,
    tolerance: f64,
) -> ([f64; 2], Option<ShapeRef>) {
    let mut best: Option<((f64, f64), usize)> = None;
    let mut best_distance = tolerance;
    let smooth = smooth_vertices(shape, direction, up);
    for (where_, index) in projected_vertices(shape, direction, up, centre, scale) {
        // (where a round starts is no corner to measure to)
        if smooth.get(index).copied().unwrap_or(false) {
            continue;
        }
        let d = (where_.0 - point.0).hypot(where_.1 - point.1);
        if d < best_distance {
            best = Some((where_, index));
            best_distance = d;
        }
    }
    let Some((at, index)) = best else {
        return ([point.0, point.1], None);
    };
    let reference = shape
        .vertices()
        .ok()
        .and_then(|pool| pool.get(index).cloned())
        .and_then(|v| ShapeRef::capture(&v, RefKind::Vertex, index, Some(shape)).ok());
    ([at.0, at.1], reference)
}

/// Where a component of a view's assembly sits on the paper: its file, its middle (a fallback)
/// and its own corners.
#[derive(Debug, Clone, PartialEq)]
pub struct BalloonTarget {
    pub path: String,
    /// The variant of the file it is placed as, when it is placed as one.
    pub variant: Option<String>,
    pub middle: (f64, f64),
    pub corners: Vec<(f64, f64)>,
}

impl BalloonTarget {
    /// What a balloon pointing at it keeps, which is what its row in the parts list is found by.
    pub fn component(&self) -> String {
        variant_key(&key_for(Path::new(&self.path)), self.variant.as_deref())
    }
}

/// The spot on a component a balloon at `seat` should point at: one of the component's own
/// corners, whichever is closest to where the bubble is going, so the arrow lands on the edge
/// facing the balloon rather than reaching through the middle of the assembly.
pub fn nearest_corner(target: &BalloonTarget, seat: (f64, f64)) -> (f64, f64) {
    target
        .corners
        .iter()
        .copied()
        .min_by(|a, b| {
            let (da, db) = (
                (a.0 - seat.0).hypot(a.1 - seat.1),
                (b.0 - seat.0).hypot(b.1 - seat.1),
            );
            da.total_cmp(&db)
        })
        .unwrap_or(target.middle)
}

/// The parts list for a document, as rows in item order. An assembly is counted occurrence by
/// occurrence; a part is one row of itself, because a drawing of a single part with a list on it
/// is a perfectly ordinary thing.
pub fn rows_for_document(
    document: &Document,
    path: &Path,
    folder: &Path,
    recurse: bool,
) -> Vec<Row> {
    if document.kind == DocKind::Assembly {
        return rows_for(&Assembly::from_model(&document.model), folder, recurse);
    }
    let shown = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let name = shown
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "Part1".to_owned());
    vec![Row {
        item: 1,
        quantity: 1,
        part_number: property(Some(&document.model), "part_number", &name),
        description: property(Some(&document.model), "description", ""),
        material: property(Some(&document.model), "material", ""),
        key: key_for(&shown),
        path: shown.display().to_string(),
        ..Row::default()
    }]
}

impl Generator {
    /// Read the assembly again, so a parts list is never out of date. The rows kept in the file
    /// are the last thing seen, not truth: a drawing opened away from its models keeps the old
    /// ones, which is the whole reason they are written out.
    pub(crate) fn recount(
        &mut self,
        doc: &mut Drawing,
        sid: i64,
        state: &mut State,
        models: &Models,
        base: &Path,
    ) {
        let lists = doc.sheet(sid).map_or(0, |s| s.parts_lists.len());
        for n in 0..lists {
            let sheet = doc.sheet(sid).expect("listed");
            let table = &sheet.parts_lists[n];
            let id = table.id;
            let Some(view) = sheet.view(table.view).or_else(|| sheet.base_view()) else {
                state.lists.insert(id, "it has no view to list".into());
                continue;
            };
            let origin = doc.view_model(sheet, view).cloned();
            let has_rows = !table.rows.is_empty();
            let recurse = table.recurse;
            let entry = origin.as_ref().and_then(|o| models.get(&o.id));
            // nothing was reloaded this pass and the table has never been filled, so go and get
            // the model just for it
            let loaded: Option<Loaded> = if entry.is_none() && !has_rows {
                self.load_for(origin.as_ref(), base)
            } else {
                None
            };
            let entry = entry.or(loaded.as_ref());
            let Some(document) = entry.and_then(|e| e.document.as_ref().map(|d| (d, &e.path)))
            else {
                if !has_rows {
                    state.lists.insert(id, "its model is not loaded".into());
                }
                continue;
            };
            let absolute = std::path::absolute(document.1).unwrap_or_else(|_| document.1.clone());
            let folder = absolute.parent().map(Path::to_path_buf).unwrap_or_default();
            let mut rows = rows_for_document(document.0, document.1, &folder, recurse);
            let table = &doc.sheet(sid).expect("listed").parts_lists[n];
            if table.columns.iter().any(|c| c == "mass") {
                // (worked out only when the list shows it: it builds the parts)
                for row in rows.iter_mut().filter(|r| r.mass.is_empty()) {
                    let variant = row
                        .variant
                        .as_deref()
                        .or_else(|| origin.as_ref().and_then(View::variant));
                    let grams = sf_assembly::mass::file_mass(
                        &mut self.library,
                        Path::new(&row.path),
                        variant,
                        None,
                        1,
                    );
                    let mut bare = std::collections::BTreeSet::new();
                    sf_assembly::massprops::without_material(
                        Path::new(&row.path),
                        variant,
                        1,
                        &mut bare,
                    );
                    row.mass = match grams {
                        Some(_) if !bare.is_empty() => "no material".to_owned(),
                        Some(g) => format!("{g:.1} g"),
                        None => "unknown".to_owned(),
                    };
                }
            }
            state.lists.shift_remove(&id);
            let sheet = doc.sheets.iter_mut().find(|s| s.id == sid).expect("listed");
            sheet.parts_lists[n].rows = rows;
        }

        // Write each balloon's number onto the balloon: the sheet asks the parts list every
        // time it is painted, but anything holding only the annotation cannot.
        let count = doc.sheet(sid).map_or(0, |s| s.annotations.len());
        for n in 0..count {
            let sheet = doc.sheet(sid).expect("listed");
            let note = &sheet.annotations[n];
            if note.kind != BALLOON || note.component.is_empty() {
                continue;
            }
            let found = balloon_row(sheet, &note.component).unwrap_or(note.item);
            let sheet = doc.sheets.iter_mut().find(|s| s.id == sid).expect("listed");
            let note = &mut sheet.annotations[n];
            note.sick = found == 0;
            note.item = found;
        }
    }

    fn load_for(&mut self, origin: Option<&View>, base: &Path) -> Option<Loaded> {
        let origin = origin.filter(|o| !o.reference.path.is_empty())?;
        if base.as_os_str().is_empty() {
            return None;
        }
        let path = origin.reference.resolve(base).filter(|p| p.exists())?;
        let variant = origin.variant();
        let shape = self
            .library
            .shape_posed(&path, 0, &serde_json::Map::new(), variant)
            .map_err(|e| e.0);
        let document = read_variant(&path, variant).ok();
        Some(Loaded {
            shape,
            document,
            path,
        })
    }

    /// The body a view is drawn from (flat or pulled apart when the view is), for snapping and
    /// measuring.
    pub fn model_of(
        &mut self,
        doc: &Drawing,
        sheet: &Sheet,
        view: &View,
        base: &Path,
    ) -> Option<Shape> {
        let origin = doc.view_model(sheet, view)?;
        self.drawn_model(origin, base)?.shape.ok().flatten()
    }

    /// Where each component of a view's assembly sits on the paper: one target per placed
    /// component (once per file), each with its own corners projected onto the paper.
    pub fn balloon_targets(
        &mut self,
        doc: &Drawing,
        sheet: &Sheet,
        view: &View,
        state: &State,
        base: &Path,
    ) -> Vec<BalloonTarget> {
        let Some(origin) = doc.view_model(sheet, view) else {
            return vec![];
        };
        if origin.reference.path.is_empty() || base.as_os_str().is_empty() {
            return vec![];
        }
        let Some(path) = origin.reference.resolve(base).filter(|p| p.exists()) else {
            return vec![];
        };
        let Ok(document) = read_variant(&path, origin.variant()) else {
            return vec![];
        };
        if document.kind != DocKind::Assembly {
            return vec![];
        }
        let scale = doc.view_scale(sheet, view);
        let middle = state
            .get(&view.id)
            .and_then(|s| s.projection.as_ref())
            .map_or((0.0, 0.0), |p| p.centre);
        let (dir, up) = resolved_orientation(doc, sheet, view);
        let frame = camera(dir, up);
        // an exploded view: each component is where the exploded view puts it
        if let Some((name, t)) = origin.fx().exploded {
            let Ok(parts) =
                crate::fx::exploded_parts(&mut self.library, &path, origin.variant(), &name, t)
            else {
                return vec![];
            };
            let mut out: Vec<BalloonTarget> = Vec::new();
            let mut seen: Vec<String> = Vec::new();
            for part in &parts {
                let key = variant_key(
                    &part.file.as_deref().map(key_for).unwrap_or_default(),
                    part.variant.as_deref(),
                );
                if seen.contains(&key) {
                    continue;
                }
                seen.push(key);
                let Ok(c) = part.shape.centre() else { continue };
                let (x, y) = to_paper(c, &frame, middle);
                let corners = part
                    .shape
                    .vertices()
                    .map(|vs| {
                        vs.iter()
                            .filter_map(|v| v.centre().ok())
                            .map(|vc| {
                                let (vx, vy) = to_paper(vc, &frame, middle);
                                (vx * scale, vy * scale)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                out.push(BalloonTarget {
                    path: part
                        .file
                        .as_ref()
                        .map_or_else(String::new, |f| f.display().to_string()),
                    variant: part.variant.clone(),
                    middle: (x * scale, y * scale),
                    corners,
                });
            }
            return out;
        }
        let mut asm = Assembly::from_model(&document.model);
        let scope = sf_assembly::scope_of(&document.model);
        let inner = std::path::absolute(&path)
            .ok()
            .and_then(|a| a.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        let built = sf_assembly::rebuild(&mut asm, &scope, &inner, &mut self.library, 0);

        let mut out: Vec<BalloonTarget> = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        for o in &asm.occurrences {
            if o.suppressed || !o.visible {
                continue;
            }
            let Some(body) = built.state(o.id).and_then(|s| s.shape.as_ref()) else {
                continue;
            };
            let Ok(at) = placed(body, &o.placement) else {
                continue;
            };
            let file = o.reference.resolve(&inner);
            let variant = variant_of(o);
            let key = variant_key(
                &file.as_deref().map(key_for).unwrap_or_default(),
                variant.as_deref(),
            );
            if seen.contains(&key) {
                continue; // one balloon per part (and variant), not per instance
            }
            seen.push(key);
            let Ok(c) = at.centre() else { continue };
            let (x, y) = to_paper(c, &frame, middle);
            let corners = at
                .vertices()
                .map(|vs| {
                    vs.iter()
                        .filter_map(|v| v.centre().ok())
                        .map(|vc| {
                            let (vx, vy) = to_paper(vc, &frame, middle);
                            (vx * scale, vy * scale)
                        })
                        .collect()
                })
                .unwrap_or_default();
            out.push(BalloonTarget {
                path: file.map_or_else(|| o.reference.path.clone(), |f| f.display().to_string()),
                variant,
                middle: (x * scale, y * scale),
                corners,
            });
        }
        out
    }
}

/// The item number of the row that counts a file, as the parts list on the sheet gives it.
fn balloon_row(sheet: &Sheet, key: &str) -> Option<i64> {
    for table in &sheet.parts_lists {
        if let Some(row) = row_for_key(&table.rows, key) {
            return Some(row.item);
        }
    }
    None
}

/// Which row a balloon pointing at this file belongs to: by key, by path, or (for a drawing that
/// has moved folders) by file name.
pub fn row_for_key<'a>(rows: &'a [Row], key: &str) -> Option<&'a Row> {
    if key.is_empty() {
        return None;
    }
    let wanted = if Path::new(key).is_absolute() {
        key_for(Path::new(key))
    } else {
        key.to_owned()
    };
    // the key first: the variants of one file have the same path
    if let Some(r) = rows
        .iter()
        .find(|r| r.key == wanted || r.key == key)
        .or_else(|| rows.iter().find(|r| r.path == key))
    {
        return Some(r);
    }
    let name = Path::new(key)
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    rows.iter().find(|r| {
        Path::new(&variant_key(&r.path, r.variant.as_deref()))
            .file_name()
            .is_some_and(|n| n.to_string_lossy().to_lowercase() == name)
    })
}

/// The columns a parts list shows when it is not told.
pub fn default_columns() -> Vec<String> {
    DEFAULT_COLUMNS.iter().map(|c| (*c).to_owned()).collect()
}
