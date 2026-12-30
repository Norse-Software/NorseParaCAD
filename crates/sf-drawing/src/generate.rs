//! Generating a drawing's views from the models it references.
//!
//! The document says what the views *are*; this works out what they look like. It is the only
//! place that loads a referenced file, so a drawing that is merely being read (printed,
//! exported, listed) never touches a model: the cached projections in the file are enough.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use blake2::Blake2bVar;
use blake2::digest::{Update, VariableOutput};
use indexmap::IndexMap;
use sf_assembly::leaves::Leaves;
use sf_assembly::{Library, key_for};
use sf_kernel::Shape;

use crate::cutparts::{self, SectionParts};
use crate::hatch_for_material;
use crate::hlr::{self, V3, cross, unit};
use crate::model::{
    AUXILIARY, BASE, BROKEN_OUT, DETAIL, Drawing, FIRST_ANGLE, PROJECTED, SECTION, Sheet,
    THIRD_ANGLE, View, WITH_HIDDEN,
};
use crate::projection::{CUT, Cache, Polyline, Projection};

// ------------------------------------------------------------------ the hashes in the file

/// How a model is named in a saved drawing: its path from the drawing's folder with `/` between
/// the parts (`..` where it lies beside the folder), else, when the two have nothing in common but
/// the root of the disk, its file name. The file never holds an absolute path: it would carry the
/// folders, and so the home folder and the login name, of whoever saved it. In memory the paths
/// are absolute, as the old program had them.
pub fn portable_key(path: &Path, base: &Path) -> String {
    let normal = |p: &Path| {
        sf_assembly::normalise(&std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()))
    };
    let (abs, base) = (normal(path), normal(base));
    let (a, b): (Vec<_>, Vec<_>) = (abs.components().collect(), base.components().collect());
    let common = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    // the root alone is no common ground: the path would climb out through the home folder
    if common > 1 && common < a.len() {
        let mut parts: Vec<String> = vec!["..".to_owned(); b.len() - common];
        parts.extend(
            a[common..]
                .iter()
                .map(|c| c.as_os_str().to_string_lossy().into_owned()),
        );
        return parts.join("/");
    }
    abs.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The keys of `hashes` as they are written to a file: each absolute path as [`portable_key`]
/// (relative keys, from an older save or a file that came from elsewhere, are kept as they are).
pub fn portable_hashes(hashes: &IndexMap<String, String>, base: &Path) -> IndexMap<String, String> {
    hashes
        .iter()
        .map(|(k, v)| {
            let key = if Path::new(k).is_absolute() {
                portable_key(Path::new(k), base)
            } else {
                k.clone()
            };
            (key, v.clone())
        })
        .collect()
}

// ------------------------------------------------------------------ the report

/// What happened the last time the views were generated.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DrawingReport {
    pub ok: bool,
    pub generated: usize,
    pub cached: usize,
    pub stale: Vec<String>,
    pub missing: Vec<String>,
    pub errors: Vec<String>,
    /// What is missing from views that were drawn all the same, each with the view's name.
    pub warnings: Vec<String>,
    /// What came or went on a list made from the model: the holes of a hole table.
    pub changed: Vec<String>,
}

impl DrawingReport {
    pub fn message(&self) -> String {
        if !self.missing.is_empty() {
            return format!("{} view(s) cannot find their model", self.missing.len());
        }
        if !self.errors.is_empty() {
            return format!("{} view(s) could not be drawn", self.errors.len());
        }
        if !self.stale.is_empty() {
            return format!(
                "{} view(s) are out of date - press Update",
                self.stale.len()
            );
        }
        if let Some(first) = self.warnings.first() {
            return match self.warnings.len() {
                1 => first.clone(),
                n => format!("{first} (and {} more)", n - 1),
            };
        }
        let mut bits = Vec::new();
        if self.generated > 0 {
            bits.push(format!("{} view(s) generated", self.generated));
        }
        if self.cached > 0 {
            bits.push(format!("{} unchanged", self.cached));
        }
        if bits.is_empty() {
            "Empty drawing - place a base view".to_owned()
        } else {
            bits.join(", ")
        }
    }
}

/// What a rebuild fills in for a view and never writes to the drawing: its lines, why it could
/// not be drawn, and whether its model has changed since the lines were made.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ViewState {
    pub projection: Option<Projection>,
    pub error: String,
    pub stale: bool,
}

/// What a rebuild fills in and never writes to the drawing: for each view its lines, error and
/// staleness, and for each parts list why it could not be filled.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct State {
    pub views: IndexMap<i64, ViewState>,
    pub lists: IndexMap<i64, String>,
}

impl std::ops::Deref for State {
    type Target = IndexMap<i64, ViewState>;
    fn deref(&self) -> &Self::Target {
        &self.views
    }
}

impl std::ops::DerefMut for State {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.views
    }
}

impl State {
    pub fn new() -> State {
        State::default()
    }
}

/// The state of a drawing opened from its file: every view with the lines the cache had for it.
pub fn state_from_cache(doc: &Drawing, cache: &Cache) -> State {
    let mut out = State::new();
    for s in &doc.sheets {
        for v in &s.views {
            out.insert(
                v.id,
                ViewState {
                    projection: cache.get(&v.id).cloned(),
                    ..ViewState::default()
                },
            );
        }
    }
    out
}

/// The cache to write for a state: the lines of every view that was drawn.
pub fn cache_of(state: &State) -> Cache {
    state
        .iter()
        .filter_map(|(id, s)| s.projection.clone().map(|p| (*id, p)))
        .collect()
}

/// A cheap fingerprint of a model file, to notice it has changed: BLAKE2b with a 16 byte digest
/// in hex, as the old program wrote it. Empty when the file cannot be read.
pub fn file_hash(path: &Path) -> String {
    let Ok(bytes) = std::fs::read(path) else {
        return String::new();
    };
    let mut h = Blake2bVar::new(16).expect("16 is a digest size");
    h.update(&bytes);
    let mut out = [0_u8; 16];
    h.finalize_variable(&mut out)
        .expect("the buffer is the size asked for");
    out.iter().map(|b| format!("{b:02x}")).collect()
}

