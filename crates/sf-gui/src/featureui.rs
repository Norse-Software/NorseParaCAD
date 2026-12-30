//! The windows that make and change features. Each field the person fills in is a field of the
//! command; while they do, the part is shown as the command would leave it (the session tries the
//! command and takes it back), and OK gives the command for real.

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::dialogshell;
use crate::featuredlg::{self, FieldKind, FieldSpec, Spec, Target, Values};
use crate::live::Previewed;
use crate::shell::Shell;

/// What the window says while the session works out a preview that takes a while.
pub const PREVIEW_NOTE: &str = "Computing preview...";

/// How long a preview must be in flight before the note is shown (a quick one would only flicker).
pub const PREVIEW_NOTE_AFTER: std::time::Duration = std::time::Duration::from_millis(400);

/// The id of the window of a feature dialog (there is one at a time), for tests.
pub const DIALOG_WINDOW: &str = "feature_dialog_window";

/// What a feature dialog needs beside its fields, in points: the title row of the dialog shell
/// with its purpose line, the margins, the footer (hairline, Esc hint, Cancel and OK) and up to
/// three lines of notes under it (about 190 at the control height of the theme, with room to
/// spare).
pub const DIALOG_CHROME: f32 = 220.0;

/// What the status line says after the name of the button while the dialog is open.
pub const FILL_IN_HINT: &str = ": fill in the fields; the part shows the result";

/// The same, for a dialog of a drawing (Base View, a section, a detail): the preview is drawn on
/// the sheet, not on a part (real-window run 5: Base View said "the part shows the result").
pub const FILL_IN_HINT_SHEET: &str = ": fill in the fields; the sheet shows the result";

/// The status line's hint while a dialog for `target` is open.
pub fn fill_in_hint(target: Target) -> &'static str {
    match target {
        Target::Drawing => FILL_IN_HINT_SHEET,
        _ => FILL_IN_HINT,
    }
}

/// A feature dialog that is open.
pub struct FeatureDialog {
    pub spec: &'static Spec,
    pub values: Values,
    /// The feature being changed (its number and the file's form of it), or none for a new one.
    pub editing: Option<(i64, Value)>,
    /// The arguments the last preview was asked for.
    pub asked: Option<Value>,
    /// The preview that has been asked for and not come back.
    pub inflight: bool,
    /// When the preview in flight was asked for (for the note "Computing preview...").
    pub inflight_since: Option<std::time::Instant>,
    pub token: u64,
    /// What the session said was wrong when it tried.
    pub error: Option<String>,
    /// Why the values cannot make a command yet.
    pub missing: Option<String>,
    /// The part now shows what the dialog would make.
    pub showing: bool,
    /// How many previews have come back, for tests.
    pub previews: u64,
    /// What the window has measured of itself, so that OK and Cancel stay where they are.
    pub layout: DialogLayout,
}

/// The room a dialog keeps for its fields. Fields come and go with the tick boxes and choices:
/// the window reserves the height of the tallest set of fields it can show (what is said about
/// the values stands under the buttons), so that OK and Cancel do not move when something is
/// ticked.
#[derive(Debug, Default)]
pub struct DialogLayout {
    /// The height each field had when it was last drawn, by key.
    pub heights: std::collections::HashMap<&'static str, f32>,
    /// The sets of fields the window can show (keys), worked out once.
    pub states: Option<Vec<Vec<&'static str>>>,
    /// The fields have all been drawn once, off screen, to know how tall each is.
    pub measured: bool,
    /// The dialog opened in a room shorter than it is at its tallest: the title has no purpose
    /// line under it.
    pub compact: bool,
    /// The dialog does not fit its room with section headings: it is drawn without them.
    pub no_heads: bool,
    /// The extra space between fields, where the room has it.
    pub air: f32,
    /// How tall the lines under OK and Cancel were last.
    pub notes: f32,
}

/// The extra space between the fields of a feature dialog.
const AIR: f32 = 6.0;

/// Where each section of a dialog with many fields begins: from the field named here on, up to
/// the next one, the fields belong under this heading.
fn section_starts(feature_type: &str) -> &'static [(&'static str, &'static str)] {
    match feature_type {
        "extrude" => &[
            ("sketch_id", "Shape"),
            ("distance", "Size"),
            ("operation", "Options"),
        ],
        "revolve" => &[("sketch_id", "Shape"), ("operation", "Options")],
        "hole" => &[
            ("placement", "Position"),
            ("standard", "Size"),
            ("through", "Depth"),
        ],
        "fillet" => &[("kind", "Type"), ("radius", "Size"), ("edges", "Selection")],
        "chamfer" => &[("mode", "Shape"), ("all_edges", "Edges")],
        "shell" => &[
            ("thickness", "Shape"),
            ("faces", "Faces"),
            ("walls", "Walls"),
        ],
        "pattern" => &[("mode", "Type"), ("source", "Source"), ("count1", "Layout")],
        _ => &[],
    }
}

/// The heading a field of the dialog sits under (none for a dialog without sections).
fn section_of(spec: &Spec, key: &str) -> Option<&'static str> {
    let starts = section_starts(spec.feature_type);
    let mut cur = None;
    for fs in spec.fields {
        if let Some((_, cap)) = starts.iter().find(|(k, _)| *k == fs.key) {
            cur = Some(*cap);
        }
        if fs.key == key {
            return cur;
        }
    }
    None
}

/// The headings for the fields shown now: a heading goes over the first field of each section,
/// and only when two or more sections are shown (a lone heading says nothing).
fn section_heads(spec: &Spec, shown: &[&featuredlg::FieldSpec]) -> Vec<Option<&'static str>> {
    let secs: Vec<Option<&'static str>> = shown.iter().map(|f| section_of(spec, f.key)).collect();
    let mut distinct: Vec<_> = secs.iter().flatten().collect();
    distinct.dedup();
    if distinct.len() < 2 {
        return vec![None; shown.len()];
    }
    let mut prev = None;
    secs.iter()
        .map(|s| {
            let head = if *s != prev { *s } else { None };
            prev = *s;
            head
        })
        .collect()
}

/// Key of the height of a section heading in `DialogLayout::heights` (not a field).
const HEAD_KEY: &str = "\u{0}head";

/// How tall each field of a dialog is, drawn once in a context of its own (nothing of it reaches
/// the window or the accessibility tree), so that the window can keep room for the fields that
/// are not asked for yet.
fn measure_fields(
    ctx: &egui::Context,
    spec: &Spec,
    values: &Values,
    choices: &Choices,
) -> std::collections::HashMap<&'static str, f32> {
    let scratch = egui::Context::default();
    crate::fonts::install(&scratch);
    scratch.set_global_style(ctx.global_style());
    scratch.set_pixels_per_point(ctx.pixels_per_point());
    let mut heights = std::collections::HashMap::new();
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(800.0, 4000.0),
        )),
        ..Default::default()
    };
    // (twice: the first pass of a new context only lays out its fonts)
    for _ in 0..2 {
        let out = scratch.run_ui(raw.clone(), |ui| {
            ui.set_min_width(300.0);
            let all: Vec<&featuredlg::FieldSpec> = spec.fields.iter().collect();
            let heads = section_heads(spec, &all);
            if let Some(h) = heads.iter().flatten().next() {
                let r = ui.scope(|ui| dialogshell::section(ui, h));
                heights.insert(HEAD_KEY, r.response.rect.height());
            }
            for fs in spec.fields {
                let mut v = values.clone();
                let r = ui.scope(|ui| field_ui(ui, fs, &mut v, choices));
                heights.insert(fs.key, r.response.rect.height());
            }
        });
        out.drop_without_applying_deltas();
    }
    heights
}

impl DialogLayout {
    /// The height of the tallest set of fields: what has been measured, and for a field not drawn
    /// yet a line (two for the kinds that list things).
    pub fn fields_height(
        &mut self,
        spec: &Spec,
        line: f32,
        gap: f32,
        now: &[&FieldSpec],
        cap: f32,
    ) -> f32 {
        let one_line = |k: &str| {
            spec.fields.iter().find(|f| f.key == k).is_some_and(|f| {
                matches!(
                    f.kind,
                    FieldKind::Expr(_)
                        | FieldKind::Choice(_)
                        | FieldKind::Check(_)
                        | FieldKind::Text
                        | FieldKind::OptNumber
                )
            })
        };
        // a field not drawn yet is as tall as the tallest one-line field that has been (two
        // lines for the kinds that list things)
        let row = self
            .heights
            .iter()
            .filter(|(k, _)| one_line(k))
            .map(|(_, h)| *h)
            .fold(line, f32::max);
        let head = self.heights.get(HEAD_KEY).copied().unwrap_or(1.5 * line);
        let states = self
            .states
            .get_or_insert_with(|| featuredlg::visible_states(spec));
        let height_of = |keys: &[&str]| {
            let sum: f32 = keys
                .iter()
                .map(|k| {
                    self.heights.get(k).copied().unwrap_or(if one_line(k) {
                        row
                    } else {
                        2.0 * row
                    })
                })
                .sum();
            let shown: Vec<&FieldSpec> = keys
                .iter()
                .filter_map(|k| spec.fields.iter().find(|f| f.key == *k))
                .collect();
            let heads = if self.no_heads {
                0
            } else {
                section_heads(spec, &shown).iter().flatten().count()
            };
            sum + gap * keys.len().saturating_sub(1) as f32 + heads as f32 * (head + gap)
        };
        let tallest = states
            .iter()
            .map(|keys| height_of(keys))
            .fold(0.0, f32::max);
        // (never more than the window has room for, and never less than what is shown now)
        let now: Vec<&str> = now.iter().map(|f| f.key).collect();
        tallest.min(cap).max(height_of(&now))
    }
}

