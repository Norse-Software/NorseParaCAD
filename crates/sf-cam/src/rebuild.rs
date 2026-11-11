//! Laying the parts out, and rebuilding the sheet: read each part again, find again the face
//! that lies on the sheet, flatten it, and make the toolpath.
//!
//! Each step degrades rather than fails: a part that is missing or cannot be cut marks itself
//! and the rest still builds.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use sf_assembly::{ComponentError, Library};
use sf_kernel::Shape;
use sf_naming::{RefKind, ShapeRef};

use crate::model::{Cam, PlacedPart};
use crate::sheet::{
    Profile, detect_cut_face, flatten, opposite_face, placed_bbox, plane_of, thickness_between,
};
use crate::toolpath::{Job, ToolpathReport, generate};

/// A gap of this many tool diameters between parts, so the cutter never runs through one on its
/// way round another.
pub const GAP_DIAMETERS: f64 = 1.5;

#[derive(Debug, Clone, Default)]
pub struct CamReport {
    pub ok: bool,
    pub placed: usize,
    pub missing: Vec<String>,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub toolpath: ToolpathReport,
}

impl CamReport {
    pub fn message(&self) -> String {
        if let Some(first) = self.missing.first() {
            return format!("{} part(s) missing - {first}", self.missing.len());
        }
        if let Some(first) = self.errors.first() {
            return format!("{} problem(s) - {first}", self.errors.len());
        }
        if let Some(first) = self.warnings.first() {
            return first.clone();
        }
        if self.placed == 0 {
            return "Empty sheet - add a part to lay out".to_owned();
        }
        format!("{} part(s), {}", self.placed, self.toolpath.message())
    }
}

/// What a rebuild found out about one part.
#[derive(Debug, Clone, Default)]
pub struct PartState {
    pub id: i64,
    pub error: String,
    /// The part's body, in its own coordinates.
    pub shape: Option<Shape>,
    /// The face lying on the sheet.
    pub face: Option<Shape>,
    pub profile: Option<Profile>,
    pub cut_warning: String,
    pub cut_error: String,
}

pub struct Rebuild {
    pub report: CamReport,
    pub parts: Vec<PartState>,
}

impl Rebuild {
    pub fn state(&self, id: i64) -> Option<&PartState> {
        self.parts.iter().find(|p| p.id == id)
    }
}

/// The file of a part: where its reference points from `base`, or (for a sheet that has never
/// been saved, whose references are absolute) as it stands.
pub fn part_path(p: &PlacedPart, base: &Path) -> Option<PathBuf> {
    if base.as_os_str().is_empty() {
        let q = PathBuf::from(&p.reference.path);
        return (!p.reference.path.is_empty() && q.exists()).then_some(q);
    }
    p.reference.resolve(base)
}

fn capture(shape: &Shape, face: &Shape) -> Option<ShapeRef> {
    let pool = shape.faces().ok()?;
    let index = pool.iter().position(|c| c.same_as(face)).unwrap_or(0);
    ShapeRef::capture(face, RefKind::Face, index, None).ok()
}

/// Rebind the stored face, or detect one and say that is what happened. The stored reference is
/// trusted first and only found again when it genuinely cannot be found, because silently
/// moving to a different face is the sort of thing that gets discovered after the material is
/// cut backwards.
fn resolve_cut_face(part: &mut PlacedPart, state: &mut PartState, report: &mut CamReport) {
    let Some(shape) = state.shape.clone() else {
        return;
    };
    let label = part.label();
    let mut face: Option<Shape> = None;

    if let Some(reference) = part.cut_face.reference.as_mut() {
        let found = reference.rebind(&shape).ok().flatten();
        if let Some(candidate) = found
            && reference.resolved
            && candidate.kind() == Some(sf_kernel::Kind::Face)
            && plane_of(&candidate).is_some()
        {
            face = Some(candidate);
        }
        if face.is_none() {
            state.cut_warning = format!(
                "the cut face this sheet remembered is no longer on {label}, so it has been found again - check it is the right one"
            );
        }
    }

    if face.is_none() {
        let detection = detect_cut_face(&shape);
        if !detection.ok {
            state.cut_error = detection.reason.clone();
            state.error = detection.reason.clone();
            report.errors.push(format!("{label}: {}", detection.reason));
            return;
        }
        let detected = detection.face.expect("a detection that is ok has a face");
        part.cut_face.reference = capture(&shape, &detected);
        // it was hand picked and that pick is gone; do not pretend the new one was chosen on
        // purpose
        part.cut_face.manual = false;
        face = Some(detected);
    }
    let mut face = face.expect("set above");

    let mut opposite = opposite_face(&shape, &face);
    if part.cut_face.flip
        && let Some(o) = opposite.take()
    {
        // Flip is applied when the face is read, never written back into the reference.
        // Storing the flipped face would make the toggle flip again next rebuild and land back
        // where it started.
        opposite = Some(std::mem::replace(&mut face, o));
    }
    state.face = Some(face.clone());
    part.cut_face.thickness = thickness_between(&face, opposite.as_ref());
    if part.cut_face.thickness <= 0.0 {
        part.cut_face.thickness = detect_cut_face(&shape).thickness;
    }

    match flatten(&face, part.cut_face.thickness) {
        Ok(profile) => state.profile = Some(profile),
        Err(e) => {
            state.cut_error = e.0.clone();
            state.error = e.0.clone();
            report.errors.push(format!("{label}: {}", e.0));
            return;
        }
    }
    if !state.cut_warning.is_empty() {
        report.warnings.push(state.cut_warning.clone());
    }
    // forget cut sides for loops the part no longer has
    if let Some(profile) = &state.profile {
        part.sides
            .retain(|(k, _)| profile.loops.iter().any(|l| &l.key == k));
    }
}