// ------------------------------------------------------------------ which way a view looks

/// Which way a base view looks, and which way is up on the paper.
pub fn orientation_of(view: &View) -> (V3, V3) {
    if view.direction.len() >= 3 && view.up.len() >= 3 {
        let d = &view.direction;
        let u = &view.up;
        return (unit([d[0], d[1], d[2]]), unit([u[0], u[1], u[2]]));
    }
    hlr::orientation(&view.orientation)
        .or_else(|| hlr::orientation("front"))
        .expect("front exists")
}

fn neg(v: V3) -> V3 {
    [-v[0], -v[1], -v[2]]
}

/// Which way a projected view looks, from where it was dragged. Third angle puts the view on
/// the side you looked from: drag right and you get the right-hand side. First angle puts it on
/// the far side, which is why an ISO drawing's right view sits on the left.
pub fn projected_orientation(
    parent_dir: V3,
    parent_up: V3,
    dx: f64,
    dy: f64,
    angle: &str,
) -> (V3, V3) {
    let look = unit(parent_dir);
    let up = unit(parent_up);
    let right = unit(cross(up, neg(look)));
    let flip = if angle == THIRD_ANGLE { 1.0 } else { -1.0 };
    if dx.abs() >= dy.abs() {
        if dx == 0.0 {
            return (look, up);
        }
        let side = 1.0_f64.copysign(dx) * flip;
        return (unit(right.map(|c| -side * c)), up);
    }
    let side = 1.0_f64.copysign(dy) * flip;
    let new_look = unit(up.map(|c| -side * c));
    let new_up = unit(look.map(|c| side * c));
    (new_look, new_up)
}

/// Look square onto a face whose edge lies at this angle on the parent.
pub fn auxiliary_orientation(parent_dir: V3, parent_up: V3, edge_angle_deg: f64) -> (V3, V3) {
    let look = unit(parent_dir);
    let up = unit(parent_up);
    let right = unit(cross(up, neg(look)));
    let theta = edge_angle_deg.to_radians();
    let mix = |t: f64| -> V3 { std::array::from_fn(|i| right[i] * t.cos() + up[i] * t.sin()) };
    let along = unit(mix(theta));
    let new_look = unit(mix(theta + std::f64::consts::FRAC_PI_2));
    (new_look, along)
}

/// Which way a view ends up looking, following projections back to a base view.
pub fn resolved_orientation(doc: &Drawing, sheet: &Sheet, view: &View) -> (V3, V3) {
    resolved_from(doc, sheet, view, &mut Vec::new())
}

/// How a section looks at the model: the normal of its cutting plane, the direction it looks in
/// (away from the viewer, into the part that is kept) and which way is up on its paper. `pd` and
/// `pu` are the parent's direction and up; `cut` is the cut line on the parent's paper.
///
/// The cutting plane stands square to the parent's paper, so it holds the parent's own viewing
/// direction. Up in the section is the model's up (Z) wherever the plane is upright, so a section
/// of a plan reads the right way up. Only when the plane lies flat (a cut across a front view, a
/// look down onto the part) is there no Z to read from, and the section then turns the way a
/// projected view does, because it is read exactly like one.
pub(crate) fn section_looking(pd: V3, pu: V3, cut: &[f64]) -> (V3, V3, V3) {
    let right = unit(cross(unit(pu), neg(unit(pd))));
    let (ax, ay) = (cut[2] - cut[0], cut[3] - cut[1]);
    let length = ax.hypot(ay);
    let length = if length == 0.0 { 1.0 } else { length };
    let along = (ax / length, ay / length);
    // the plane's normal lies on the paper, square to the cut line
    let normal: V3 = unit(std::array::from_fn(|i| {
        right[i] * -along.1 + pu[i] * along.0
    }));
    let direction = neg(normal);
    let world_up: V3 = [0.0, 0.0, 1.0];
    let up = if direction[2].abs() > 0.9 {
        // looking straight down or up: as a projected view puts it
        let along_up: f64 = (0..3).map(|i| direction[i] * pu[i]).sum();
        if along_up.abs() > 0.9 {
            let facing = if along_up > 0.0 { -1.0 } else { 1.0 };
            unit(pd.map(|c| facing * c))
        } else {
            pu
        }
    } else {
        world_up
    };
    (normal, direction, up)
}

/// (A loop of parents ends where it comes round; the old program ran out of stack there.)
fn resolved_from(doc: &Drawing, sheet: &Sheet, view: &View, seen: &mut Vec<i64>) -> (V3, V3) {
    if view.kind == BASE || view.parent == 0 || seen.contains(&view.id) {
        return orientation_of(view);
    }
    seen.push(view.id);
    let Some(parent) = sheet.view(view.parent) else {
        return orientation_of(view);
    };
    let (pd, pu) = resolved_from(doc, sheet, parent, seen);
    if view.kind == PROJECTED {
        let (dx, dy) = (view.x - parent.x, view.y - parent.y);
        if dx.abs() > 1e-6 && dy.abs() > 1e-6 {
            return hlr::orientation("iso").expect("iso exists");
        }
        let angle = if doc.angle() == THIRD_ANGLE {
            THIRD_ANGLE
        } else {
            FIRST_ANGLE
        };
        return projected_orientation(pd, pu, dx, dy, angle);
    }
    if view.kind == SECTION && view.cut.len() >= 4 {
        let (_, direction, up) = section_looking(pd, pu, &view.cut);
        return (direction, up);
    }
    if view.kind == AUXILIARY {
        // the radius is reused: the edge angle, in degrees
        return auxiliary_orientation(pd, pu, view.radius);
    }
    (pd, pu)
}

// ------------------------------------------------------------------ properties of a model

/// A key put on the copy of a document that is read for the title block, never saved: words to
/// print in place of the mass.
pub(crate) const MASS_NOTE: &str = "mass_note";