/// Kept with the values of an extrude (never sent): the direction was turned for a cut into a face.
const AUTO_REVERSED: &str = "reversed_for_you";

/// A cutting extrude being checked: the volume before it, then the volume after.
pub struct CutWatch {
    doc: String,
    args: Value,
    /// The volume before, once measured; the command goes out when it is.
    before: Option<f64>,
    /// The extrude has been given and has answered.
    done: bool,
}

/// The volume of all the bodies in an answer of `part.measure`.
fn measured_volume(result: &Value) -> Option<f64> {
    if result["ok"] != json!(true) {
        return None;
    }
    Some(
        result["result"]["bodies"]
            .as_array()?
            .iter()
            .filter_map(|b| b["volume"].as_f64())
            .sum(),
    )
}

impl Shell {
    /// The buttons of a ribbon tab whose tool is in use now: the one whose window is open (a
    /// feature dialog, the file dialog, the New window). A button is lit for that long and no
    /// longer.
    pub fn tools_in_use(&self, tab: &str) -> Vec<&'static str> {
        let mut lit = Vec::new();
        if tab == "Sketch" {
            return lit;
        }
        if let Some(d) = &self.dialog {
            lit.push(d.spec.button);
        }
        if let Some(p) = &self.picking {
            lit.extend(match p.purpose {
                crate::files::Purpose::Open => Some("Open"),
                crate::files::Purpose::SaveAs => Some("Save As"),
                crate::files::Purpose::SaveCopy => Some("Save a Copy"),
                crate::files::Purpose::Import => Some("Import"),
                crate::files::Purpose::ExportStep => Some("Export STEP"),
                crate::files::Purpose::ExportDxf => Some("Export DXF"),
                crate::files::Purpose::ExportPng | crate::files::Purpose::DrawingPng => {
                    Some("Export PNG")
                }
                crate::files::Purpose::ExportPdf => Some("Export PDF"),
                crate::files::Purpose::ExportSvg => Some("Export SVG"),
                _ => None,
            });
        }
        if self.new_open {
            lit.push("New");
        }
        lit.extend(self.filewins_lit());
        if self.project_lit() {
            lit.push("Project");
        }
        if self.print_drawing_lit() {
            lit.push("Print Drawing");
        }
        // the wire is on (the button is in the Sculpt and View tabs)
        if self.wire != sf_viewport::WireMode::Shaded {
            lit.push("Wireframe");
        }
        lit
    }

    /// Follow a cutting extrude: measure, give it, measure again, and say so when nothing changed.
    /// True when the answer was the watch's own.
    pub fn cut_watch_answered(&mut self, name: &str, result: &Value) -> bool {
        let Some(w) = self.cut_watch.as_mut() else {
            return false;
        };
        if name == "part.measure" && w.before.is_none() {
            // an unreadable volume is "unknown": the command still goes out, unchecked
            w.before = Some(measured_volume(result).unwrap_or(f64::NAN));
            if let Some(l) = &self.live {
                l.command("feature.add_extrude", w.args.clone());
            }
            self.status = "Extrude...".into();
            return true;
        }
        if name == "feature.add_extrude" && !w.done {
            if result["ok"] != json!(true) || w.before.is_some_and(f64::is_nan) {
                self.cut_watch = None;
                return false;
            }
            w.done = true;
            if let Some(l) = &self.live {
                l.command("part.measure", json!({"doc": w.doc}));
            }
            return false;
        }
        if name == "part.measure" && w.done {
            let before = w.before.unwrap_or(f64::NAN);
            let after = measured_volume(result);
            self.cut_watch = None;
            if let Some(after) = after
                && (after - before).abs() <= 1e-6 * before.abs().max(1.0)
            {
                self.status = "Extrude: nothing was cut; try Reverse the direction".into();
            }
            return true;
        }
        false
    }

    /// Open the dialog of a button (a new feature).
    pub fn feature_dialog_open(&mut self, button: &str) -> bool {
        let Some(spec) = featuredlg::spec_for(button) else {
            return false;
        };
        match spec.target {
            Target::Assembly if !self.assembly_in_front() => {
                self.status = format!("{button}: it works on an assembly");
                return false;
            }
            Target::Drawing if !self.drawing_in_front() => {
                self.status = format!("{button}: it works on a drawing");
                return false;
            }
            Target::Cam if !self.cam_in_front() => {
                self.status = format!("{button}: it works on a cutting sheet");
                return false;
            }
            Target::Part if self.command_target_part().is_err() => return false,
            _ => {}
        }
        let doc = &self.docs[self.active];
        let mut values = featuredlg::initial(spec);
        // the sketch just drawn is the likely one; a sweep's path is the one before it
        let sketches: Vec<i64> = doc
            .features
            .iter()
            .filter(|f| f.kind == "sketch")
            .map(|f| f.id)
            .collect();
        // (a loft's sections are flat sketches, even when its rails may be 3D sketches)
        let flat = sketches.clone();
        // a field that takes a 3D sketch too starts from the last sketch of either kind
        let sketches: Vec<i64> = if spec
            .fields
            .iter()
            .any(|f| f.kind == FieldKind::SketchOrSpace)
        {
            doc.features
                .iter()
                .filter(|f| matches!(f.kind.as_str(), "sketch" | "space_sketch"))
                .map(|f| f.id)
                .collect()
        } else {
            sketches
        };
        let mut sketch_fields = spec
            .fields
            .iter()
            .filter(|f| matches!(f.kind, FieldKind::Sketch | FieldKind::SketchOrSpace));
        // (a sketch picked in the tree or in the view comes first)
        let picked = doc.selected_feature.filter(|id| sketches.contains(id));
        if let Some(first) = sketch_fields.next()
            && let Some(last) = picked.as_ref().or(sketches.last())
        {
            values.insert(first.key.to_owned(), json!(last));
        }
        if let Some(second) = sketch_fields.next()
            && sketches.len() >= 2
        {
            values.insert(second.key.to_owned(), json!(sketches[sketches.len() - 2]));
        }
        // a pattern along a path or at points: whichever it is changed to starts with the sketch
        if spec.feature_type == "pattern"
            && let Some(last) = picked.as_ref().or(sketches.last())
        {
            for fs in spec.fields.iter().filter(|f| f.kind == FieldKind::Sketch) {
                values.insert(fs.key.to_owned(), json!(last));
            }
        }
        // a sweep: the profile is a sketch with a closed region, the path an open one
        if spec.feature_type == "sweep" {
            let facts: Vec<(i64, Option<usize>)> = doc
                .features
                .iter()
                .filter(|f| f.kind == "sketch")
                .map(|f| (f.id, f.closed_regions))
                .collect();
            let (profile, path) = featuredlg::sweep_defaults(&facts);
            if let Some(id) = profile {
                values.insert("sketch_id".to_owned(), json!(id));
            }
            if let Some(id) = path {
                values.insert("path_id".to_owned(), json!(id));
            }
        }
        // the window of a cutting sheet starts with what the sheet has now
        if spec.target == Target::Cam
            && let Some(pic) = &doc.cam
        {
            let n = |x: f64| json!(crate::params::trim_number(x));
            let now: &[(&str, serde_json::Value)] = &[
                ("width", n(pic.width)),
                ("height", n(pic.height)),
                ("thickness", n(pic.thickness)),
                ("margin", n(pic.margin)),
                ("diameter", n(pic.tool_diameter)),
                ("lead_length", n(pic.lead_length)),
                ("name", json!(pic.tool_name)),
            ];
            for (k, v) in now {
                if spec.fields.iter().any(|f| f.key == *k) {
                    values.insert((*k).to_owned(), v.clone());
                }
            }
        }
        // a view to start from: the one picked in the list, else the first drawn
        if spec.target == Target::Drawing {
            let first = doc
                .drawing
                .as_ref()
                .and_then(|i| i.sheet())
                .and_then(|s| s.views.first().map(|v| v.id));
            let picked = match self.sheet_sel {
                Some(crate::drawingui::SheetPick::View(id)) => Some(id),
                _ => None,
            };
            for fs in spec.fields {
                if fs.kind == FieldKind::View
                    && let Some(id) = picked.or(first)
                {
                    values.insert(fs.key.to_owned(), json!(id));
                }
            }
        }
        // a combine changes the first body, and uses the others as tools
        for fs in spec.fields {
            if fs.kind == FieldKind::Body
                && let Some(b) = doc.solids().next()
            {
                values.insert(fs.key.to_owned(), json!(b.name));
            }
        }
        // a loft blends the sketches there are, in order
        for fs in spec.fields {
            if fs.kind == FieldKind::Sketches && fs.required && flat.len() >= 2 {
                values.insert(fs.key.to_owned(), json!(flat));
            }
            if fs.kind == FieldKind::Features
                && let Some(sel) = doc.selected_feature
            {
                values.insert(fs.key.to_owned(), json!([sel]));
            }
        }
        // an assembly dialog starts with the component that is selected
        if spec.target == Target::Assembly
            && let Some(c) = self.selected_component()
        {
            for fs in spec.fields {
                match fs.kind {
                    FieldKind::Component => {
                        values.insert(fs.key.to_owned(), json!(c.name));
                    }
                    FieldKind::Vec3 => {
                        let p = c.position.map(crate::params::trim_number);
                        values.insert(fs.key.to_owned(), json!(p));
                    }
                    _ => {}
                }
            }
        }
        self.dialog = Some(FeatureDialog {
            spec,
            values,
            editing: None,
            asked: None,
            inflight: false,
            inflight_since: None,
            token: self.next_token(),
            error: None,
            missing: None,
            showing: false,
            previews: 0,
            layout: DialogLayout::default(),
        });
        self.status = format!("{button}{}", fill_in_hint(spec.target));
        // the library may have changed since the last time
        if spec.feature_type == "template"
            && let Some(l) = &self.live
        {
            l.command("feature.template_list", json!({}));
        }
        true
    }

    pub(crate) fn next_token(&mut self) -> u64 {
        self.preview_token += 1;
        self.preview_token
    }

    /// Ask for a feature to change: the dialog opens when the session has said what it is.
    pub fn feature_edit_request(&mut self, id: i64) {
        if let Some(l) = &self.live {
            l.command("feature.get", json!({"feature": id}));
        }
    }

    /// The answer to `feature.get`: open the dialog for that feature, if it has one.
    pub fn feature_edit_open(&mut self, result: &Value) {
        let feature = &result["result"]["feature"];
        let Some(kind) = feature["type"].as_str() else {
            return;
        };
        let Some(id) = feature["id"].as_i64() else {
            return;
        };
        // a pattern has two dialogs: the one for its mode
        let spec = if kind == "pattern" && feature["mode"] == "circular" {
            featuredlg::spec_for("Circular Pattern")
        } else if kind == "pattern" {
            featuredlg::spec_for("Rectangular Pattern")
        } else if kind == "face_edit" {
            // five dialogs, one for each face function
            featuredlg::spec_for(match feature["kind"].as_str() {
                Some("move") => "Move Face",
                Some("replace") => "Replace Face",
                Some("split") => "Split Face",
                Some("rotate") => "Rotate Face",
                _ => "Delete Face",
            })
        } else if kind == "weld" {
            // two dialogs: the bead and the preparation
            featuredlg::spec_for(if feature["kind"] == "groove" {
                "Weld Prep"
            } else {
                "Weld"
            })
        } else if kind == "plastic" {
            // six dialogs, one for each plastic-part feature
            featuredlg::spec_for(match feature["kind"].as_str() {
                Some("rest") => "Rest",
                Some("snap_hook") => "Snap Hook",
                Some("lip") => "Lip",
                Some("groove") => "Groove",
                Some("vent") => "Vent",
                _ => "Boss",
            })
        } else {
            featuredlg::spec_of_type(kind)
        };
        let Some(spec) = spec else {
            self.status = format!("A {kind} has no dialog; its fields are in the properties");
            return;
        };
        let values = featuredlg::from_feature(spec, feature);
        self.dialog = Some(FeatureDialog {
            spec,
            values,
            editing: Some((id, feature.clone())),
            asked: None,
            inflight: false,
            inflight_since: None,
            token: self.next_token(),
            error: None,
            missing: None,
            showing: false,
            previews: 0,
            layout: DialogLayout::default(),
        });
    }

    /// A preview came back.
    pub fn previewed(&mut self, p: Previewed) {
        // a component being dragged asks too, and so does the form of a rule
        let Some(p) = self.drag_answered(p) else {
            return;
        };
        let Some(p) = self.rule_form_previewed(p) else {
            return;
        };
        let Some(p) = self.drive_previewed(p) else {
            return;
        };
        let Some(p) = self.motion_previewed(p) else {
            return;
        };
        let Some(p) = self.bolt_previewed(p) else {
            return;
        };
        let Some(d) = &mut self.dialog else {
            return;
        };
        if p.token != d.token {
            return;
        }
        d.inflight = false;
        d.inflight_since = None;
        d.previews += 1;
        // a feature can be added and still not build: the part says so in its list of features; a
        // constraint that cannot be held says so in the assembly's report
        let broken = p.scene.as_ref().and_then(|scene| {
            if let Some(dr) = &scene.drawing {
                // what went wrong with the view just made, not with one that was bad already
                return dr
                    .sheet()
                    .and_then(|s| s.views.last())
                    .and_then(|v| v.error.clone());
            }
            if let Some(asm) = &scene.assembly {
                // the one being made is the last; the one being changed keeps its number
                let edited = d.editing.as_ref().map(|(id, _)| *id);
                return asm
                    .constraints
                    .iter()
                    .rfind(|c| edited.is_none_or(|id| id == c.id))
                    .and_then(|c| c.error.clone())
                    .filter(|_| d.spec.command == "assembly.constrain")
                    .or_else(|| (!asm.report.ok).then(|| asm.report.message.clone()));
            }
            let id = d
                .editing
                .as_ref()
                .map(|(id, _)| *id)
                .or_else(|| scene.features.last().map(|f| f.id));
            scene
                .features
                .iter()
                .find(|f| Some(f.id) == id)
                .and_then(|f| f.error.clone())
        });
        match p.scene.filter(|_| broken.is_none()) {
            Some(scene) => {
                d.error = None;
                d.showing = true;
                if let Some(doc) = self.docs.get_mut(self.active) {
                    // a work plane, axis, point or system being made is drawn as it will be
                    let edited = d.editing.as_ref().map(|(id, _)| *id);
                    doc.sketch3d.work_preview = scene
                        .features
                        .iter()
                        .rev()
                        .find(|f| {
                            crate::workview::is_work(&f.kind)
                                && edited.is_none_or(|id| id == f.id)
                                && f.outline.is_some()
                        })
                        .filter(|f| d.spec.feature_type == f.kind)
                        .cloned();
                    match (scene.drawing, scene.cam) {
                        (Some(info), _) => doc.set_drawing_preview(*info),
                        (None, Some(pic)) => doc.cam_preview = Some(*pic),
                        // the halves of a mould round the part: the cavity see-through
                        (None, None) if d.spec.feature_type == "mould_split" => {
                            doc.set_mould_preview(scene.bodies);
                        }
                        (None, None) => doc.set_preview(scene.bodies),
                    }
                }
            }
            None => {
                let e = &p.answer["error"];
                d.error = Some(broken.unwrap_or_else(|| {
                    e["message"]
                        .as_str()
                        .or(e["code"].as_str())
                        .unwrap_or("The session could not try it.")
                        .to_owned()
                }));
                // what is shown stays as the real part, not a stale preview
                d.showing = false;
                if let Some(doc) = self.docs.get_mut(self.active) {
                    doc.clear_preview();
                }
            }
        }
    }

    /// The hint a dialog puts in the status line while it is open goes when the dialog does (Cancel,
    /// another document, or the window of an assembly operation closing), so that it does not
    /// stay and say "fill in the fields" about a window that is not there.
    fn drop_stale_dialog_hint(&mut self) {
        let part_hint = (self.status.ends_with(FILL_IN_HINT)
            || self.status.ends_with(FILL_IN_HINT_SHEET))
            && self.dialog.is_none();
        let ops_hint = self.status.ends_with(crate::assemblyops::FILL_IN_HINT)
            && self.ops.win.is_none()
            && self.dialog.is_none();
        if part_hint || ops_hint {
            self.status.clear();
        }
    }

    /// Close the dialog. With `commit` the command is given for real.
    pub fn feature_dialog_close(&mut self, commit: bool) {
        let Some(d) = self.dialog.take() else {
            return;
        };
        if let Some(doc) = self.docs.get_mut(self.active) {
            doc.clear_preview();
        }
        if !commit {
            return;
        }
        let Some(live) = &self.live else {
            return;
        };
        match &d.editing {
            None => match featuredlg::args(d.spec, &d.values) {
                Ok(args) => {
                    // a cut that may remove nothing is measured before and after
                    let cuts = d.spec.feature_type == "extrude"
                        && matches!(args["operation"].as_str(), Some("cut" | "intersect"));
                    let doc = self.docs.get(self.active).and_then(|x| x.id.clone());
                    if let (true, Some(doc)) = (cuts, doc) {
                        live.command("part.measure", json!({"doc": doc}));
                        self.cut_watch = Some(CutWatch {
                            doc,
                            args,
                            before: None,
                            done: false,
                        });
                        self.status = format!("{}...", d.spec.button);
                        return;
                    }
                    live.command(d.spec.command, args);
                    self.status = format!("{}...", d.spec.button);
                }
                Err(why) => self.status = why,
            },
            // a constraint of an assembly being changed (asmconstraint.rs)
            Some((id, feature)) if crate::asmconstraint::edits(d.spec) => {
                match crate::asmconstraint::request(d.spec, &d.values, *id, feature) {
                    Ok(args) => {
                        live.command("assembly.set_constraint", args);
                        self.status = format!("{}...", d.spec.button);
                    }
                    Err(why) => self.status = why,
                }
            }
            Some((id, feature)) => match featuredlg::changes(d.spec, &d.values, feature) {
                Ok(set) => {
                    live.command("feature.update", json!({"feature": id, "set": set}));
                    self.status = format!("{}...", d.spec.button);
                }
                Err(why) => self.status = why,
            },
        }
    }

    /// The command to try, for the values as they are now.
    fn dialog_request(d: &FeatureDialog) -> Result<(String, Value), String> {
        match &d.editing {
            None => featuredlg::args(d.spec, &d.values).map(|a| (d.spec.command.to_owned(), a)),
            Some((id, feature)) if crate::asmconstraint::edits(d.spec) => {
                crate::asmconstraint::request(d.spec, &d.values, *id, feature)
                    .map(|a| ("assembly.set_constraint".to_owned(), a))
            }
            Some((id, feature)) => featuredlg::changes(d.spec, &d.values, feature).map(|set| {
                (
                    "feature.update".to_owned(),
                    json!({"feature": id, "set": set}),
                )
            }),
        }
    }

    /// The dialog window.
    pub fn feature_dialog_ui(&mut self, ctx: &egui::Context) {
        self.drop_stale_dialog_hint();
        if self.dialog.is_none() {
            self.dialog_doc = None;
            return;
        }
        // a dialog belongs to the document it was opened on: showing another closes it
        let now = if self.home {
            None
        } else {
            self.docs.get(self.active).and_then(|d| d.id.clone())
        };
        match (&self.dialog_doc, &now) {
            (None, Some(_)) => self.dialog_doc.clone_from(&now),
            (Some(was), Some(is)) if was != is => {
                let was = was.clone();
                if let Some(old) = self
                    .docs
                    .iter_mut()
                    .find(|d| d.id.as_deref() == Some(was.as_str()))
                {
                    old.clear_preview();
                }
                self.dialog = None;
                self.dialog_doc = None;
                return;
            }
            _ => {}
        }
        let Some(mut d) = self.dialog.take() else {
            return;
        };
        let a = self.active;
        let components: Vec<String> = self
            .docs
            .get(a)
            .and_then(|d| d.assembly.as_ref())
            .map(|i| i.components.iter().map(|c| c.name.clone()).collect())
            .unwrap_or_default();
        let side = self.docs.get(a).and_then(|d| {
            let (body, el) = d.selected?;
            let name = d.body(body)?.name.clone();
            match el? {
                sf_viewport::Element::Face(k) => {
                    Some(json!({"occurrence": name, "face": {"index": k}}))
                }
                sf_viewport::Element::Edge(k) => {
                    Some(json!({"occurrence": name, "edge": {"index": k}}))
                }
            }
        });
        let files: Vec<(String, String)> = self
            .docs
            .iter()
            .filter(|d| {
                matches!(
                    d.session_kind,
                    Some(sf_core::model::DocKind::Part | sf_core::model::DocKind::Assembly)
                )
            })
            .filter_map(|d| match (&d.path, &d.id) {
                (Some(path), _) => Some((d.title.clone(), path.clone())),
                // open and not saved yet: a drawing shows a copy of it, by its session id
                (None, Some(id)) => Some((
                    format!("{} (not saved)", d.title),
                    format!("open:{id}|{}", d.title),
                )),
                (None, None) => None,
            })
            .collect();
        let views: Vec<(i64, String)> = self
            .docs
            .get(a)
            .and_then(|d| d.drawing_preview.as_ref().or(d.drawing.as_ref()))
            .and_then(|i| i.sheet())
            .map(|s| s.views.iter().map(|v| (v.id, v.label.clone())).collect())
            .unwrap_or_default();
        let (sketches, space_sketches, features, selected_edge, selected_face) =
            match self.docs.get(a) {
                Some(doc) => (
                    doc.features
                        .iter()
                        .filter(|f| f.kind == "sketch")
                        .map(|f| (f.id, f.name.clone()))
                        .collect::<Vec<_>>(),
                    doc.features
                        .iter()
                        .filter(|f| f.kind == "space_sketch")
                        .map(|f| (f.id, f.name.clone()))
                        .collect::<Vec<_>>(),
                    doc.features
                        .iter()
                        .map(|f| (f.id, f.name.clone()))
                        .collect::<Vec<_>>(),
                    doc.selected_edge_points(),
                    doc.selected_face_points(),
                ),
                None => (vec![], vec![], vec![], vec![], vec![]),
            };
        // the bodies of the part, and those a combine in the window already names
        let mut bodies: Vec<String> = self
            .docs
            .get(a)
            .map(|doc| doc.solids().map(|b| b.name.clone()).collect())
            .unwrap_or_default();
        for key in ["target", "tools"] {
            let named: Vec<String> = match d.values.get(key) {
                Some(Value::String(n)) => vec![n.clone()],
                Some(Value::Array(l)) => l
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect(),
                _ => Vec::new(),
            };
            if d.spec.feature_type == "combine" {
                for n in named {
                    if !bodies.contains(&n) {
                        bodies.push(n);
                    }
                }
            }
        }
        // A cut from a sketch on a face goes into the part: the sketch looks at the face from
        // outside, so the direction is turned for the person (the box stays theirs to untick).
        let mut into_part = false;
        if d.spec.feature_type == "extrude" && d.editing.is_none() {
            let on_face = d
                .values
                .get("sketch_id")
                .and_then(Value::as_i64)
                .is_some_and(|id| {
                    self.docs
                        .get(a)
                        .is_some_and(|x| x.features.iter().any(|f| f.id == id && f.on_face))
                });
            let cuts = matches!(
                d.values.get("operation").and_then(Value::as_str),
                Some("cut" | "intersect")
            );
            into_part = on_face && cuts;
            let was = d.values.get(AUTO_REVERSED).and_then(Value::as_bool) == Some(true);
            if into_part != was {
                d.values.insert(AUTO_REVERSED.into(), json!(into_part));
                d.values.insert("reversed".into(), json!(into_part));
            }
        }
        // a loft between sketches that cross says so before it is made
        let warning = (d.spec.feature_type == "loft")
            .then(|| {
                let chosen: Vec<i64> = d
                    .values
                    .get("sections")
                    .and_then(Value::as_array)
                    .map(|l| l.iter().filter_map(Value::as_i64).collect())
                    .unwrap_or_default();
                let planes: Vec<featuredlg::PlaneOf> = chosen
                    .iter()
                    .filter_map(|id| {
                        self.docs
                            .get(a)?
                            .features
                            .iter()
                            .find(|f| f.id == *id)
                            .and_then(|f| f.plane)
                    })
                    .collect();
                featuredlg::loft_warning(&planes)
            })
            .flatten();
        let work_names = self
            .docs
            .get(a)
            .map(|doc| crate::workui::WorkNames::from_features(&doc.features))
            .unwrap_or_default();
        let templates: Vec<Value> = self.templates.clone();
        let param_names = self
            .docs
            .get(a)
            .map(|doc| crate::params::choices(&doc.params))
            .unwrap_or_default();
        let mut title = d.spec.button.to_owned();
        if d.editing.is_some() {
            title = format!("{title} (change)");
        }
        let owners = crate::datumpick::owners(self.docs.get(a).and_then(|d| d.assembly.as_ref()));
        let choices = Choices {
            views: &views,
            sketches: &sketches,
            space_sketches: &space_sketches,
            features: &features,
            selected_edge: &selected_edge,
            selected_face: &selected_face,
            components: &components,
            bodies: &bodies,
            side: side.as_ref(),
            owners: &owners,
            feature_type: d.spec.feature_type,
            files: &files,
            work: &work_names,
            templates: &templates,
            params: &param_names,
        };
        // the fields keep the height of the tallest set the window can show
        let line = ctx.global_style().spacing.interact_size.y;
        let gap = ctx.global_style().spacing.item_spacing.y;
        let opening = !d.layout.measured;
        if opening {
            d.layout.measured = true;
            d.layout.heights = measure_fields(ctx, d.spec, &d.values, &choices);
        }
        // (the window opens where its tallest set of fields fits, under the view cube when there
        // is room: a window pushed up to fit would move under the pointer as it opens. What the
        // fields may keep for themselves is the room under its top, less the title, the buttons
        // and the lines under them.)
        // (the view; in the floating layout what the open cards and the document tabs leave of
        // it, so the window is never pushed up over the cube by the tabs' card)
        let area = self.scrolling_room();
        let floating = self.layout == crate::theme::Layout::Floating;
        let tallest_of = |l: &mut DialogLayout| {
            let fields = featuredlg::visible(d.spec, &d.values);
            l.fields_height(d.spec, line, gap, &fields, f32::INFINITY)
        };
        let mut tallest = tallest_of(&mut d.layout);
        if opening && tallest + DIALOG_CHROME > area.height() {
            // too tall for the room with headings: without them (they are not worth a scroll)
            d.layout.no_heads = true;
            tallest = tallest_of(&mut d.layout);
        }
        let (window, top) = self.at_view_right_scrolling(
            ctx,
            egui::Window::new(title.clone()),
            egui::Id::new(DIALOG_WINDOW),
            tallest + DIALOG_CHROME,
            opening,
        );
        // the purpose line under the title gives way when the dialog at its tallest is taller
        // than the room (a short view): its fields keep the room. Decided as it opens, so the
        // fields and the buttons do not move afterwards.
        // (held under the view cube, flush right, and taller than the room left there: the
        // fields scroll in that room, down to two lines of them, and the purpose line gives way,
        // so the title, the first field and the buttons stay clear of the cube)
        let held = top >= crate::dialogplace::UNDER_CUBE - 0.5
            && tallest + DIALOG_CHROME > area.height() - top;
        let by_hand = dialogshell::moved_by_hand(ctx, egui::Id::new(DIALOG_WINDOW));
        let least = if held || by_hand {
            2.0 * line + gap
        } else {
            120.0
        };
        if opening {
            d.layout.compact = tallest + DIALOG_CHROME > area.height() || held;
        }
        // (more air between the fields, where the dialog at its tallest still fits with it)
        if opening {
            let n = featuredlg::visible(d.spec, &d.values).len() as f32;
            let airy = tallest + n * AIR + DIALOG_CHROME <= area.height() - top.max(0.0);
            d.layout.air = if airy { AIR } else { 0.0 };
        }
        let air = d.layout.air;
        let gap = gap + air;
        let purpose = dialogshell::purpose_of(d.spec.button).filter(|_| !d.layout.compact);
        let head = dialogshell::Head::new(&title).purpose(purpose);
        let room_cap = (area.height() - top - DIALOG_CHROME).max(least);
        let mut ok = false;
        let mut cancel = false;
        let mut refresh: Option<i64> = None;
        let mut browse: Option<&'static str> = None;
        let mut note_now = false;
        let window = window.resizable(false);
        dialogshell::show(ctx, egui::Id::new(DIALOG_WINDOW), window, &head, |ui| {
            ui.set_min_width(300.0);
            let fields = featuredlg::visible(d.spec, &d.values);
            let room = d.layout.fields_height(d.spec, line, gap, &fields, room_cap);
            // what the view has under the fields, less what stands under them (the footer with
            // OK and Cancel, the notes as tall as they were last, a line at least, the margin)
            let under = {
                let sp = ui.spacing();
                dialogshell::footer_height(ui)
                    + if held {
                        3.0 * ui.text_style_height(&egui::TextStyle::Body)
                    } else {
                        d.layout
                            .notes
                            .max(ui.text_style_height(&egui::TextStyle::Body))
                    }
                    + 2.0 * sp.item_spacing.y
                    + sp.window_margin.bottomf()
            };
            // (held under the cube: from where the window is put, not where egui laid it out in
            // the frame it opens, when it is still as tall as the dialog before it)
            let at = if held {
                area.top()
                    + top
                    + ui.spacing().window_margin.topf()
                    + ui.visuals().window_stroke.width
                    + (ui.cursor().top() - ui.max_rect().top())
            } else {
                ui.cursor().top()
            };
            let left = (area.bottom() - at - under).max(least);
            // the fields shown now (as tall as they were last drawn, a line for one not drawn
            // yet); the room kept for others that may come is given up first when the view is short
            let now: f32 = fields
                .iter()
                .map(|f| d.layout.heights.get(f.key).copied().unwrap_or(line))
                .sum::<f32>()
                + gap * fields.len().saturating_sub(1) as f32
                + if d.layout.no_heads {
                    0
                } else {
                    section_heads(d.spec, &fields).iter().flatten().count()
                } as f32
                    * (d.layout
                        .heights
                        .get(HEAD_KEY)
                        .copied()
                        .unwrap_or(1.5 * line)
                        + gap);
            let scroll = now > left + 0.5;
            // (the classic layout keeps room for the tallest set of fields, so OK and Cancel do
            // not move as fields come; the floating layout has no empty tail under its fields,
            // run 6: about 180 px under the Hole dialog's at 1280x720)
            // (nor where the room kept would be a large hole under the fields: Extrude's other
            // extents bring several fields, and kept empty room for them was a fifth of it)
            let hole =
                d.spec.feature_type == "extrude" && room.min(left.max(now)) - now > 4.0 * line;
            let keep = if scroll {
                room
            } else if floating || hole {
                now.min(room)
            } else {
                room.min(left.max(now))
            };
            let draw = |ui: &mut egui::Ui| {
                ui.set_min_height(keep);
                let heads = if d.layout.no_heads {
                    vec![None; fields.len()]
                } else {
                    section_heads(d.spec, &fields)
                };
                for (i, (fs, head)) in fields.iter().copied().zip(heads).enumerate() {
                    if i > 0 {
                        ui.add_space(air);
                    }
                    if let Some(h) = head {
                        ui.scope(|ui| dialogshell::section(ui, h));
                    }
                    let scoped = ui.scope(|ui| field_ui(ui, fs, &mut d.values, &choices));
                    // a field with its own tooltip (`field:<kind of feature>.<field>`)
                    let tip_key = format!("field:{}.{}", d.spec.feature_type, fs.key);
                    if crate::tips::tip(&tip_key).is_some() {
                        let id = ui.id().with(&tip_key);
                        let r = ui.interact(scoped.response.rect, id, egui::Sense::hover());
                        crate::tips::on(r, &tip_key, fs.label, None);
                    }
                    d.layout
                        .heights
                        .insert(fs.key, scoped.response.rect.height());
                    if let Some(Ask::Browse(key)) = scoped.inner {
                        browse = Some(key);
                    }
                }
            };
            if scroll {
                // the fields shown now are taller than the view has room for (a dialog with
                // many fields in a short view): they scroll, so OK and Cancel stay in the view
                // (egui clips what reaches under it, and they could not be clicked)
                // (a dialog that opens starts at its first field, wherever the one before it
                // was scrolled to: the scrolled part has the same id)
                // (across the whole width of the dialog, so the wheel scrolls it wherever the
                // pointer is over it and the bar is at its right edge: run 6, the Loft dialog's
                // right 55 px took no wheel)
                let mut area = egui::ScrollArea::vertical()
                    .id_salt("feature-dialog-fields")
                    .auto_shrink([false, true])
                    .max_height(left)
                    .min_scrolled_height(left);
                if opening {
                    area = area.vertical_scroll_offset(0.0);
                }
                area.show(ui, draw);
            } else {
                ui.scope(draw);
            }
            if d.spec.feature_type == "derived"
                && let Some((id, _)) = &d.editing
            {
                let b = ui.button("Refresh from the file");
                b.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, true, "Refresh from the file")
                });
                if crate::tips::on(b, "dialog:Refresh derived", "Refresh from the file", None)
                    .clicked()
                {
                    refresh = Some(*id);
                }
            }
            let can = d.missing.is_none() && d.error.is_none();
            let pressed =
                dialogshell::ok_cancel(ui, can, d.missing.as_deref().or(d.error.as_deref()));
            ok |= pressed.ok;
            cancel |= pressed.cancel;
            let notes_from = ui.cursor().top();
            // (what is said about the values stands under the buttons: it is one line or
            // three, and it comes and goes with the preview, so it must not push OK about)
            if into_part {
                ui.label(
                    RichText::new(
                        "The sketch is on a face, so the cut goes into the part. \
                             Turn Flipped off to cut outwards.",
                    )
                    .weak(),
                );
            }
            if let Some(w) = &warning {
                ui.label(RichText::new(w).color(crate::theme::tokens_of(ui).warning));
            }
            if let Some(e) = &d.error {
                ui.label(RichText::new(e).color(crate::theme::tokens_of(ui).danger));
            } else if let Some(m) = &d.missing {
                ui.label(RichText::new(m).weak());
            } else if let Some(t) = d.inflight_since {
                // a slow try is said: the view keeps the part (and the last result) meanwhile
                let waited = t.elapsed();
                if waited >= PREVIEW_NOTE_AFTER {
                    ui.label(RichText::new(PREVIEW_NOTE).weak());
                    note_now = true;
                } else {
                    ctx.request_repaint_after(PREVIEW_NOTE_AFTER - waited);
                }
            }
            let notes = (ui.cursor().top() - notes_from).max(0.0);
            if (notes - d.layout.notes).abs() > 0.5 {
                d.layout.notes = notes;
                ctx.request_repaint();
            }
        });
        // the window grows to hold the note only on the frame after the one it comes in, so
        // that frame would show it cut under the buttons (run 3): it is laid out again unshown
        let note_id = egui::Id::new("feature-dialog-preview-note");
        let note_before = ctx.data(|m| m.get_temp::<bool>(note_id)).unwrap_or(false);
        if note_now != note_before {
            ctx.data_mut(|m| m.insert_temp(note_id, note_now));
            if note_now {
                ctx.request_discard("the preview note came: the dialog grows to hold it");
            }
        }
        if let Some(id) = refresh
            && let Some(l) = &self.live
        {
            l.command("part.derive_refresh", json!({"feature": id}));
            self.status = "Derived part: reading the source again...".into();
        }
        if let Some(key) = browse {
            self.browse_key = Some(key.to_owned());
            self.ask_file(crate::files::Purpose::Model);
        }
        // the Variant dialog asks which variants the chosen part has, when the part changes
        if d.spec.command == "assembly.set_variant"
            && let Some(occ) = d
                .values
                .get("occurrence")
                .and_then(Value::as_str)
                .map(str::to_owned)
            && d.values.get("_asked").and_then(Value::as_str) != Some(occ.as_str())
            && let Some(live) = self.live.as_ref()
        {
            d.values.insert("_asked".into(), json!(occ));
            d.values.insert("_variants".into(), json!([]));
            let mut args = json!({"occurrence": occ});
            if let Some(doc) = self.docs.get(a).and_then(|x| x.id.clone()) {
                args["doc"] = json!(doc);
            }
            live.command("assembly.variants", args);
        }
        // the sizes of a standard part, when the part (or the kind) chosen changes
        if let Some(live) = self.live.as_ref() {
            crate::asmstandard::ask(&mut d, live, self.docs.get(a).and_then(|x| x.id.clone()));
        }
        // try the command again when the values have changed: at once, also while an older try is
        // out (the older one is then not waited for: see `Live::preview_newest`)
        let request = Self::dialog_request(&d);
        match &request {
            Ok((_, args)) => {
                d.missing = {
                    let _ = args;
                    None
                }
            }
            Err(why) => {
                d.missing = Some(why.clone());
                d.error = None;
            }
        }
        if let (Ok((name, args)), Some(live), Some(doc)) = (
            &request,
            self.live.as_ref(),
            self.docs.get(a).and_then(|x| x.id.clone()),
        ) && d.asked.as_ref() != Some(args)
            // saving a template writes a file, which a try could not take back
            && d.spec.feature_type != "template_save"
        {
            d.asked = Some(args.clone());
            // (the note "Computing preview..." counts from the first try still unanswered)
            if !d.inflight {
                d.inflight_since = Some(std::time::Instant::now());
            }
            d.inflight = true;
            d.token = {
                self.preview_token += 1;
                self.preview_token
            };
            live.preview_newest(d.token, &doc, name, args.clone());
        }
        self.dialog = Some(d);
        if ok {
            self.feature_dialog_close(true);
        } else if cancel {
            self.feature_dialog_close(false);
        }
    }
}