/// Re-read every part, find its cut face again, and regenerate the path.
pub fn rebuild(
    cam: &mut Cam,
    scope: &HashMap<String, f64>,
    base: &Path,
    library: &mut Library,
) -> Rebuild {
    let mut report = CamReport::default();
    let mut states: Vec<PartState> = Vec::new();
    for i in 0..cam.parts.len() {
        let mut state = PartState {
            id: cam.parts[i].id,
            ..PartState::default()
        };
        if cam.parts[i].suppressed {
            states.push(state);
            continue;
        }
        let label = cam.parts[i].label();
        let Some(path) = part_path(&cam.parts[i], base) else {
            let given = &cam.parts[i].reference.path;
            state.error = format!(
                "file not found: {}",
                if given.is_empty() { "(no path)" } else { given }
            );
            report.missing.push(label);
            states.push(state);
            continue;
        };
        match library.shape(&path, 0) {
            Ok(shape) => state.shape = shape,
            Err(ComponentError(text)) => {
                state.error = text.clone();
                report.errors.push(format!("{label}: {text}"));
                states.push(state);
                continue;
            }
        }
        if state.shape.is_none() {
            state.error = format!("{label} has no body to cut");
            report.errors.push(state.error.clone());
            states.push(state);
            continue;
        }
        resolve_cut_face(&mut cam.parts[i], &mut state, &mut report);
        states.push(state);
    }

    let jobs: Vec<Job> = cam
        .parts
        .iter()
        .zip(&states)
        .filter(|(p, s)| !p.suppressed && s.profile.is_some())
        .map(|(p, s)| Job {
            part_id: p.id,
            name: p.label(),
            profile: s.profile.clone(),
            position: p.position,
            rotation: p.rotation,
            mirror: p.mirror,
            sides: p.sides.clone(),
        })
        .collect();
    report.toolpath = generate(&jobs, &cam.tool(scope), &cam.stock(scope), cam.leads(scope));
    report.warnings.extend(report.toolpath.warnings.clone());
    report.errors.extend(report.toolpath.errors.clone());
    report.placed = jobs.len();
    report.ok = report.missing.is_empty() && report.errors.is_empty();
    Rebuild {
        report,
        parts: states,
    }
}

/// Lay parts out on a grid by bounding box. Rows are filled left to right and wrap at the sheet
/// width, keeping one and a half tool diameters between boxes so the cutter never crosses a
/// neighbour, plus the clamp margin at the edges.
///
/// With `only_new` the same grid is walked but a slot is given only to parts that have never been
/// positioned, so adding a part to a sheet that was already laid out by hand does not rearrange
/// the whole thing. Returns how many were given a place.
pub fn auto_arrange(
    cam: &mut Cam,
    profiles: &HashMap<i64, Profile>,
    scope: &HashMap<String, f64>,
    only_new: bool,
) -> usize {
    let stock = cam.stock(scope);
    let tool = cam.tool(scope);
    let gap = GAP_DIAMETERS * tool.diameter;
    // the clamp margin has to be clear of the *tool*, not just of the part, and an outside cut
    // runs a radius wider than the outline
    let radius = tool.radius();
    let (x0, y0, x1, _y1) = stock.inner();
    let (x0, y0, x1) = (x0 + radius, y0 + radius, x1 - radius);

    let (mut cursor_x, mut cursor_y, mut row_height, mut arranged) = (x0, y0, 0.0_f64, 0);
    for part in cam.parts.iter_mut().filter(|p| !p.suppressed) {
        let Some(profile) = profiles.get(&part.id) else {
            continue;
        };
        let (bx0, by0, bx1, by1) = placed_bbox(profile, [0.0, 0.0], part.rotation, part.mirror);
        let (width, height) = (bx1 - bx0, by1 - by0);
        if cursor_x > x0 && cursor_x + width > x1 {
            cursor_x = x0;
            cursor_y += row_height + gap;
            row_height = 0.0;
        }
        if !(only_new && part.laid_out) {
            part.position = [cursor_x - bx0, cursor_y - by0];
            part.laid_out = true;
            if !only_new {
                part.manual = false;
            }
            arranged += 1;
        }
        cursor_x += width + gap;
        row_height = row_height.max(height);
    }
    arranged
}

/// Put a part somewhere by hand, and remember that it was by hand. Whether there was such a part.
pub fn move_part(
    cam: &mut Cam,
    id: i64,
    position: Option<[f64; 2]>,
    rotation: Option<f64>,
    mirror: Option<bool>,
) -> bool {
    let Some(part) = cam.parts.iter_mut().find(|p| p.id == id) else {
        return false;
    };
    if let Some(p) = position {
        part.position = p;
        part.laid_out = true;
    }
    if let Some(r) = rotation {
        part.rotation = r.rem_euclid(360.0);
    }
    if let Some(m) = mirror {
        part.mirror = m;
    }
    part.manual = true;
    true
}

/// Take a face the user picked as the cut face from now on. Whether it could be.
pub fn set_cut_face(cam: &mut Cam, id: i64, body: &Shape, face: &Shape) -> bool {
    if plane_of(face).is_none() {
        return false;
    }
    let Some(part) = cam.parts.iter_mut().find(|p| p.id == id) else {
        return false;
    };
    part.cut_face.reference = capture(body, face);
    part.cut_face.manual = true;
    part.cut_face.flip = false;
    true
}