/// What a title block can ask of a model, whether part or assembly.
pub fn model_properties(
    path: &Path,
    shape: Option<&Shape>,
    document: Option<&sf_core::model::Document>,
) -> IndexMap<String, String> {
    use sf_assembly::reading::text;
    let name = path
        .file_stem()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let mut out: IndexMap<String, String> = IndexMap::new();
    for (k, v) in [
        ("Model.Name", name.as_str()),
        ("Model.PartNumber", name.as_str()),
        ("Model.Material", ""),
        ("Model.Mass", ""),
        ("Model.Volume", ""),
        ("Model.Area", ""),
        ("Model.Units", "mm"),
    ] {
        out.insert(k.to_owned(), v.to_owned());
    }
    let mut density = 1.0;
    // words in place of a mass that nobody can know (a part with no material prints none)
    let mut no_mass: Option<String> = None;
    if let Some(doc) = document {
        if doc.kind == sf_core::model::DocKind::Part
            && !sf_part::commands::mass_cmd::has_material(&doc.model)
        {
            no_mass = Some("no material".to_owned());
        }
        if let Some(note) = doc.model.get(MASS_NOTE).and_then(serde_json::Value::as_str) {
            no_mass = Some(note.to_owned());
        }
        let value = serde_json::Value::Object(doc.model.clone());
        // what somebody typed into the part's own properties wins over the file name
        if let Some(held) = doc
            .model
            .get("properties")
            .and_then(serde_json::Value::as_object)
        {
            for (key, prop) in [
                ("Model.Name", "Title"),
                ("Model.PartNumber", "PartNumber"),
                ("Model.Designer", "Designer"),
            ] {
                if let Some(v) = held.get(prop).filter(|v| crate::model::is_truthy(v)) {
                    out.insert(key.to_owned(), sf_core::params::py_str(v));
                }
            }
            // the custom properties are there for a title block field to ask for: `Model.<key>`
            for (k, v) in held {
                if !matches!(k.as_str(), "Title" | "PartNumber" | "Designer")
                    && crate::model::is_truthy(v)
                {
                    out.insert(format!("Model.{k}"), sf_core::params::py_str(v));
                }
            }
        }
        out.insert("Model.Material".into(), text(&value, "material", ""));
        let units = text(&value, "units", "mm");
        out.insert(
            "Model.Units".into(),
            if units.is_empty() { "mm".into() } else { units },
        );
        density = sf_assembly::reading::float(&value, "density", 1.0).max(0.0);
        let scope = sf_assembly::scope_of(&doc.model);
        if let Some(n) = scope.get("part_number") {
            out.insert("Model.PartNumber".into(), g(*n));
        }
    }
    if let Some(shape) = shape
        && let Ok(p) = shape.properties()
    {
        out.insert(
            "Model.Volume".into(),
            format!("{:.1} cm3", p.volume / 1000.0),
        );
        out.insert(
            "Model.Mass".into(),
            no_mass
                .clone()
                .unwrap_or_else(|| format!("{:.1} g", p.volume / 1000.0 * density)),
        );
        out.insert("Model.Area".into(), format!("{:.1} cm2", p.area / 100.0));
    }
    // the document's own properties worked out (types, units, expressions over parameters and
    // the model's mass, volume and area): `Model.<name>`
    if let Some(doc) = document {
        let measured = shape.and_then(|s| s.properties().ok());
        let props = sf_core::properties::Properties::of_document(doc).with_measures(
            sf_core::properties::Measures {
                // mm³ x g/cm³ / 1e6 = kg
                mass_kg: measured
                    .as_ref()
                    .filter(|_| no_mass.is_none())
                    .map(|p| p.volume * density / 1e6),
                volume_mm3: measured.as_ref().map(|p| p.volume),
                area_mm2: measured.as_ref().map(|p| p.area),
            },
        );
        for (k, v) in props.texts() {
            if v.is_empty() {
                continue;
            }
            // (a parameter `part_number` still wins over the property, as above)
            if k == "PartNumber" && sf_assembly::scope_of(&doc.model).contains_key("part_number") {
                continue;
            }
            let key = if k == "Title" {
                "Model.Name".to_owned()
            } else {
                format!("Model.{k}")
            };
            out.insert(key, v);
        }
    }
    out
}