/// One field of a dialog.
/// What a field can choose from: the sketches and features of the part, the components of the
/// assembly, and what is selected in the view.
struct Choices<'a> {
    views: &'a [(i64, String)],
    sketches: &'a [(i64, String)],
    /// The 3D sketches of the part (offered by the fields that take either kind).
    space_sketches: &'a [(i64, String)],
    features: &'a [(i64, String)],
    /// Places on the edges and faces selected in the view, the one selected last at the end.
    selected_edge: &'a [[f64; 3]],
    selected_face: &'a [[f64; 3]],
    components: &'a [String],
    /// The names of the bodies of the part.
    bodies: &'a [String],
    side: Option<&'a Value>,
    /// The components a constraint can hold, with the work geometry of each.
    owners: &'a [(String, Vec<String>)],
    /// The kind of thing the dialog makes.
    feature_type: &'a str,
    /// The documents that are open and have a file: (name, path).
    files: &'a [(String, String)],
    /// The work planes, axes, points and coordinate systems of the part.
    work: &'a crate::workui::WorkNames,
    /// The templates of the library (the answer of `feature.template_list`).
    templates: &'a [Value],
    /// The parameters a number field can take.
    params: &'a [(String, String)],
}

/// Something a field asks of the window round it.
enum Ask {
    /// The file chooser, for this field.
    Browse(&'static str),
}

fn field_ui(
    ui: &mut egui::Ui,
    fs: &featuredlg::FieldSpec,
    values: &mut Values,
    env: &Choices,
) -> Option<Ask> {
    let label = fs.label;
    let Choices {
        views,
        sketches,
        space_sketches,
        features,
        selected_edge,
        selected_face,
        components,
        bodies,
        side,
        owners,
        feature_type,
        files,
        work,
        templates,
        params,
    } = *env;
    match fs.kind {
        FieldKind::Template => {
            crate::templateui::field(ui, fs, values, templates, &work.planes, selected_face);
        }
        FieldKind::Sketch | FieldKind::SketchOrSpace => {
            let cur = values.get(fs.key).and_then(Value::as_i64);
            let spaces: &[(i64, String)] = if fs.kind == FieldKind::SketchOrSpace {
                space_sketches
            } else {
                &[]
            };
            let shown = sketches
                .iter()
                .chain(spaces)
                .find(|(id, _)| Some(*id) == cur)
                .map_or_else(|| "(none)".to_owned(), |(_, n)| n.clone());
            ui.horizontal(|ui| {
                ui.label(label);
                crate::featureui::combo(ui, label, fs.key, shown, |ui| {
                    for (id, name) in sketches.iter().chain(spaces) {
                        if ui.selectable_label(cur == Some(*id), name).clicked() {
                            values.insert(fs.key.to_owned(), json!(id));
                        }
                    }
                });
            });
        }
        FieldKind::Body => {
            let cur = values
                .get(fs.key)
                .and_then(Value::as_str)
                .unwrap_or("(none)")
                .to_owned();
            ui.horizontal(|ui| {
                ui.label(label);
                crate::featureui::combo(ui, label, fs.key, cur.clone(), |ui| {
                    for name in bodies {
                        if ui.selectable_label(cur == *name, name).clicked() {
                            values.insert(fs.key.to_owned(), json!(name));
                        }
                    }
                });
            });
        }
        FieldKind::Bodies => {
            ui.label(label);
            let mut chosen: Vec<String> = values
                .get(fs.key)
                .and_then(Value::as_array)
                .map(|l| {
                    l.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            for name in bodies {
                let mut on = chosen.contains(name);
                let r = crate::theme::paint::checkbox(ui, &mut on, name);
                r.widget_info(|| {
                    WidgetInfo::selected(WidgetType::Checkbox, true, on, format!("{label}: {name}"))
                });
                if r.changed() {
                    if on {
                        chosen.push(name.clone());
                    } else {
                        chosen.retain(|c| c != name);
                    }
                    values.insert(fs.key.to_owned(), json!(chosen));
                }
            }
        }
        FieldKind::Sketches | FieldKind::Features => {
            if fs.kind == FieldKind::Features && values.contains_key("source") {
                source_switch(ui, label, values, "faces", "Pick faces instead");
            } else {
                ui.label(label);
            }
            let list = if fs.kind == FieldKind::Sketches {
                sketches
            } else {
                features
            };
            let mut chosen: Vec<i64> = values
                .get(fs.key)
                .and_then(Value::as_array)
                .map(|l| l.iter().filter_map(Value::as_i64).collect())
                .unwrap_or_default();
            for (id, name) in list {
                let mut on = chosen.contains(id);
                let r = crate::theme::paint::checkbox(ui, &mut on, name);
                r.widget_info(|| {
                    WidgetInfo::selected(WidgetType::Checkbox, true, on, format!("{label}: {name}"))
                });
                if r.changed() {
                    if on {
                        chosen.push(*id);
                    } else {
                        chosen.retain(|c| c != id);
                    }
                    values.insert(fs.key.to_owned(), json!(chosen));
                }
            }
        }
        FieldKind::Expr(_) => {
            ui.horizontal(|ui| {
                // the unit goes into the field ("Depth" and "mm" in the box); the name a screen
                // reader (and a test) finds it by stays the whole label
                let (shown, unit) = split_unit(label);
                ui.label(shown.as_ref());
                let mut text = values
                    .get(fs.key)
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let te =
                    egui::TextEdit::singleline(&mut text).desired_width(90.0 + unit_room(ui, unit));
                let r = crate::theme::paint::field(ui, te, unit);
                r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, label));
                let typed = r.changed();
                if crate::exprfield::track(ui, &r, &mut text) || typed {
                    values.insert(fs.key.to_owned(), json!(text));
                }
                crate::exprfield::list(ui, &r, label, params);
                if crate::exprfield::complete(ui, &r, &mut text, params) {
                    values.insert(fs.key.to_owned(), json!(text));
                }
            });
            // the plane window's Distance has a slider under it as well
            if fs.key == "offset" && label == "Distance (mm)" {
                crate::dialogicons::distance_slider(ui, fs.key, values);
            }
        }
        FieldKind::Thread => {
            let cur = values
                .get(fs.key)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            // the family is the chosen thread's, or the one last picked (kept with the values, and
            // never sent: only the fields of the command are)
            let memo = format!("{}_family", fs.key);
            let family = sf_standards::Thread::find(&cur)
                .map(|t| t.family)
                .or_else(|| {
                    let name = values.get(&memo).and_then(Value::as_str)?;
                    sf_standards::Thread::all()
                        .into_iter()
                        .map(|t| t.family)
                        .find(|f| f.label() == name)
                });
            ui.label(label);
            ui.horizontal(|ui| {
                ui.label("Kind");
                combo(
                    ui,
                    &format!("{label}: kind"),
                    (fs.key, "kind"),
                    family.map_or("(none)".to_owned(), |f| f.label().to_owned()),
                    |ui| {
                        if ui.selectable_label(family.is_none(), "(none)").clicked() {
                            values.insert(fs.key.to_owned(), json!(""));
                            values.remove(&memo);
                        }
                        let mut seen = Vec::new();
                        for t in sf_standards::Thread::all() {
                            if seen.contains(&t.family) {
                                continue;
                            }
                            seen.push(t.family);
                            if ui
                                .selectable_label(family == Some(t.family), t.family.label())
                                .clicked()
                            {
                                values.insert(memo.clone(), json!(t.family.label()));
                                // another kind has other sizes: the one chosen no longer fits
                                values.insert(fs.key.to_owned(), json!(""));
                            }
                        }
                    },
                );
            });
            if let Some(family) = family {
                ui.horizontal(|ui| {
                    ui.label("Size");
                    combo(
                        ui,
                        &format!("{label}: size"),
                        (fs.key, "size"),
                        if cur.is_empty() {
                            "choose".to_owned()
                        } else {
                            cur.clone()
                        },
                        |ui| {
                            for t in sf_standards::Thread::of(family) {
                                if ui
                                    .selectable_label(cur == t.designation, &t.designation)
                                    .clicked()
                                {
                                    values.insert(fs.key.to_owned(), json!(t.designation));
                                }
                            }
                        },
                    );
                });
            }
        }
        // the variants of a placed part: a list when its family table is known, else free text
        FieldKind::Text
            if fs.key == "variant"
                && values
                    .get("_variants")
                    .and_then(Value::as_array)
                    .is_some_and(|l| !l.is_empty()) =>
        {
            let cur = values
                .get(fs.key)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let names: Vec<String> = values
                .get("_variants")
                .and_then(Value::as_array)
                .map(|l| {
                    l.iter()
                        .filter_map(|v| v.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            ui.horizontal(|ui| {
                ui.label(label);
                let shown = if cur.is_empty() {
                    "(the part as its file has it)".to_owned()
                } else {
                    cur.clone()
                };
                crate::featureui::combo(ui, label, fs.key, shown, |ui| {
                    if ui
                        .selectable_label(cur.is_empty(), "(the part as its file has it)")
                        .clicked()
                    {
                        values.insert(fs.key.to_owned(), json!(""));
                    }
                    for n in &names {
                        if ui.selectable_label(&cur == n, n).clicked() {
                            values.insert(fs.key.to_owned(), json!(n));
                        }
                    }
                });
            });
        }
        // the sizes and kinds of a standard part: a list once the session has said them
        FieldKind::Text
            if crate::asmstandard::list_key(fs.key)
                .and_then(|k| values.get(k))
                .and_then(Value::as_array)
                .is_some_and(|l| !l.is_empty()) =>
        {
            let cur = values
                .get(fs.key)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let items: Vec<(String, String)> = crate::asmstandard::list_key(fs.key)
                .and_then(|k| values.get(k))
                .and_then(Value::as_array)
                .map(|l| {
                    l.iter()
                        .filter_map(|v| match v {
                            Value::String(s) => Some((s.clone(), s.clone())),
                            o => Some((
                                o["value"].as_str()?.to_owned(),
                                o["label"].as_str()?.to_owned(),
                            )),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let blank = if fs.key == "kind" {
                "(the kind it is)"
            } else {
                "(the size it is)"
            };
            ui.horizontal(|ui| {
                ui.label(label);
                let shown = items
                    .iter()
                    .find(|(v, _)| *v == cur)
                    .map_or_else(|| blank.to_owned(), |(_, l)| l.clone());
                crate::featureui::combo(ui, label, fs.key, shown, |ui| {
                    if ui.selectable_label(cur.is_empty(), blank).clicked() {
                        values.insert(fs.key.to_owned(), json!(""));
                    }
                    for (v, l) in &items {
                        if ui.selectable_label(&cur == v, l).clicked() {
                            values.insert(fs.key.to_owned(), json!(v));
                        }
                    }
                });
            });
        }
        FieldKind::Text => {
            ui.horizontal(|ui| {
                ui.label(label);
                let mut text = values
                    .get(fs.key)
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(150.0));
                r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, label));
                if r.changed() {
                    values.insert(fs.key.to_owned(), json!(text));
                }
            });
        }
        FieldKind::Choice(options)
            if options == featuredlg::OPERATION || options == featuredlg::OPERATION_NEW =>
        {
            crate::dialogicons::operation_row(ui, label, fs.key, options, values);
        }
        FieldKind::Check(_) if fs.key == "reversed" && values.contains_key("extent") => {
            crate::dialogicons::direction_row(ui, label, values);
        }
        FieldKind::Choice(options) => {
            let cur = values
                .get(fs.key)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let shown = options
                .iter()
                .find(|(v, _)| *v == cur)
                .map_or(cur.clone(), |(_, l)| (*l).to_owned());
            ui.horizontal(|ui| {
                ui.label(label);
                crate::featureui::combo(ui, label, fs.key, shown, |ui| {
                    for (v, l) in options {
                        if ui.selectable_label(cur == *v, *l).clicked() {
                            values.insert(fs.key.to_owned(), json!(v));
                        }
                    }
                });
            });
        }
        FieldKind::Check(_) => {
            let mut on = values.get(fs.key).and_then(Value::as_bool).unwrap_or(false);
            let r = crate::theme::paint::checkbox(ui, &mut on, label);
            r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, label));
            if r.changed() {
                values.insert(fs.key.to_owned(), json!(on));
            }
        }
        FieldKind::View => {
            let cur = values.get(fs.key).and_then(Value::as_i64);
            let shown = views
                .iter()
                .find(|(id, _)| Some(*id) == cur)
                .map_or_else(|| "(none)".to_owned(), |(_, n)| n.clone());
            ui.horizontal(|ui| {
                ui.label(label);
                crate::featureui::combo(ui, label, fs.key, shown, |ui| {
                    for (id, name) in views {
                        if ui.selectable_label(cur == Some(*id), name).clicked() {
                            values.insert(fs.key.to_owned(), json!(id));
                        }
                    }
                });
            });
        }
        FieldKind::Code => {
            ui.label(label);
            let mut text = values
                .get(fs.key)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let r = ui.add(
                egui::TextEdit::multiline(&mut text)
                    .code_editor()
                    .desired_rows(10)
                    .desired_width(f32::INFINITY),
            );
            r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, label));
            if r.changed() {
                values.insert(fs.key.to_owned(), json!(text));
            }
        }
        FieldKind::OptNumber => {
            ui.horizontal(|ui| {
                let (shown, unit) = split_unit(label);
                ui.label(shown.as_ref());
                let mut text = values
                    .get(fs.key)
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let te =
                    egui::TextEdit::singleline(&mut text).desired_width(70.0 + unit_room(ui, unit));
                let r = crate::theme::paint::field(ui, te, unit);
                r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, label));
                if r.changed() {
                    values.insert(fs.key.to_owned(), json!(text));
                }
            });
        }
        FieldKind::Numbers(n) => {
            ui.label(label);
            let mut parts: Vec<String> = values
                .get(fs.key)
                .and_then(Value::as_array)
                .map(|l| {
                    l.iter()
                        .map(|x| x.as_str().unwrap_or("").to_owned())
                        .collect()
                })
                .unwrap_or_default();
            parts.resize(n, String::new());
            ui.horizontal(|ui| {
                let mut changed = false;
                for (k, part) in parts.iter_mut().enumerate() {
                    let r = ui.add(egui::TextEdit::singleline(part).desired_width(52.0));
                    r.widget_info(|| {
                        WidgetInfo::labeled(
                            WidgetType::TextEdit,
                            true,
                            format!("{label} {}", k + 1),
                        )
                    });
                    changed |= r.changed();
                }
                if changed {
                    values.insert(fs.key.to_owned(), json!(parts));
                }
            });
        }
        FieldKind::File => {
            ui.label(label);
            let mut ask = None;
            ui.horizontal(|ui| {
                let mut text = values
                    .get(fs.key)
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(170.0));
                r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, label));
                if r.changed() {
                    values.insert(fs.key.to_owned(), json!(text));
                }
                let b = ui.button("Browse...");
                b.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, true, format!("Browse for {label}"))
                });
                if crate::tips::on(b, "dialog:Browse", "Browse...", None).clicked() {
                    ask = Some(Ask::Browse(fs.key));
                }
            });
            // the part that is open is the one most often meant: pick it from a list (a balloon
            // names a component by its file, so it is only offered the saved ones)
            let files: Vec<&(String, String)> = files
                .iter()
                .filter(|(_, p)| {
                    !matches!(fs.key, "component" | "source") || !p.starts_with("open:")
                })
                .collect();
            if !files.is_empty() {
                ui.horizontal(|ui| {
                    ui.label("or an open document");
                    let name = format!("{label}: an open document");
                    combo(ui, &name, (fs.key, "open"), "choose".to_owned(), |ui| {
                        for (title, path) in files {
                            if ui.selectable_label(false, title).clicked() {
                                values.insert(fs.key.to_owned(), json!(path));
                            }
                        }
                    });
                });
            } else {
                ui.label(RichText::new("A part is listed here once it has been saved.").weak());
            }
            return ask;
        }
        FieldKind::Component => {
            let cur = values
                .get(fs.key)
                .and_then(Value::as_str)
                .map(str::to_owned);
            ui.horizontal(|ui| {
                ui.label(label);
                crate::featureui::combo(
                    ui,
                    label,
                    fs.key,
                    cur.clone().unwrap_or_else(|| "(none)".to_owned()),
                    |ui| {
                        for c in components {
                            if ui
                                .selectable_label(cur.as_deref() == Some(c.as_str()), c)
                                .clicked()
                            {
                                values.insert(fs.key.to_owned(), json!(c));
                            }
                        }
                    },
                );
            });
        }
        FieldKind::Vec3 => {
            ui.label(label);
            let mut parts: Vec<String> = values
                .get(fs.key)
                .and_then(Value::as_array)
                .map(|l| {
                    l.iter()
                        .map(|x| x.as_str().unwrap_or("0").to_owned())
                        .collect()
                })
                .unwrap_or_else(|| vec!["0".into(); 3]);
            parts.resize(3, "0".into());
            ui.horizontal(|ui| {
                let mut changed = false;
                for (n, axis) in ["X", "Y", "Z"].iter().enumerate() {
                    ui.label(*axis);
                    let r = ui.add(egui::TextEdit::singleline(&mut parts[n]).desired_width(52.0));
                    r.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::TextEdit, true, format!("{label} {axis}"))
                    });
                    changed |= r.changed();
                }
                if changed {
                    values.insert(fs.key.to_owned(), json!(parts));
                }
            });
        }
        FieldKind::Side => {
            ui.label(label);
            let shown = values
                .get(fs.key)
                .and_then(crate::datumpick::describe)
                .unwrap_or_else(|| {
                    "None yet. Select a face or an edge in the view, then use it.".to_owned()
                });
            ui.label(RichText::new(shown).weak());
            let b = ui.add_enabled(
                side.is_some(),
                egui::Button::new("Use the selected face or edge"),
            );
            b.widget_info(|| {
                WidgetInfo::labeled(
                    WidgetType::Button,
                    side.is_some(),
                    format!("Use the selected face or edge for {label}"),
                )
            });
            let why = side
                .is_none()
                .then_some("Select a face or an edge of a component in the view first.");
            let b = crate::tips::on(
                b,
                "dialog:Use selected",
                "Use the selected face or edge",
                why,
            );
            if b.clicked()
                && let Some(s) = side
            {
                values.insert(fs.key.to_owned(), s.clone());
                values.remove(&format!("_whose_{}", fs.key));
            }
            if crate::datumpick::offered(feature_type, fs.key) {
                crate::datumpick::side_lists(ui, label, fs.key, values, owners);
            }
        }
        FieldKind::Named(which) => crate::workui::named_field(ui, fs, which, values, work),
        FieldKind::Point => crate::workui::point_field(ui, fs, values, work),
        FieldKind::Edges | FieldKind::Faces | FieldKind::Face | FieldKind::Edge => {
            let edges = matches!(fs.kind, FieldKind::Edges | FieldKind::Edge);
            let single = matches!(fs.kind, FieldKind::Face | FieldKind::Edge);
            if fs.kind == FieldKind::Faces && fs.key == "faces" && values.contains_key("source") {
                source_switch(ui, label, values, "features", "Pick features instead");
            } else {
                ui.label(label);
            }
            let list: Option<Vec<Value>> = match values.get(fs.key) {
                Some(Value::Array(l)) if single => Some(vec![Value::Array(l.clone())]),
                Some(Value::Array(l)) => Some(l.clone()),
                _ => None,
            };
            match &list {
                None => {
                    ui.label(RichText::new("As it is now. Add one to choose again.").weak());
                }
                Some(l) if l.is_empty() => {
                    ui.label(
                        RichText::new(if edges {
                            "None yet. Select an edge in the view, then add it."
                        } else {
                            "None yet. Select a face in the view, then add it."
                        })
                        .weak(),
                    );
                }
                Some(l) => {
                    for (n, p) in l.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let at = p
                                .as_array()
                                .map(|a| {
                                    a.iter()
                                        .filter_map(Value::as_f64)
                                        .map(|x| format!("{x:.1}"))
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                })
                                .unwrap_or_default();
                            ui.label(format!(
                                "{} near ({at})",
                                if edges { "Edge" } else { "Face" }
                            ));
                            let name =
                                format!("Remove {} {}", if edges { "edge" } else { "face" }, n + 1);
                            let x = ui.small_button("x");
                            x.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::Button, true, name.clone())
                            });
                            if x.clicked() {
                                if single {
                                    values.insert(fs.key.to_owned(), Value::Null);
                                } else {
                                    let mut l = l.clone();
                                    l.remove(n);
                                    values.insert(fs.key.to_owned(), json!(l));
                                }
                            }
                        });
                    }
                }
            }
            // one selected: "Add selected edge"; several: "Add selected edges", which takes them all
            let picked = if edges { selected_edge } else { selected_face };
            let several = picked.len() > 1 && !single;
            let (button, key) = match (edges, several) {
                (true, false) => ("Add selected edge", "dialog:Add selected edge"),
                (true, true) => ("Add selected edges", "dialog:Add selected edge"),
                (false, false) => ("Add selected face", "dialog:Add selected face"),
                (false, true) => ("Add selected faces", "dialog:Add selected face"),
            };
            let any = !picked.is_empty();
            let b = ui.add_enabled(any, egui::Button::new(button));
            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, any, button));
            let why = (!any).then_some(if edges {
                "Select an edge in the 3D view first."
            } else {
                "Select a face in the 3D view first."
            });
            let b = crate::tips::on(b, key, button, why);
            if b.clicked() && any {
                if single {
                    if let Some(p) = picked.last() {
                        values.insert(fs.key.to_owned(), json!(p));
                    }
                } else {
                    // every one selected that the list does not have yet
                    let mut l = list.unwrap_or_default();
                    for p in picked {
                        let p = json!(p);
                        if !l.contains(&p) {
                            l.push(p);
                        }
                    }
                    values.insert(fs.key.to_owned(), json!(l));
                }
            }
        }
    }
    None
}

/// The unit a field's label names, as it goes into the field: `"Depth (mm)"` is `Depth` with
/// `mm`, `"Angle (degrees)"` is `Angle` with `deg`, and `"Gap (mm, empty: the sheet's)"` is
/// `Gap (empty: the sheet's)` with `mm`. A label without a unit is given back as it is.
pub fn split_unit(label: &str) -> (std::borrow::Cow<'_, str>, &'static str) {
    use std::borrow::Cow;
    let Some(open) = label.rfind(" (") else {
        return (Cow::Borrowed(label), "");
    };
    let Some(inner) = label[open + 2..].strip_suffix(')') else {
        return (Cow::Borrowed(label), "");
    };
    let (first, rest) = match inner.split_once(", ") {
        Some((a, b)) => (a, Some(b)),
        None => (inner, None),
    };
    let unit = match first {
        "mm" => "mm",
        "degrees" => "deg",
        _ => return (Cow::Borrowed(label), ""),
    };
    let head = &label[..open];
    match rest {
        Some(r) => (Cow::Owned(format!("{head} ({r})")), unit),
        None => (Cow::Borrowed(head), unit),
    }
}

/// The room a unit takes inside a field (its text and the gap before it), so that the typing
/// room stays what it was without the unit.
fn unit_room(ui: &egui::Ui, unit: &str) -> f32 {
    if unit.is_empty() {
        return 0.0;
    }
    let font = egui::FontId::proportional(crate::theme::text::SMALL);
    let ink = ui.visuals().weak_text_color();
    let w = ui
        .painter()
        .layout_no_wrap(unit.to_owned(), font, ink)
        .size()
        .x;
    w + ui.spacing().item_spacing.x
}