/// `"%g"`: six significant digits, no trailing zeros.
fn g(x: f64) -> String {
    if x == 0.0 {
        return "0".into();
    }
    let e = format!("{x:.5e}");
    let (m, exp) = e.split_once('e').unwrap_or((&e, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    if !(-4..6).contains(&exp) {
        let m = m.trim_end_matches('0').trim_end_matches('.');
        return format!("{m}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs());
    }
    let decimals = usize::try_from(5 - exp).unwrap_or(0);
    let s = format!("{x:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    }
}

// ------------------------------------------------------------------ clipping

type P = (f64, f64);

fn dist(a: P, b: P) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// A closed loop trimmed to a circle, still closed: the circle as a many-sided polygon and the
/// loop cut against one edge of it at a time (Sutherland-Hodgman, for a convex clip region).
pub fn clip_loop_to_circle(points: &[P], cx: f64, cy: f64, radius: f64, sides: usize) -> Vec<P> {
    let mut lp: Vec<P> = points.to_vec();
    if lp.len() >= 2 && dist(lp[0], lp[lp.len() - 1]) < 1e-9 {
        lp.pop();
    }
    if lp.len() < 3 {
        return vec![];
    }
    for i in 0..sides {
        let angle = 2.0 * std::f64::consts::PI * i as f64 / sides as f64;
        let (nx, ny) = (angle.cos(), angle.sin());
        let limit = radius + (cx * nx + cy * ny);
        let mut out: Vec<P> = Vec::new();
        for j in 0..lp.len() {
            let current = lp[j];
            let previous = lp[(j + lp.len() - 1) % lp.len()];
            let here = current.0 * nx + current.1 * ny - limit;
            let there = previous.0 * nx + previous.1 * ny - limit;
            if (here <= 0.0) != (there <= 0.0) {
                let t = there / (there - here);
                out.push((
                    previous.0 + (current.0 - previous.0) * t,
                    previous.1 + (current.1 - previous.1) * t,
                ));
            }
            if here <= 0.0 {
                out.push(current);
            }
        }
        lp = out;
        if lp.is_empty() {
            return vec![];
        }
    }
    lp
}

/// The piece of a-b inside the circle, or `None` if it misses entirely.
fn segment_in_circle(a: P, b: P, cx: f64, cy: f64, radius: f64) -> Option<(P, P)> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (fx, fy) = (a.0 - cx, a.1 - cy);
    let qa = dx * dx + dy * dy;
    if qa < 1e-18 {
        return (fx.hypot(fy) <= radius).then_some((a, b));
    }
    let qb = 2.0 * (fx * dx + fy * dy);
    let qc = fx * fx + fy * fy - radius * radius;
    let disc = qb * qb - 4.0 * qa * qc;
    if disc < 0.0 {
        return None;
    }
    let root = disc.sqrt();
    let t0 = ((-qb - root) / (2.0 * qa)).max(0.0);
    let t1 = ((-qb + root) / (2.0 * qa)).min(1.0);
    if t1 <= t0 {
        return None;
    }
    Some((
        (a.0 + dx * t0, a.1 + dy * t0),
        (a.0 + dx * t1, a.1 + dy * t1),
    ))
}

/// The parts of a polyline inside a circle, as separate runs. Worked out segment by segment,
/// because the interesting cases have no point inside the circle at all: a long outline edge
/// stored as its two ends, crossing clean through a small detail circle.
pub fn clip_to_circle(points: &[P], cx: f64, cy: f64, radius: f64) -> Vec<Vec<P>> {
    let mut out: Vec<Vec<P>> = Vec::new();
    let mut run: Vec<P> = Vec::new();
    fn flush(out: &mut Vec<Vec<P>>, run: &mut Vec<P>) {
        if run.len() >= 2 {
            out.push(std::mem::take(run));
        }
        run.clear();
    }
    for w in points.windows(2) {
        match segment_in_circle(w[0], w[1], cx, cy, radius) {
            None => flush(&mut out, &mut run),
            Some((head, tail)) => {
                if !run.is_empty() && dist(run[run.len() - 1], head) < 1e-9 {
                    run.push(tail);
                } else {
                    flush(&mut out, &mut run);
                    run.push(head);
                    run.push(tail);
                }
            }
        }
    }
    flush(&mut out, &mut run);
    out
}

/// A projection in paper millimetres rather than model ones.
fn scaled(mut p: Projection, scale: f64) -> Projection {
    if (scale - 1.0).abs() < 1e-9 || scale <= 0.0 {
        return p;
    }
    for l in &mut p.lines {
        for pt in &mut l.points {
            *pt = (pt.0 * scale, pt.1 * scale);
        }
    }
    for s in &mut p.shade {
        for pt in &mut s.points {
            *pt = (pt.0 * scale, pt.1 * scale);
        }
    }
    for t in &mut p.trails {
        t.from = (t.from.0 * scale, t.from.1 * scale);
        t.to = (t.to.0 * scale, t.to.1 * scale);
    }
    p.bounds = (
        p.bounds.0 * scale,
        p.bounds.1 * scale,
        p.bounds.2 * scale,
        p.bounds.3 * scale,
    );
    p
}

// ------------------------------------------------------------------ the generator

/// A model loaded for a view: its body, and the document it came from.
pub(crate) struct Loaded {
    pub(crate) shape: Result<Option<Shape>, String>,
    pub(crate) document: Option<sf_core::model::Document>,
    pub(crate) path: PathBuf,
}

/// Fills in every view's projection, reusing what it can.
#[derive(Default)]
pub struct Generator {
    pub library: Library,
    /// The cosmetic threads of each part file (and variant), with the hash of the file they were
    /// read from.
    threads: HashMap<(PathBuf, Option<String>), (String, Vec<sf_part::cosmetic::CosmeticThread>)>,
    /// The parts of the assemblies cut open in this rebuild, by the view that shows the model.
    leaves: HashMap<i64, Rc<Leaves>>,
    /// Whether notes that are tied to nothing are to be tied to what they stand on.
    pub(crate) adopt: bool,
    /// The last body notes were tied to, with its round edges and faces.
    pub(crate) seen: Option<(Shape, Rc<crate::pins::Marks>)>,
    /// What the flat patterns drawn in this rebuild leave out, by the view that shows the model.
    flat_notes: HashMap<i64, Vec<String>>,
}

pub(crate) type Models = HashMap<i64, Loaded>;

type ViewError = String;

impl Generator {
    pub fn new() -> Generator {
        Generator::default()
    }

    /// Views with every parent ahead of its children (a cycle is taken as it stands).
    fn in_order(sheet: &Sheet) -> Vec<&View> {
        let mut done: Vec<&View> = Vec::new();
        let mut placed: Vec<i64> = Vec::new();
        let mut remaining: Vec<&View> = sheet.views.iter().collect();
        while !remaining.is_empty() {
            let mut progressed = false;
            for v in remaining.clone() {
                if v.parent != 0 && !placed.contains(&v.parent) {
                    continue;
                }
                done.push(v);
                placed.push(v.id);
                remaining.retain(|r| !std::ptr::eq(*r, v));
                progressed = true;
            }
            if !progressed {
                done.extend(remaining);
                break;
            }
        }
        done
    }

    /// Generate every view that needs it. `base` is the folder the models' paths are relative
    /// to (empty for a drawing that has never been saved, whose references are absolute).
    pub fn rebuild(
        &mut self,
        doc: &mut Drawing,
        state: &mut State,
        base: &Path,
        force: bool,
    ) -> DrawingReport {
        let mut report = DrawingReport::default();
        let mut models: HashMap<i64, Loaded> = HashMap::new();
        self.leaves.clear();
        let mut follow = crate::follow::Follow::start(doc, state, force);
        self.flat_notes.clear();
        let sheets: Vec<i64> = doc.sheets.iter().map(|s| s.id).collect();
        for sid in sheets {
            // a broken-out section stands over its parent, wherever the parent is moved to
            if let Some(sheet) = doc.sheets.iter_mut().find(|s| s.id == sid) {
                let places: Vec<(i64, f64, f64)> =
                    sheet.views.iter().map(|v| (v.id, v.x, v.y)).collect();
                for v in sheet.views.iter_mut().filter(|v| v.kind == BROKEN_OUT) {
                    if let Some((_, x, y)) = places.iter().find(|p| p.0 == v.parent) {
                        (v.x, v.y) = (*x, *y);
                    }
                }
            }
            let order: Vec<i64> = {
                let sheet = doc.sheet(sid).expect("listed");
                Self::in_order(sheet).iter().map(|v| v.id).collect()
            };
            for vid in order {
                // (a cut line and a detail's circle go with the model before their view is drawn)
                self.place_on_parent(doc, sid, vid, state, &models, &mut follow, base);
                let drawn = report.generated;
                self.one(doc, sid, vid, base, state, &mut models, &mut report, force);
                if report.generated > drawn {
                    follow.fresh.insert(vid);
                }
            }
            self.reanchor(doc, sid, state, &models, &mut report, &mut follow, base);
            self.recount(doc, sid, state, &models, base);
        }
        self.remember_models(doc, &follow);
        for sheet in &doc.sheets {
            for v in &sheet.views {
                if let Some(p) = state.get(&v.id).and_then(|s| s.projection.as_ref()) {
                    report
                        .warnings
                        .extend(p.warnings.iter().map(|w| format!("{}: {w}", v.label())));
                }
            }
        }
        report.ok = report.missing.is_empty() && report.errors.is_empty();
        report
    }

    #[allow(clippy::too_many_arguments)]
    fn one(
        &mut self,
        doc: &mut Drawing,
        sid: i64,
        vid: i64,
        base: &Path,
        state: &mut State,
        models: &mut HashMap<i64, Loaded>,
        report: &mut DrawingReport,
        force: bool,
    ) {
        let (label, origin) = {
            let sheet = doc.sheet(sid).expect("listed");
            let view = sheet.view(vid).expect("listed");
            (view.label(), doc.view_model(sheet, view).cloned())
        };
        {
            let s = state.entry(vid).or_default();
            s.error.clear();
            s.stale = false;
        }
        let fail = |state: &mut State, m: String| {
            state.entry(vid).or_default().error = m;
        };
        let Some(origin) = origin.filter(|o| !o.reference.path.is_empty()) else {
            fail(state, "no model".into());
            report.errors.push(format!("{label} has no model"));
            return;
        };
        let path: Option<PathBuf> = if base.as_os_str().is_empty() {
            let p = PathBuf::from(&origin.reference.path);
            p.is_absolute().then_some(p)
        } else {
            origin.reference.resolve(base)
        };
        let Some(path) = path.filter(|p| p.exists()) else {
            let shown = if origin.reference.name.is_empty() {
                origin.reference.path.clone()
            } else {
                origin.reference.name.clone()
            };
            fail(state, format!("cannot find {shown}"));
            report.missing.push(label);
            return;
        };

        // has the model changed since this view was generated?
        let stamp = file_hash(&path);
        let key = key_for(&path);
        // a saved drawing keeps the key from the drawing's folder, a fresh one the absolute path
        let portable = portable_key(&path, base);
        let changed = doc
            .hashes
            .get(&key)
            .or_else(|| doc.hashes.get(&portable))
            .is_some_and(|known| *known != stamp);
        let has_lines = state.get(&vid).is_some_and(|s| s.projection.is_some());
        if has_lines && !force && !changed {
            report.cached += 1;
            return;
        }
        if changed && !force {
            state.entry(vid).or_default().stale = true;
            report.stale.push(label.clone());
            if has_lines {
                return;
            }
        }

        let exploded = origin.fx().exploded;
        let variant = origin.variant();
        let loaded = models.entry(origin.id).or_insert_with(|| Loaded {
            shape: match &exploded {
                Some((name, t)) => {
                    crate::fx::exploded_parts(&mut self.library, &path, variant, name, *t)
                        .map(|parts| Some(crate::fx::exploded_shape(&parts)))
                }
                // a sheet-metal part drawn flat: the blank of its flat pattern
                None if crate::flatview::is_flat(&origin) => {
                    crate::flatview::flat_shape_noted(&path, variant).map(|(s, notes)| {
                        self.flat_notes.insert(origin.id, notes);
                        Some(s)
                    })
                }
                None => self
                    .library
                    .shape_posed(&path, 0, &serde_json::Map::new(), variant)
                    .map_err(|e| e.0),
            },
            document: sf_assembly::variants::read_variant(&path, variant).ok(),
            path: path.clone(),
        });
        let shape = match &loaded.shape {
            Ok(Some(s)) => Some(s.clone()),
            // (the old program stopped the whole rebuild here: a file that is no part says so)
            Err(why) => {
                fail(state, why.clone());
                report.errors.push(why.clone());
                return;
            }
            Ok(None) => None,
        };
        let Some(shape) = shape else {
            let m = format!(
                "{} has no body to draw",
                path.file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
            );
            fail(state, m.clone());
            report.errors.push(m);
            return;
        };

        // the paths of an exploded view's steps, in the model, to be laid on the paper by `project`
        let steps = match &exploded {
            Some((name, _))
                if !origin.fx().no_trails
                    && doc.sheet(sid).and_then(|s| s.view(vid)).is_some_and(|v| {
                        matches!(v.kind.as_str(), BASE | PROJECTED | AUXILIARY)
                    }) =>
            {
                crate::fx::exploded_trails(&mut self.library, &path, variant, name)
                    .unwrap_or_default()
            }
            _ => Vec::new(),
        };
        // (a picture of one assembly step draws the trail of that step only)
        let steps = crate::flatview::keep_trails(&origin, steps);
        // the threads the part notes but does not cut, drawn the usual way (not in an exploded view)
        let threads = if exploded.is_none() && !crate::flatview::is_flat(&origin) {
            let key = (path.clone(), variant.map(str::to_owned));
            match self.threads.get(&key) {
                Some((known, t)) if *known == stamp => t.clone(),
                _ => {
                    let t = crate::threads::of_part(&path, loaded.document.as_ref());
                    self.threads.insert(key, (stamp.clone(), t.clone()));
                    t
                }
            }
        } else {
            Vec::new()
        };
        // a section cuts an assembly part by part
        let is_assembly = loaded
            .document
            .as_ref()
            .is_some_and(|d| d.kind == sf_core::model::DocKind::Assembly);
        let cuts = doc
            .sheet(sid)
            .and_then(|s| s.view(vid))
            .is_some_and(|v| matches!(v.kind.as_str(), SECTION | BROKEN_OUT));
        let leaves = if cuts && is_assembly {
            match self.leaves_of(origin.id, &path, variant, exploded.as_ref()) {
                Ok(l) => Some(l),
                Err(e) => {
                    fail(state, e.clone());
                    report.errors.push(format!("{label}: {e}"));
                    return;
                }
            }
        } else {
            None
        };
        let result = {
            let sheet = doc.sheet(sid).expect("listed");
            let view = sheet.view(vid).expect("listed");
            self.project(
                doc,
                sheet,
                view,
                &shape,
                state,
                &steps,
                &threads,
                leaves.as_deref(),
            )
        };
        let mut projection = match result {
            Ok(p) => p,
            Err(e) => {
                fail(state, e.clone());
                report.errors.push(format!("{label}: {e}"));
                return;
            }
        };
        if !projection.ok() {
            let e = projection.error.clone();
            fail(state, e.clone());
            report.errors.push(format!("{label}: {e}"));
            return;
        }
        if cuts && !projection.cut_of.is_empty() {
            Self::hatch_apart(doc, sid, vid, &path, base, &mut projection);
        }
        // a break and a crop change the lines once, here, so every output has them changed
        let fx = doc
            .sheet(sid)
            .and_then(|s| s.view(vid))
            .map(View::fx)
            .unwrap_or_default();
        if let Some(b) = &fx.brk {
            crate::fx::apply_break(&mut projection, b);
        }
        if let Some(c) = &fx.crop
            && let Err(e) = crate::fx::apply_crop(&mut projection, c)
        {
            fail(state, e.clone());
            report.errors.push(format!("{label}: {e}"));
            return;
        }
        if !projection.of_kind(CUT).is_empty() {
            let pattern = doc
                .sheet(sid)
                .and_then(|s| s.view(vid))
                .map(|v| v.hatch_pattern.clone())
                .unwrap_or_default();
            projection.hatch = if !pattern.is_empty() {
                pattern
            } else {
                let material = loaded
                    .document
                    .as_ref()
                    .map(|d| {
                        sf_assembly::reading::text(
                            &serde_json::Value::Object(d.model.clone()),
                            "material",
                            "",
                        )
                    })
                    .unwrap_or_default();
                let found = hatch_for_material(&material);
                if found.is_empty() {
                    "steel".to_owned()
                } else {
                    found
                }
            };
        }
        // a flat pattern says what it leaves out
        if let Some(notes) = self.flat_notes.get(&origin.id) {
            projection.warnings.extend(notes.iter().cloned());
        }
        state.entry(vid).or_default().projection = Some(projection);
        if portable != key {
            doc.hashes.shift_remove(&portable);
        }
        doc.hashes.insert(key, stamp);
        report.generated += 1;
    }

    /// The parts of an assembly, looked up once in a rebuild.
    fn leaves_of(
        &mut self,
        origin: i64,
        path: &Path,
        variant: Option<&str>,
        exploded: Option<&(String, f64)>,
    ) -> Result<Rc<Leaves>, String> {
        if let Some(l) = self.leaves.get(&origin) {
            return Ok(Rc::clone(l));
        }
        let l = Rc::new(match exploded {
            Some((name, t)) => {
                crate::fx::exploded_leaves(&mut self.library, path, variant, name, *t)?
            }
            None => sf_assembly::leaves::of_file(&mut self.library, path, variant)?,
        });
        self.leaves.insert(origin, Rc::clone(&l));
        Ok(l)
    }

    /// Give the cut parts of a view their hatches, and keep on the view which has which.
    fn hatch_apart(
        doc: &mut Drawing,
        sid: i64,
        vid: i64,
        path: &Path,
        base: &Path,
        projection: &mut Projection,
    ) {
        let mut elsewhere: IndexMap<String, usize> = IndexMap::new();
        for sheet in &doc.sheets {
            for v in sheet.views.iter().filter(|v| v.id != vid) {
                let same = doc.view_model(sheet, v).is_some_and(|m| {
                    let p = Path::new(&m.reference.path);
                    p == path || m.reference.resolve(base).as_deref() == Some(path)
                });
                if same {
                    for (k, n) in SectionParts::of(v).slots {
                        elsewhere.entry(k).or_insert(n);
                    }
                }
            }
        }
        let Some(view) = doc
            .sheets
            .iter_mut()
            .find(|s| s.id == sid)
            .and_then(|s| s.views.iter_mut().find(|v| v.id == vid))
        else {
            return;
        };
        let mut rules = SectionParts::of(view);
        cutparts::give_hatches(projection, &mut rules.slots, &elsewhere);
        rules.put_on(view);
    }

    #[allow(clippy::too_many_arguments)]
    fn project(
        &mut self,
        doc: &Drawing,
        sheet: &Sheet,
        view: &View,
        shape: &Shape,
        state: &State,
        steps: &[(V3, V3, usize)],
        threads: &[sf_part::cosmetic::CosmeticThread],
        leaves: Option<&Leaves>,
    ) -> Result<Projection, ViewError> {
        let hidden = doc.view_display(sheet, view) == WITH_HIDDEN;
        let scale = doc.view_scale(sheet, view);
        let parent = || {
            sheet
                .view(view.parent)
                .ok_or_else(|| "its parent view is gone".to_owned())
        };
        let (direction, up) = match view.kind.as_str() {
            BASE => orientation_of(view),
            PROJECTED => {
                let parent = parent()?;
                let (pd, pu) = resolved_orientation(doc, sheet, parent);
                let (dx, dy) = (view.x - parent.x, view.y - parent.y);
                if dx.abs() > 1e-6 && dy.abs() > 1e-6 {
                    hlr::orientation("iso").expect("iso exists")
                } else {
                    projected_orientation(pd, pu, dx, dy, doc.angle())
                }
            }
            AUXILIARY => {
                let parent = parent()?;
                let (pd, pu) = resolved_orientation(doc, sheet, parent);
                // the radius is reused: the edge angle, in degrees
                auxiliary_orientation(pd, pu, view.radius)
            }
            SECTION => {
                return self.section(
                    doc,
                    sheet,
                    view,
                    parent()?,
                    shape,
                    hidden,
                    scale,
                    threads,
                    leaves,
                    state,
                );
            }
            DETAIL => return self.detail(doc, sheet, view, parent()?, scale, state),
            BROKEN_OUT => {
                return self.broken_out(
                    doc,
                    sheet,
                    view,
                    parent()?,
                    shape,
                    hidden,
                    scale,
                    state,
                    leaves,
                );
            }
            _ => orientation_of(view),
        };
        let mut projection = hlr::project(
            Some(shape),
            direction,
            up,
            hidden,
            crate::viewstyle::wants_tangents(view),
            &[],
        );
        if projection.ok() && !threads.is_empty() {
            let extra = crate::threads::lines(
                threads,
                direction,
                up,
                projection.centre,
                hidden,
                None,
                &projection.lines,
            );
            projection.lines.extend(extra);
        }
        if projection.ok() && view.fx().shaded {
            projection.shade = crate::fx::shade_faces(shape, direction, up, projection.centre);
        }
        if projection.ok() && !steps.is_empty() {
            let frame = hlr::camera(direction, up);
            projection.trails = steps
                .iter()
                .map(|(a, b, n)| crate::projection::Trail {
                    from: hlr::to_paper(*a, &frame, projection.centre),
                    to: hlr::to_paper(*b, &frame, projection.centre),
                    step: *n,
                })
                .collect();
        }
        Ok(scaled(projection, scale))
    }

    /// An assembly cut open part by part, and looked at. `plane` is a point on it and its normal,
    /// `look` the direction and up of the view; `nothing` is what to say when nothing is left.
    fn cut_apart(
        leaves: &Leaves,
        plane: (V3, V3),
        look: (V3, V3),
        view: &View,
        show_hidden: bool,
        tangents: bool,
        nothing: &str,
    ) -> Result<Projection, ViewError> {
        let cut = cutparts::cut(
            leaves,
            plane.0,
            plane.1,
            &SectionParts::of(view),
            view.hatch,
        );
        if cut.shapes.is_empty() {
            // (what could not be cut is why there is nothing)
            return Err(cut
                .warnings
                .first()
                .cloned()
                .unwrap_or_else(|| nothing.into()));
        }
        Ok(cutparts::look(cut, look.0, look.1, show_hidden, tangents))
    }

    /// Cut the model on the line drawn across the parent, and look at it. The cut line is in the
    /// parent's own paper millimetres, so it has to be lifted back into the model.
    #[allow(clippy::too_many_arguments)]
    fn section(
        &self,
        doc: &Drawing,
        sheet: &Sheet,
        view: &View,
        parent: &View,
        shape: &Shape,
        show_hidden: bool,
        scale: f64,
        threads: &[sf_part::cosmetic::CosmeticThread],
        leaves: Option<&Leaves>,
        state: &State,
    ) -> Result<Projection, ViewError> {
        if view.cut.len() < 4 {
            return Err("it has no cut line".into());
        }
        let (pd, pu) = resolved_orientation(doc, sheet, parent);
        let parent_scale = doc.view_scale(sheet, parent);
        let right = unit(cross(unit(pu), neg(unit(pd))));
        let k = if parent_scale == 0.0 {
            1.0
        } else {
            parent_scale
        };
        // (a break in the parent moves its lines together: the cut line is on the drawn ones)
        let ends = [
            crate::fx::unbroken(parent, (view.cut[0], view.cut[1])),
            crate::fx::unbroken(parent, (view.cut[2], view.cut[3])),
        ];
        let mid = (
            (ends[0].0 + ends[1].0) / 2.0 / k,
            (ends[0].1 + ends[1].1) / 2.0 / k,
        );
        let (normal, direction, up) = section_looking(pd, pu, &view.cut);
        // The parent's paper has its origin where its lines were centred, so that is where the cut
        // line is measured from. (The middle of the model's surface, which stood in for it, is
        // another place in a model that is not the same all round, and the cut went beside the
        // line drawn for it.)
        let centred = (parent.kind != DETAIL)
            .then(|| state.get(&parent.id).and_then(|s| s.projection.as_ref()))
            .flatten()
            .map(|p| p.centre);
        let point: V3 = match centred {
            Some(c) => {
                let frame = hlr::camera(pd, pu);
                std::array::from_fn(|i| frame.x[i] * (mid.0 + c.0) + frame.y[i] * (mid.1 + c.1))
            }
            None => {
                let centre = shape.centre().unwrap_or([0.0; 3]);
                std::array::from_fn(|i| right[i] * mid.0 + pu[i] * mid.1 + centre[i])
            }
        };
        let tangents = crate::viewstyle::wants_tangents(view);
        if let Some(leaves) = leaves {
            let p = Self::cut_apart(
                leaves,
                (point, normal),
                (direction, up),
                view,
                show_hidden,
                tangents,
                "the cut line does not pass through the model",
            )?;
            return Ok(scaled(p, scale));
        }

        let Some(cut) = hlr::cut_behind(shape, point, normal) else {
            return Err("the cut line does not pass through the model".into());
        };
        // The faces the knife made are the ones that get hatched, found on the cut solid.
        let faces = if view.hatch {
            hlr::cut_faces(&cut, point, normal, 1e-4)
        } else {
            vec![]
        };
        let mut projection = hlr::project(Some(&cut), direction, up, show_hidden, tangents, &faces);
        if projection.ok() && !threads.is_empty() {
            let extra = crate::threads::lines(
                threads,
                direction,
                up,
                projection.centre,
                show_hidden,
                Some((point, normal)),
                &projection.lines,
            );
            projection.lines.extend(extra);
        }
        Ok(scaled(projection, scale))
    }

    /// A local section: cut the model on a plane parallel to the paper, look at what is behind
    /// it, and keep what lies inside the view's closed outline. It is drawn over the parent, in the
    /// parent's own coordinates, so the cut lines up with the lines it covers.
    #[allow(clippy::too_many_arguments)]
    fn broken_out(
        &self,
        doc: &Drawing,
        sheet: &Sheet,
        view: &View,
        parent: &View,
        shape: &Shape,
        show_hidden: bool,
        scale: f64,
        state: &State,
        leaves: Option<&Leaves>,
    ) -> Result<Projection, ViewError> {
        let fx = view.fx();
        if fx.boundary.len() < 3 {
            return Err("it has no outline marked on the parent".into());
        }
        let Some(pp) = state.get(&parent.id).and_then(|s| s.projection.as_ref()) else {
            return Err("its parent has not been drawn".into());
        };
        let (pd, pu) = resolved_orientation(doc, sheet, parent);
        let frame = hlr::camera(pd, pu);
        let Ok(Some(bb)) = shape.bounding_box() else {
            return Err("the model has no size".into());
        };
        let along = |c: [f64; 3]| c[0] * frame.out[0] + c[1] * frame.out[1] + c[2] * frame.out[2];
        let corners = (0..8).map(|k| {
            [
                if k & 1 == 0 { bb.min[0] } else { bb.max[0] },
                if k & 2 == 0 { bb.min[1] } else { bb.max[1] },
                if k & 4 == 0 { bb.min[2] } else { bb.max[2] },
            ]
        });
        let (mut front, mut back) = (f64::NEG_INFINITY, f64::INFINITY);
        for c in corners {
            front = front.max(along(c));
            back = back.min(along(c));
        }
        let depth = fx.plane.unwrap_or((front - back) / 2.0);
        if !(depth > 0.0 && depth < front - back) {
            return Err(format!(
                "the cutting plane is outside the model: its depth must be between 0 and {:.4}",
                front - back
            ));
        }
        let point: V3 = frame.out.map(|c| c * (front - depth));
        let tangents = crate::viewstyle::wants_tangents(view);
        let nothing = "the cutting plane does not pass through the model";
        let projection = match leaves {
            Some(leaves) => Self::cut_apart(
                leaves,
                (point, frame.out),
                (pd, pu),
                view,
                show_hidden,
                tangents,
                nothing,
            )?,
            None => {
                let Some(cut) = hlr::cut_behind(shape, point, frame.out) else {
                    return Err(nothing.into());
                };
                let faces = if view.hatch {
                    hlr::cut_faces(&cut, point, frame.out, 1e-4)
                } else {
                    vec![]
                };
                hlr::project(Some(&cut), pd, pu, show_hidden, tangents, &faces)
            }
        };
        if !projection.ok() {
            return Err(projection.error);
        }
        // the cut body is centred on itself; the parent is centred on its own body
        let shift = (
            (projection.centre.0 - pp.centre.0) * scale,
            (projection.centre.1 - pp.centre.1) * scale,
        );
        let mut p = scaled(projection, scale);
        for l in &mut p.lines {
            for q in &mut l.points {
                *q = (q.0 + shift.0, q.1 + shift.1);
            }
        }
        crate::fx::clip_projection(&mut p, &fx.boundary);
        if p.lines.is_empty() {
            return Err("there is nothing of the model inside the outline".into());
        }
        let mut ring = fx.boundary.clone();
        ring.push(ring[0]);
        p.lines.push(Polyline {
            points: ring,
            kind: crate::projection::BREAK.to_owned(),
        });
        p.centre = pp.centre;
        crate::fx::fit_bounds(&mut p);
        Ok(p)
    }

    /// Enlarge a circle of the parent, clipping its lines to the circle.
    fn detail(
        &self,
        doc: &Drawing,
        sheet: &Sheet,
        view: &View,
        parent: &View,
        scale: f64,
        state: &State,
    ) -> Result<Projection, ViewError> {
        let Some(pp) = state.get(&parent.id).and_then(|s| s.projection.as_ref()) else {
            return Err("its parent has not been drawn".into());
        };
        if view.centre.len() < 2 {
            return Err("it has no area marked on the parent".into());
        }
        let parent_scale = doc.view_scale(sheet, parent);
        let (cx, cy) = (view.centre[0], view.centre[1]);
        let radius = view.radius.max(1.0);
        let factor = (if scale == 0.0 { 1.0 } else { scale })
            / (if parent_scale == 0.0 {
                1.0
            } else {
                parent_scale
            });
        let shift = |p: &P| ((p.0 - cx) * factor, (p.1 - cy) * factor);

        let mut lines: Vec<Polyline> = Vec::new();
        let mut cut_of: Vec<usize> = Vec::new();
        let mut owners = pp.clone().owners();
        for line in &pp.lines {
            if line.kind == CUT {
                let owner = owners.next();
                // A cut face is an area, not a run of lines: cut as a polygon and closed along
                // the circle, or the fill would leak out through the gap.
                let piece = clip_loop_to_circle(&line.points, cx, cy, radius, 64);
                if piece.len() >= 3 {
                    cut_of.extend(owner);
                    lines.push(Polyline {
                        points: piece.iter().map(shift).collect(),
                        kind: line.kind.clone(),
                    });
                }
                continue;
            }
            for piece in clip_to_circle(&line.points, cx, cy, radius) {
                lines.push(Polyline {
                    points: piece.iter().map(shift).collect(),
                    kind: line.kind.clone(),
                });
            }
        }
        if lines.is_empty() {
            return Err("there is nothing inside the detail circle".into());
        }
        // the box is what is actually in the circle, not the circle itself
        let pts = || lines.iter().flat_map(|l| l.points.iter());
        let x0 = pts().map(|p| p.0).fold(f64::INFINITY, f64::min);
        let x1 = pts().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
        let y0 = pts().map(|p| p.1).fold(f64::INFINITY, f64::min);
        let y1 = pts().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
        Ok(Projection {
            lines,
            bounds: (x0, y0, x1, y1),
            hatch: pp.hatch.clone(),
            // (a part keeps the hatch it has in the section)
            parts: pp.parts.clone(),
            cut_of,
            ..Projection::default()
        })
    }
}