/// The label of a pattern's list of features (or of faces) with a small button beside it that
/// switches what the pattern copies (`source`): the choice takes no row of its own, so the window
/// is no taller than it was.
fn source_switch(ui: &mut egui::Ui, label: &str, values: &mut Values, to: &str, button: &str) {
    ui.horizontal(|ui| {
        ui.label(label);
        let b = ui.small_button(button);
        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, button));
        let b = crate::tips::on(b, "field:pattern.source", button, None);
        if b.clicked() {
            values.insert("source".to_owned(), json!(to));
        }
    });
}

/// A drop-down list with a name a screen reader (and a test) can find it by: the label beside it.
pub fn combo(
    ui: &mut egui::Ui,
    label: &str,
    id: impl std::hash::Hash + std::fmt::Debug,
    selected: String,
    items: impl FnOnce(&mut egui::Ui),
) {
    let r = egui::ComboBox::from_id_salt(id)
        .selected_text(selected)
        .show_ui(ui, items);
    r.response
        .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, label));
}

#[cfg(test)]
mod section_tests {
    use super::*;

    fn spec(button: &str) -> &'static Spec {
        featuredlg::SPECS
            .iter()
            .find(|s| s.button == button)
            .expect("spec")
    }

    #[test]
    fn dialogs_with_many_fields_get_headings_over_their_groups() {
        for b in [
            "Extrude",
            "Revolve",
            "Hole",
            "Fillet",
            "Chamfer",
            "Shell",
            "Rectangular Pattern",
        ] {
            let s = spec(b);
            let all: Vec<_> = s.fields.iter().collect();
            let heads = section_heads(s, &all);
            let n = heads.iter().flatten().count();
            assert!(n >= 2, "{b} has {n} headings");
            assert!(heads[0].is_some(), "{b}: the first field has a heading");
        }
    }

    #[test]
    fn a_single_group_or_a_small_dialog_gets_no_heading() {
        let s = spec("Extrude");
        let one: Vec<_> = s.fields.iter().take(1).collect();
        assert_eq!(section_heads(s, &one), vec![None]);
        let m = spec("Mirror");
        let all: Vec<_> = m.fields.iter().collect();
        assert!(section_heads(m, &all).iter().all(Option::is_none));
    }
}
