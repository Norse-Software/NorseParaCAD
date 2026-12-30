//! The Animate window: the timeline of the document in front. An animation has a frame rate, a
//! length and tracks of keyframes (the camera of the window, a parameter, a joint, an exploded
//! view, the weight of a sculpt layer). The window asks the session for everything with the
//! `anim.*` commands (the ones an agent gives), shows what they answer, and lets the person move
//! along the timeline: *Show this time* puts the document in the state of that time, and the
//! camera of the animation becomes the camera of the 3D view.

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};
use sf_core::model::DocKind;

use crate::sculptwin::parse_number;
use crate::shell::Shell;

/// The id of the window, for tests.
pub const WINDOW: &str = "animate_window";

/// The height of the list of keys in the Animate window: fixed, with a scroll bar, so the window
/// keeps its height whatever the number of keys.
pub const TRACKS_HEIGHT: f32 = 120.0;

/// The rows of the timeline bar in view at once (more tracks scroll).
pub const BAR_ROWS: usize = 3;

/// What a track can animate: what the person reads, and the `kind` the command takes.
pub const TARGETS: &[(&str, &str)] = &[
    ("Camera", "camera"),
    ("Parameter", "parameter"),
    ("Joint", "joint"),
    ("Exploded view", "explode"),
    ("Sculpt layer weight", "sculpt_layer_weight"),
];

/// How the value moves from a key to the next: what the person reads, and the word.
pub const EASINGS: &[(&str, &str)] = &[
    ("Linear", "linear"),
    ("Slow start", "ease_in"),
    ("Slow end", "ease_out"),
    ("Slow start and end", "ease_in_out"),
    ("Jump", "step"),
];

/// Two keys closer in time than this (seconds) are the same key (as in the engine).
const TIME_EPS: f64 = 1e-6;

/// The most the timeline bar zooms in.
pub const MAX_ZOOM: f64 = 20.0;

/// A key being dragged along its track.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyDrag {
    /// The row of the track in the bar.
    pub track: usize,
    /// The target of the track, as the commands take it.
    pub target: Value,
    /// The time of the key when the drag began.
    pub from: f64,
    /// Where it would land now: on the frame grid, between its neighbours.
    pub to: f64,
}

/// The time a dragged key lands on: the pointer's time moved to the nearest frame, kept between
/// the keys on both sides (the neighbour's own time is allowed; dropping there is refused) and
/// inside the animation.
pub fn drag_time(raw: f64, fps: f64, before: f64, after: f64, duration: f64) -> f64 {
    let snapped = (raw * fps).round() / fps;
    snapped.clamp(before, after.min(duration))
}

/// The zoom and the start (seconds at the left edge) after zooming by `factor` about the point
/// `frac` (0 to 1) of the way across the bar: the time under that point stays under it.
pub fn view_zoom(zoom: f64, start: f64, duration: f64, frac: f64, factor: f64) -> (f64, f64) {
    let span = duration / zoom;
    let under = start + frac * span;
    let nz = (zoom * factor).clamp(1.0, MAX_ZOOM);
    let nspan = duration / nz;
    (
        nz,
        (under - frac * nspan).clamp(0.0, (duration - nspan).max(0.0)),
    )
}

/// The start of the view after moving it by `dt` seconds, kept inside the animation.
pub fn view_pan(zoom: f64, start: f64, duration: f64, dt: f64) -> f64 {
    (start + dt).clamp(0.0, (duration - duration / zoom).max(0.0))
}

/// The distance between ticks on the ruler, and between the ones with a time written, for a bar
/// that shows `px_per_s` pixels to the second: every frame when a frame is 10 pixels or more,
/// else the smallest of 0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1, 2, 5 ... seconds that is; a time is
/// written where there are 50 pixels (and not more than 250), on a multiple of the tick.
pub fn ruler_steps(px_per_s: f64, fps: f64) -> (f64, f64) {
    const NICE: [f64; 18] = [
        0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0,
        600.0, 1800.0, 3600.0,
    ];
    let frame = 1.0 / fps;
    let tick = if frame * px_per_s >= 10.0 {
        frame
    } else {
        NICE.iter()
            .copied()
            .find(|n| n * px_per_s >= 10.0)
            .unwrap_or(3600.0)
    };
    let multiple = |n: f64| {
        let q = n / tick;
        (q - q.round()).abs() < 1e-6
    };
    let by_frames = tick * (50.0 / (tick * px_per_s)).ceil().max(1.0);
    let label = NICE
        .iter()
        .copied()
        .find(|n| n * px_per_s >= 50.0 && multiple(*n))
        // no round time fits the frames, or one is far apart: write every few frames instead
        .filter(|n| n * px_per_s <= 250.0)
        .unwrap_or(by_frames);
    (tick, label)
}

pub struct AnimUi {
    pub open: bool,
    /// The animations of the document, as `anim.list` gave them.
    pub list: Vec<String>,
    /// The one being worked on.
    pub current: Option<String>,
    /// The count of `Live::changes` the window last read at.
    seen_changes: u64,
    /// What `anim.get` gave for it.
    pub anim: Option<Value>,
    pub time: f64,
    pub time_text: String,
    pub fps_text: String,
    pub duration_text: String,
    pub new_name: String,
    pub target: usize,
    pub name_text: String,
    pub layer_text: String,
    pub value_text: String,
    pub easing: usize,
    /// A camera key swings the eye round the target to the next key instead of a straight line.
    pub orbit: bool,
    /// The numbers typed for a sun key and an exposure key.
    pub sun_az_text: String,
    pub sun_el_text: String,
    pub sun_int_text: String,
    pub exposure_text: String,
    pub error: Option<String>,
    /// The note after the last good thing (a key put in, a time shown).
    pub note: Option<String>,
    /// The commands sent and not yet answered.
    pub pending: usize,
    /// How many answers have come back, for tests.
    pub answers: u64,
    /// The document the list belongs to.
    pub of_doc: Option<String>,
    /// The parameters of the document with their values, for the picker of a parameter key.
    pub params: Vec<(String, f64)>,
    /// The joints of the assembly in front with their values.
    pub joints: Vec<(String, f64)>,
    /// The exploded views of the assembly in front.
    pub views: Vec<String>,
    /// The sculpts of the document, each with its layers and their weights.
    pub sculpts: Vec<(String, Vec<(String, f64)>)>,
    /// How many of the four list commands are not answered yet.
    pub pick_pending: usize,
    /// What the timeline bar painted last: where the playhead is, and each diamond with its place
    /// and whether it is filled (the playhead is on it). For tests.
    pub bar_drawn: (f32, Vec<(f32, f32, bool)>),
    /// The document (and the state of its scene) the lists were asked for.
    pub picks_key: Option<(Option<String>, u64)>,
    /// A key being dragged in the bar.
    pub drag: Option<KeyDrag>,
    /// How far the bar is zoomed (1 to 20) and the time at its left edge.
    pub bar_zoom: f64,
    pub bar_start: f64,
    /// The distance between ticks and between written times on the ruler, as drawn. For tests.
    pub ruler: (f64, f64),
    /// Playing: the time moves with the clock and each frame is shown.
    pub playing: bool,
    pub looping: bool,
    /// How many `anim.apply` the play has sent that are not answered, and the time of the last
    /// one it sent.
    pub apply_inflight: usize,
    pub applied_at: Option<f64>,
    /// How many times play has shown a state, for tests.
    pub play_shown: u64,
    /// The Timeline window (see `animtimeline`).
    pub tl: crate::animtimeline::TlUi,
}

impl Default for AnimUi {
    fn default() -> Self {
        AnimUi {
            open: false,
            list: Vec::new(),
            current: None,
            seen_changes: 0,
            anim: None,
            time: 0.0,
            time_text: "0".into(),
            fps_text: "30".into(),
            duration_text: "5".into(),
            new_name: "Animation1".into(),
            target: 0,
            name_text: String::new(),
            layer_text: String::new(),
            value_text: String::new(),
            easing: 0,
            orbit: false,
            sun_az_text: "45".into(),
            sun_el_text: "45".into(),
            sun_int_text: "1".into(),
            exposure_text: "0".into(),
            error: None,
            note: None,
            pending: 0,
            answers: 0,
            of_doc: None,
            params: Vec::new(),
            joints: Vec::new(),
            views: Vec::new(),
            sculpts: Vec::new(),
            pick_pending: 0,
            bar_drawn: (0.0, Vec::new()),
            picks_key: None,
            drag: None,
            bar_zoom: 1.0,
            bar_start: 0.0,
            ruler: (1.0, 1.0),
            playing: false,
            looping: false,
            apply_inflight: 0,
            applied_at: None,
            play_shown: 0,
            tl: crate::animtimeline::TlUi::default(),
        }
    }
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

/// A number as a person reads it: three decimals at most, no trailing zeros.
pub fn nice(x: f64) -> String {
    let t = format!("{x:.3}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t.is_empty() || t == "-0" {
        "0".to_owned()
    } else {
        t.to_owned()
    }
}

/// The `target` of a track as the commands take it.
pub fn target_json(kind: usize, name: &str, layer: &str) -> Value {
    let (_, k) = TARGETS[kind.min(TARGETS.len() - 1)];
    match k {
        "camera" => json!({"kind": "camera"}),
        "sculpt_layer_weight" => {
            let mut t = json!({"kind": k, "layer": layer.trim()});
            if !name.trim().is_empty() {
                t["sculpt"] = json!(name.trim());
            }
            t
        }
        _ => json!({"kind": k, "name": name.trim()}),
    }
}

/// A track's target in words.
pub fn target_words(t: &Value) -> String {
    match t["kind"].as_str().unwrap_or("") {
        "camera" => "Camera".to_owned(),
        "parameter" => format!("Parameter {}", t["name"].as_str().unwrap_or("")),
        "joint" => format!("Joint {}", t["name"].as_str().unwrap_or("")),
        "explode" => format!("Exploded view {}", t["name"].as_str().unwrap_or("")),
        "light_sun" => "Sun".to_owned(),
        "light_point" => format!("Lamp {}", t["index"].as_u64().unwrap_or(0)),
        "exposure" => "Exposure".to_owned(),
        "sculpt_layer_weight" => format!(
            "Layer weight {}{}",
            t["sculpt"]
                .as_str()
                .map(|s| format!("{s} / "))
                .unwrap_or_default(),
            t["layer"].as_str().unwrap_or("")
        ),
        _ => "?".to_owned(),
    }
}

/// A key's value in words: a number, or the place of the camera.
pub fn value_words(v: &Value) -> String {
    match v.as_f64() {
        Some(x) => nice(x),
        None => {
            let e = &v["eye"];
            if v["azimuth_deg"].is_number() {
                format!(
                    "direction {}, height {}, strength {}",
                    nice(num(&v["azimuth_deg"])),
                    nice(num(&v["elevation_deg"])),
                    nice(num(&v["intensity"]))
                )
            } else if v["position"].is_array() {
                let p = &v["position"];
                format!(
                    "at ({}, {}, {}), strength {}",
                    nice(num(&p[0])),
                    nice(num(&p[1])),
                    nice(num(&p[2])),
                    nice(num(&v["strength"]))
                )
            } else if e.is_array() {
                format!(
                    "eye ({}, {}, {})",
                    nice(num(&e[0])),
                    nice(num(&e[1])),
                    nice(num(&e[2]))
                )
            } else {
                "camera".to_owned()
            }
        }
    }
}

/// The window's camera from a camera value (`anim.apply` gives one): the eye, the point looked
/// at, which way is up, and how wide it sees.
pub fn camera_from(c: &Value, into: &mut sf_viewport::OrbitCamera) -> bool {
    let v3 = |k: &str| -> Option<[f64; 3]> {
        let a = c[k].as_array()?;
        Some([
            a.first()?.as_f64()?,
            a.get(1)?.as_f64()?,
            a.get(2)?.as_f64()?,
        ])
    };
    let (Some(eye), Some(target)) = (v3("eye"), v3("target")) else {
        return false;
    };
    let d = [eye[0] - target[0], eye[1] - target[1], eye[2] - target[2]];
    let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if dist < 1e-9 {
        return false;
    }
    into.target = target;
    into.distance = dist;
    into.towards = [d[0] / dist, d[1] / dist, d[2] / dist];
    if let Some(up) = v3("up") {
        into.up = up;
    }
    match c["fov_deg"].as_f64() {
        Some(f) => {
            into.perspective = true;
            into.fov_deg = f;
        }
        None => into.perspective = false,
    }
    true
}

impl Shell {
    fn anim_doc(&self) -> Option<String> {
        if self.home || self.live.is_none() {
            return None;
        }
        let d = self.docs.get(self.active)?;
        (d.session && matches!(d.session_kind, Some(DocKind::Part | DocKind::Assembly)))
            .then(|| d.id.clone())
            .flatten()
    }

    fn anim_is_assembly(&self) -> bool {
        self.docs
            .get(self.active)
            .is_some_and(|d| d.session_kind == Some(DocKind::Assembly))
    }

    /// Ask for the things a key can point at: parameters, sculpts and, in an assembly, joints and
    /// exploded views. The answers come to `anim_observe`.
    pub fn anim_pick_refresh(&mut self) {
        let Some(doc) = self.anim_doc() else {
            return;
        };
        let mut names = vec!["param.list", "sculpt.list"];
        if self.anim_is_assembly() {
            names.push("assembly.joints");
            names.push("explode.list");
        } else {
            self.anim.joints.clear();
            self.anim.views.clear();
        }
        if let Some(l) = &self.live {
            for n in names {
                l.command(n, json!({"doc": doc}));
                self.anim.pick_pending += 1;
                self.anim.pending += 1;
            }
        }
    }

    /// Look at the answers to the list commands the window asked for. It only looks: the window
    /// that asked for the same list on its own gets the answer too.
    pub fn anim_observe(&mut self, name: &str, result: &Value) {
        if !matches!(
            name,
            "param.list" | "sculpt.list" | "assembly.joints" | "explode.list"
        ) || self.anim.pick_pending == 0
        {
            return;
        }
        self.anim.pick_pending -= 1;
        self.anim.pending = self.anim.pending.saturating_sub(1);
        let ok = result["ok"] == json!(true);
        let r = &result["result"];
        let pairs = |list: &Value, value: &str| -> Vec<(String, f64)> {
            list.as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| Some((x["name"].as_str()?.to_owned(), num(&x[value]))))
                .collect()
        };
        match name {
            "param.list" => {
                self.anim.params = if ok {
                    pairs(&r["parameters"], "value")
                } else {
                    Vec::new()
                }
            }
            "assembly.joints" => {
                self.anim.joints = if ok {
                    pairs(&r["joints"], "value")
                } else {
                    Vec::new()
                }
            }
            "explode.list" => {
                self.anim.views = if ok {
                    r["explosions"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|x| x["name"].as_str().map(str::to_owned))
                        .collect()
                } else {
                    Vec::new()
                }
            }
            _ => {
                self.anim.sculpts = if ok {
                    r["sculpts"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|x| {
                            Some((
                                x["sculpt"].as_str()?.to_owned(),
                                pairs(&x["layers"], "weight"),
                            ))
                        })
                        .collect()
                } else {
                    Vec::new()
                }
            }
        }
    }

    pub(crate) fn anim_send(&mut self, name: &str, mut args: Value) {
        let Some(doc) = self.anim_doc() else {
            return;
        };
        args["doc"] = json!(doc);
        if let Some(l) = &self.live {
            l.command(name, args);
            self.anim.pending += 1;
        }
    }

    /// Ask for the list of animations of the document in front.
    pub fn anim_refresh(&mut self) {
        self.anim_send("anim.list", json!({}));
    }

    /// The Animate button: open the window.
    pub fn animate_open(&mut self) {
        if self.anim_doc().is_none() {
            self.status = "Animate: open a part or an assembly first".into();
            return;
        }
        self.anim.open = true;
        self.anim.picks_key = None;
        self.anim.error = None;
        self.anim.note = None;
        self.anim_refresh();
        self.status = "Animate: a timeline for what is in front".into();
    }

    fn anim_current_args(&self) -> Value {
        match &self.anim.current {
            Some(n) => json!({"animation": n}),
            None => json!({}),
        }
    }

    /// The session's answers to the `anim.*` commands. `true`: nothing more to do with it.
    pub fn anim_answered(&mut self, name: &str, result: &Value) -> bool {
        if !name.starts_with("anim.") {
            return false;
        }
        self.anim.pending = self.anim.pending.saturating_sub(1);
        self.anim.answers += 1;
        let ok = result["ok"] == json!(true);
        let r = &result["result"];
        if name == "anim.apply" {
            self.anim.apply_inflight = self.anim.apply_inflight.saturating_sub(1);
            if !ok {
                self.anim.playing = false;
            }
        }
        if !ok {
            if name == "anim.render" {
                return self.render_sequence_answered(false, result);
            }
            self.anim.error = Some(
                result["error"]["message"]
                    .as_str()
                    .unwrap_or("The animation could not be changed.")
                    .to_owned(),
            );
            return true;
        }
        self.anim.error = None;
        if self.tl_answered(name, r) {
            return true;
        }
        match name {
            "anim.list" => {
                self.anim.list = r["animations"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|a| a["name"].as_str().map(str::to_owned))
                    .collect();
                self.anim.of_doc = self.anim_doc();
                let keep = self
                    .anim
                    .current
                    .clone()
                    .filter(|c| self.anim.list.contains(c));
                self.anim.current = keep.or_else(|| self.anim.list.first().cloned());
                match self.anim.current.clone() {
                    Some(n) => self.anim_send("anim.get", json!({"animation": n})),
                    None => self.anim.anim = None,
                }
            }
            "anim.get" | "anim.set_timing" => {
                // what is being typed stays when the same timing is only read again
                let same =
                    self.anim.anim.as_ref().is_some_and(|a| {
                        ["name", "fps", "duration"].iter().all(|k| a[*k] == r[*k])
                    });
                self.anim.anim = Some(r.clone());
                self.tl_ask();
                if !same || name == "anim.set_timing" {
                    self.anim.fps_text = r["fps"].as_u64().unwrap_or(30).to_string();
                    self.anim.duration_text = nice(num(&r["duration"]));
                }
                let d = num(&r["duration"]);
                if self.anim.time > d {
                    self.anim.time = d;
                    self.anim.time_text = nice(d);
                }
            }
            "anim.create" | "anim.delete" => {
                if name == "anim.create" {
                    self.anim.current = r["name"].as_str().map(str::to_owned);
                } else {
                    self.anim.current = None;
                }
                self.anim_refresh();
            }
            "anim.key_set" | "anim.key_remove" | "anim.key_move" | "anim.track_remove" => {
                self.anim.note = Some(
                    match name {
                        "anim.key_set" => "Key put in",
                        "anim.key_remove" => "Key taken away",
                        "anim.key_move" => "Key moved",
                        _ => "Track taken away",
                    }
                    .to_owned(),
                );
                self.anim_refresh();
            }
            "anim.apply" => {
                if let Some(c) = r.get("camera").filter(|c| c.is_object())
                    && let Some(d) = self.docs.get_mut(self.active)
                    && camera_from(c, &mut d.camera)
                {
                    d.dirty = true;
                }
                self.anim.note = Some(format!("Showing {} s", nice(num(&r["time"]))));
            }
            "anim.render" => return self.render_sequence_answered(true, result),
            _ => {}
        }
        true
    }

    /// The window.
    pub fn anim_ui(&mut self, ctx: &egui::Context) {
        // the windows of the film work (the Render window opens them) are drawn from here
        self.film_edit_ui(ctx);
        self.film_publish_ui(ctx);
        self.anim_timeline_ui(ctx);
        if !self.anim.open {
            self.anim.playing = false;
            return;
        }
        // another document in front: ask again
        if self.anim.pending == 0
            && self.anim.of_doc != self.anim_doc()
            && self.anim_doc().is_some()
        {
            self.anim.current = None;
            self.anim.anim = None;
            self.anim_refresh();
        }
        // keys, timing or cuts may have been changed by an agent or taken back with Undo: read
        // the animation again (not while it plays: every frame shown is asked for then)
        let changes = self.live.as_ref().map_or(0, |l| l.changes);
        if self.anim.pending == 0 && !self.anim.playing && self.anim.seen_changes != changes {
            self.anim.seen_changes = changes;
            self.anim_refresh();
        }
        // the lists of what a key can point at: when the window opens, and when the document in
        // front or its scene is another
        let key = self
            .docs
            .get(self.active)
            .map(|d| (d.id.clone(), d.scene_gen));
        if self.anim.pending == 0
            && !self.anim.playing
            && self.anim_doc().is_some()
            && self.anim.picks_key != key
        {
            self.anim.picks_key = key;
            self.anim_pick_refresh();
        }
        let mut close = false;
        let mut act: Vec<(&'static str, Value)> = Vec::new();
        let mut show = false;
        let mut play_toggle = false;
        let mut key_camera = false;
        let mut add_key = false;
        let mut key_sun = false;
        let mut key_exposure = false;
        let duration = self
            .anim
            .anim
            .as_ref()
            .map_or(5.0, |a| num(&a["duration"]).max(0.001));
        self.anim_play_tick(ctx, duration);
        egui::Window::new("Animate")
            .id(egui::Id::new(WINDOW))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(12.0, -84.0))
            .show(ctx, |ui| {
                ui.set_min_width(520.0);
                // which animation
                ui.horizontal(|ui| {
                    ui.label("Animation");
                    if !self.anim.list.is_empty() {
                        let cur = self.anim.current.clone().unwrap_or_default();
                        let mut pick: Option<String> = None;
                        crate::featureui::combo(ui, "Animation", "anim_pick", cur.clone(), |ui| {
                            for n in &self.anim.list {
                                if ui.selectable_label(*n == cur, n).clicked() {
                                    pick = Some(n.clone());
                                }
                            }
                        });
                        if let Some(n) = pick {
                            self.anim.current = Some(n.clone());
                            act.push(("anim.get", json!({"animation": n})));
                        }
                    }
                    let t = ui.add(
                        egui::TextEdit::singleline(&mut self.anim.new_name).desired_width(110.0),
                    );
                    t.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::TextEdit, true, "New animation name")
                    });
                    let ok = !self.anim.new_name.trim().is_empty();
                    let b = ui.add_enabled(ok, egui::Button::new("New"));
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ok, "New animation"));
                    if crate::tips::on(b, "anim:New", "New animation", None).clicked() {
                        act.push(("anim.create", json!({"name": self.anim.new_name.trim()})));
                    }
                    let has = self.anim.current.is_some();
                    let b = ui.add_enabled(has, egui::Button::new("Delete"));
                    b.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, has, "Delete animation")
                    });
                    if crate::tips::on(b, "anim:Delete", "Delete animation", None).clicked() {
                        act.push(("anim.delete", self.anim_current_args()));
                    }
                });
                let Some(a) = self.anim.anim.clone() else {
                    ui.label(
                        RichText::new("There is no animation yet. Give it a name and press New.")
                            .weak(),
                    );
                    self.anim_footer(ui, &mut close);
                    return;
                };
                // timing
                ui.horizontal(|ui| {
                    ui.label("Frames per second");
                    let f = ui.add(
                        egui::TextEdit::singleline(&mut self.anim.fps_text).desired_width(40.0),
                    );
                    f.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::TextEdit, true, "Frames per second")
                    });
                    ui.label("Length (s)");
                    let d = ui.add(
                        egui::TextEdit::singleline(&mut self.anim.duration_text)
                            .desired_width(50.0),
                    );
                    d.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::TextEdit, true, "Length in seconds")
                    });
                    let fps = parse_number(&self.anim.fps_text);
                    let dur = parse_number(&self.anim.duration_text);
                    let ok = fps.is_some() && dur.is_some();
                    let b = ui.add_enabled(ok, egui::Button::new("Set timing"));
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ok, "Set timing"));
                    if crate::tips::on(b, "anim:Set timing", "Set timing", None).clicked()
                        && let (Some(f), Some(d)) = (fps, dur)
                    {
                        let mut args = self.anim_current_args();
                        args["fps"] = json!(f.round() as u64);
                        args["duration"] = json!(d);
                        act.push(("anim.set_timing", args));
                    }
                    ui.label(
                        RichText::new(format!("{} frames", a["frames"].as_u64().unwrap_or(0)))
                            .weak(),
                    );
                });
                // the time
                ui.horizontal(|ui| {
                    ui.label("Time (s)");
                    let t = ui.add(
                        egui::TextEdit::singleline(&mut self.anim.time_text).desired_width(60.0),
                    );
                    t.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::TextEdit, true, "Time in seconds")
                    });
                    if t.changed()
                        && let Some(x) = parse_number(&self.anim.time_text)
                    {
                        self.anim.time = x.clamp(0.0, duration);
                    }
                    let mut x = self.anim.time;
                    let s = crate::theme::paint::slider(
                        ui,
                        egui::Slider::new(&mut x, 0.0..=duration).show_value(false),
                    );
                    s.widget_info(|| WidgetInfo::labeled(WidgetType::Slider, true, "Time slider"));
                    if s.changed() {
                        self.anim.time = x;
                        self.anim.time_text = nice(x);
                    }
                    let b = ui.button("Show this time");
                    b.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, "Show this time")
                    });
                    if crate::tips::on(b, "anim:Show", "Show this time", None).clicked() {
                        show = true;
                    }
                    let playing = self.anim.playing;
                    let label = if playing { "Pause" } else { "Play" };
                    let b = ui.button(label);
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
                    if crate::tips::on(b, "anim:Play", label, None).clicked() {
                        play_toggle = true;
                    }
                    let l = crate::theme::paint::checkbox(ui, &mut self.anim.looping, "Loop");
                    let on = self.anim.looping;
                    l.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, "Loop"));
                    crate::tips::on(l, "anim:Loop", "Loop", None);
                });
                self.anim_timeline(ui, &a, duration);
                ui.separator();
                // a key
                ui.horizontal(|ui| {
                    ui.label("Key");
                    let cur = TARGETS[self.anim.target].0.to_owned();
                    let before = self.anim.target;
                    let assembly = self.anim_is_assembly();
                    crate::featureui::combo(ui, "Key target", "anim_target", cur, |ui| {
                        for (i, (name, kind)) in TARGETS.iter().enumerate() {
                            let only = matches!(*kind, "joint" | "explode") && !assembly;
                            if only {
                                let label = format!("{name} (assemblies only)");
                                let b = ui.add_enabled(
                                    false,
                                    egui::Button::selectable(false, label.clone()),
                                );
                                b.widget_info(|| {
                                    WidgetInfo::labeled(
                                        WidgetType::SelectableLabel,
                                        false,
                                        label.clone(),
                                    )
                                });
                            } else {
                                ui.selectable_value(&mut self.anim.target, i, *name);
                            }
                        }
                    });
                    if self.anim.target != before {
                        self.anim.name_text.clear();
                        self.anim.layer_text.clear();
                        self.anim.value_text.clear();
                    }
                    let camera = TARGETS[self.anim.target].1 == "camera";
                    if !camera {
                        self.anim_target_ui(ui);
                        let v = ui.add(
                            egui::TextEdit::singleline(&mut self.anim.value_text)
                                .desired_width(60.0)
                                .hint_text("value"),
                        );
                        v.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::TextEdit, true, "Key value")
                        });
                    }
                    let cur = EASINGS[self.anim.easing].0.to_owned();
                    crate::featureui::combo(ui, "Key easing", "anim_easing", cur, |ui| {
                        for (i, (name, _)) in EASINGS.iter().enumerate() {
                            ui.selectable_value(&mut self.anim.easing, i, *name);
                        }
                    });
                    if camera {
                        let r =
                            crate::theme::paint::checkbox(ui, &mut self.anim.orbit, "Orbit path");
                        crate::tips::on(r, "anim:Orbit path", "Orbit path", None);
                    }
                    let label = if camera { "Key the camera" } else { "Add key" };
                    let ok = camera
                        || (parse_number(&self.anim.value_text).is_some()
                            && !self.anim.name_text.trim().is_empty());
                    let b = ui.add_enabled(ok, egui::Button::new(label));
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ok, label));
                    if crate::tips::on(b, "anim:Add key", label, None).clicked() {
                        if camera {
                            key_camera = true;
                        } else {
                            add_key = true;
                        }
                    }
                });
                // the light: the sun and the exposure of the frames
                ui.horizontal(|ui| {
                    ui.label("Light");
                    let field = |ui: &mut egui::Ui, text: &mut String, name: &str, hint: &str| {
                        let f = ui.add(
                            egui::TextEdit::singleline(text)
                                .desired_width(44.0)
                                .hint_text(hint),
                        );
                        f.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, name));
                    };
                    field(ui, &mut self.anim.sun_az_text, "Key sun direction", "dir");
                    field(ui, &mut self.anim.sun_el_text, "Key sun height", "height");
                    field(ui, &mut self.anim.sun_int_text, "Key sun strength", "str");
                    let az = parse_number(&self.anim.sun_az_text);
                    let el = parse_number(&self.anim.sun_el_text);
                    let st = parse_number(&self.anim.sun_int_text);
                    let ok = az.is_some() && el.is_some() && st.is_some();
                    let b = ui.add_enabled(ok, egui::Button::new("Key the sun"));
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ok, "Key the sun"));
                    if crate::tips::on(b, "anim:Key sun", "Key the sun", None).clicked() {
                        key_sun = true;
                    }
                    field(
                        ui,
                        &mut self.anim.exposure_text,
                        "Key exposure value",
                        "stops",
                    );
                    let ok = parse_number(&self.anim.exposure_text).is_some();
                    let b = ui.add_enabled(ok, egui::Button::new("Key exposure"));
                    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ok, "Key exposure"));
                    if crate::tips::on(b, "anim:Key exposure", "Key exposure", None).clicked() {
                        key_exposure = true;
                    }
                });
                // the tracks
                ui.separator();
                let tracks = a["tracks"].as_array().cloned().unwrap_or_default();
                // a list of a fixed height that scrolls: the window is anchored at the bottom, so a
                // list that grew with every key would push the controls up under the mouse
                egui::ScrollArea::vertical()
                    .id_salt("anim_tracks")
                    .auto_shrink([false, false])
                    .min_scrolled_height(TRACKS_HEIGHT)
                    .max_height(TRACKS_HEIGHT)
                    .show(ui, |ui| {
                        if tracks.is_empty() {
                            ui.label(RichText::new("No keys yet.").weak());
                        }
                        for tr in &tracks {
                            let words = target_words(&tr["target"]);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&words).strong());
                                let b = ui.small_button("Remove track");
                                b.widget_info(|| {
                                    WidgetInfo::labeled(
                                        WidgetType::Button,
                                        true,
                                        format!("Remove track {words}"),
                                    )
                                });
                                if crate::tips::on(b, "anim:Remove track", "Remove track", None)
                                    .clicked()
                                {
                                    let mut args = self.anim_current_args();
                                    args["target"] = tr["target"].clone();
                                    act.push(("anim.track_remove", args));
                                }
                            });
                            for k in tr["keys"].as_array().into_iter().flatten() {
                                ui.horizontal(|ui| {
                                    ui.add_space(14.0);
                                    let line = format!(
                                        "{} s   {}   {}",
                                        nice(num(&k["time"])),
                                        value_words(&k["value"]),
                                        EASINGS
                                            .iter()
                                            .find(|(_, w)| Some(*w) == k["easing"].as_str())
                                            .map_or("Linear", |(n, _)| n)
                                    );
                                    ui.label(line);
                                    let at = nice(num(&k["time"]));
                                    let name = format!("Remove key {words} at {at}");
                                    if crate::dialogshell::remove_button_for(
                                        ui,
                                        &name,
                                        "anim:Remove key",
                                        None,
                                    )
                                    .clicked()
                                    {
                                        let mut args = self.anim_current_args();
                                        args["target"] = tr["target"].clone();
                                        args["time"] = k["time"].clone();
                                        act.push(("anim.key_remove", args));
                                    }
                                });
                            }
                        }
                    });
                self.anim_footer(ui, &mut close);
            });
        if play_toggle {
            if self.anim.playing {
                self.anim.playing = false;
            } else if self.anim.anim.is_some() {
                if self.anim.time >= duration - 1e-9 {
                    self.anim_set_time(0.0);
                }
                self.anim.playing = true;
                self.anim.applied_at = None;
            }
        }
        if show {
            let mut args = self.anim_current_args();
            args["time"] = json!(self.anim.time);
            self.anim_send("anim.apply", args);
        }
        if key_camera && let Some(d) = self.docs.get(self.active) {
            let cam = d.camera.camera(1.0, 2.0);
            let mut args = self.anim_current_args();
            args["target"] = json!({"kind": "camera"});
            args["time"] = json!(self.anim.time);
            args["value"] = crate::renderui::camera_json(&cam);
            if self.anim.orbit {
                args["value"]["path"] = json!("orbit");
            }
            args["easing"] = json!(EASINGS[self.anim.easing].1);
            self.anim_send("anim.key_set", args);
        }
        if add_key && let Some(v) = parse_number(&self.anim.value_text) {
            let mut args = self.anim_current_args();
            args["target"] = target_json(
                self.anim.target,
                &self.anim.name_text,
                &self.anim.layer_text,
            );
            args["time"] = json!(self.anim.time);
            args["value"] = json!(v);
            args["easing"] = json!(EASINGS[self.anim.easing].1);
            self.anim_send("anim.key_set", args);
        }
        if key_sun
            && let (Some(az), Some(el), Some(st)) = (
                parse_number(&self.anim.sun_az_text),
                parse_number(&self.anim.sun_el_text),
                parse_number(&self.anim.sun_int_text),
            )
        {
            let mut args = self.anim_current_args();
            args["target"] = json!({"kind": "light_sun"});
            args["time"] = json!(self.anim.time);
            args["value"] = json!({"azimuth_deg": az, "elevation_deg": el, "intensity": st});
            args["easing"] = json!(EASINGS[self.anim.easing].1);
            self.anim_send("anim.key_set", args);
        }
        if key_exposure && let Some(x) = parse_number(&self.anim.exposure_text) {
            let mut args = self.anim_current_args();
            args["target"] = json!({"kind": "exposure"});
            args["time"] = json!(self.anim.time);
            args["value"] = json!(x);
            args["easing"] = json!(EASINGS[self.anim.easing].1);
            self.anim_send("anim.key_set", args);
        }
        for (name, args) in act {
            self.anim_send(name, args);
        }
        if close {
            self.anim.open = false;
        }
    }

    /// Play: the time moves with the clock, and the state at the frame it is on is shown with
    /// `anim.apply` when the last one has been answered (frames are skipped when the session is
    /// slow). At the end it stops, or goes back to the start when *Loop* is on.
    fn anim_play_tick(&mut self, ctx: &egui::Context, duration: f64) {
        if !self.anim.playing {
            return;
        }
        let Some(fps) = self.anim.anim.as_ref().and_then(|a| a["fps"].as_f64()) else {
            self.anim.playing = false;
            return;
        };
        let dt = f64::from(ctx.input(|i| i.unstable_dt)).clamp(0.0, 0.5);
        let mut t = self.anim.time + dt;
        if t >= duration && self.anim.looping {
            t %= duration;
        }
        let ended = t >= duration;
        let t = t.min(duration);
        self.anim_set_time(t);
        let at = if ended {
            duration
        } else {
            (t * fps + 1e-9).floor() / fps
        };
        if self.anim.apply_inflight == 0 && self.anim.applied_at != Some(at) {
            let mut args = self.anim_current_args();
            args["time"] = json!(at);
            self.anim_send("anim.apply", args);
            self.anim.apply_inflight += 1;
            self.anim.applied_at = Some(at);
            self.anim.play_shown += 1;
        } else if ended && self.anim.apply_inflight == 0 && self.anim.applied_at == Some(duration) {
            self.anim.playing = false;
        }
        ctx.request_repaint();
    }

    /// Put the time of the window at `t` (the bar and the markers do this).
    fn anim_set_time(&mut self, t: f64) {
        self.anim.time = t;
        self.anim.time_text = nice(t);
    }

    /// The timeline bar: a ruler, one row for each track with a diamond for each key, and the
    /// playhead. A click puts the time where it was made, a click on a diamond puts the time on
    /// that key, dragging a diamond moves the key (on the frame grid, between its neighbours;
    /// Esc cancels), and the arrow keys move a frame while the bar has the focus. Ctrl+wheel (or
    /// a pinch) zooms about the pointer, Shift+wheel, a sideways wheel or the middle button
    /// moves along, *Fit* shows it all.
    fn anim_timeline(&mut self, ui: &mut egui::Ui, a: &Value, duration: f64) {
        const PAD: f32 = 9.0;
        const RULER: f32 = 16.0;
        const ROW: f32 = 18.0;
        let tracks = a["tracks"].as_array().cloned().unwrap_or_default();
        let fps = a["fps"].as_f64().unwrap_or(30.0).max(1.0);
        let rows = tracks.len().max(1);
        // the zoom row
        ui.horizontal(|ui| {
            let b = ui.small_button("Fit");
            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Fit timeline"));
            if crate::tips::on(b, "anim:Fit", "Fit timeline", None).clicked() {
                self.anim.bar_zoom = 1.0;
                self.anim.bar_start = 0.0;
            }
            ui.label(
                RichText::new(format!(
                    "Zoom {}x. Ctrl+wheel zooms, Shift+wheel or middle button moves.",
                    nice(self.anim.bar_zoom)
                ))
                .weak(),
            );
        });
        // a bar of a fixed height whatever the number of tracks (it scrolls): the window is
        // anchored at the bottom, and a bar that grew would move the controls under the mouse
        let bar_height = RULER + ROW * BAR_ROWS as f32 + 4.0;
        egui::ScrollArea::vertical()
            .id_salt("anim_bar")
            .auto_shrink([false, false])
            .min_scrolled_height(bar_height)
            .max_height(bar_height)
            .show(ui, |ui| {
            let width = ui.available_width().max(200.0);
            let (outer, _) = ui.allocate_exact_size(
                egui::vec2(width, RULER + ROW * rows as f32 + 4.0),
                egui::Sense::hover(),
            );
            let inner = egui::Rect::from_min_max(
                egui::pos2(outer.left() + PAD, outer.top()),
                egui::pos2(outer.right() - PAD, outer.bottom()),
            );
            // zoom and move from the wheel, a pinch and the middle button
            if let Some(p) = ui
                .input(|i| i.pointer.hover_pos())
                .filter(|p| outer.contains(*p))
            {
                let frac = f64::from((p.x - inner.left()) / inner.width()).clamp(0.0, 1.0);
                let events = ui.input(|i| i.events.clone());
                for ev in events {
                    let (zoom, start) = (self.anim.bar_zoom, self.anim.bar_start);
                    let (nz, ns) = match ev {
                        egui::Event::MouseWheel {
                            unit,
                            delta,
                            modifiers,
                            ..
                        } => {
                            let k = match unit {
                                egui::MouseWheelUnit::Point => 1.0,
                                egui::MouseWheelUnit::Line => 40.0,
                                egui::MouseWheelUnit::Page => 400.0,
                            };
                            let mut d = delta * k;
                            if modifiers.shift {
                                d = egui::vec2(d.x + d.y, 0.0);
                            }
                            if modifiers.ctrl || modifiers.command || modifiers.mac_cmd {
                                view_zoom(zoom, start, duration, frac, f64::from(d.y / 200.0).exp())
                            } else if d.x != 0.0 {
                                let span = duration / zoom;
                                (
                                    zoom,
                                    view_pan(
                                        zoom,
                                        start,
                                        duration,
                                        -f64::from(d.x / inner.width()) * span,
                                    ),
                                )
                            } else {
                                (zoom, start)
                            }
                        }
                        egui::Event::Zoom(f) => view_zoom(zoom, start, duration, frac, f64::from(f)),
                        _ => (zoom, start),
                    };
                    self.anim.bar_zoom = nz;
                    self.anim.bar_start = ns;
                }
            }
            self.anim.bar_zoom = self.anim.bar_zoom.clamp(1.0, MAX_ZOOM);
            let span = duration / self.anim.bar_zoom;
            // while it plays, the view follows the playhead
            if self.anim.playing
                && (self.anim.time < self.anim.bar_start || self.anim.time > self.anim.bar_start + span)
            {
                self.anim.bar_start = self.anim.time - 0.1 * span;
            }
            self.anim.bar_start = self.anim.bar_start.clamp(0.0, (duration - span).max(0.0));
            let start = self.anim.bar_start;
            let x_of = |t: f64| inner.left() + ((t - start) / span) as f32 * inner.width();
            let t_of = |x: f32| start + f64::from((x - inner.left()) / inner.width()) * span;
            // Esc takes a move back
            // (the key is taken: the same press must not close the window as well)
            if self.anim.drag.is_some()
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            {
                self.anim.drag = None;
                self.anim.error = None;
                self.anim.note = Some("Move cancelled".to_owned());
            }
            let id = ui.make_persistent_id("anim_timeline");
            let bar = ui.interact(inner, id, egui::Sense::click_and_drag());
            let time_now = self.anim.time;
            bar.widget_info(|| WidgetInfo::slider(true, time_now, "Timeline"));
            let bar = crate::tips::on(bar, "anim:Timeline", "Timeline", None);
            let mut new_time: Option<f64> = None;
            if bar.dragged_by(egui::PointerButton::Middle) {
                let dx = f64::from(bar.drag_delta().x / inner.width()) * span;
                self.anim.bar_start = view_pan(self.anim.bar_zoom, self.anim.bar_start, duration, -dx);
            }
            if (bar.clicked() || bar.dragged_by(egui::PointerButton::Primary))
                && let Some(p) = bar.interact_pointer_pos()
            {
                new_time = Some(t_of(p.x).clamp(0.0, duration));
                bar.request_focus();
            }
            if bar.has_focus() {
                ui.memory_mut(|m| {
                    m.set_focus_lock_filter(
                        id,
                        egui::EventFilter {
                            horizontal_arrows: true,
                            ..Default::default()
                        },
                    )
                });
                let (left, right) = ui.input(|i| {
                    (
                        i.key_pressed(egui::Key::ArrowLeft),
                        i.key_pressed(egui::Key::ArrowRight),
                    )
                });
                let frame = (self.anim.time * fps).round();
                if left {
                    new_time = Some(((frame - 1.0) / fps).clamp(0.0, duration));
                } else if right {
                    new_time = Some(((frame + 1.0) / fps).clamp(0.0, duration));
                }
            }
            // the markers, on top of the bar
            let mut diamonds: Vec<(egui::Pos2, bool, f64)> = Vec::new();
            let mut moves: Vec<(Value, f64, f64)> = Vec::new();
            for (i, tr) in tracks.iter().enumerate() {
                let words = target_words(&tr["target"]);
                let yc = outer.top() + RULER + ROW * (i as f32 + 0.5);
                let keys = tr["keys"].as_array().cloned().unwrap_or_default();
                for (j, k) in keys.iter().enumerate() {
                    let t = num(&k["time"]);
                    let mut at = egui::pos2(x_of(t), yc);
                    if at.x < inner.left() - 8.0 || at.x > inner.right() + 8.0 {
                        continue;
                    }
                    let m = ui.interact(
                        egui::Rect::from_center_size(at, egui::vec2(12.0, 12.0)),
                        id.with(("key", i, j)),
                        egui::Sense::click_and_drag(),
                    );
                    let name = format!("Key {words} at {}", nice(t));
                    m.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name.clone()));
                    if m.clicked() {
                        new_time = Some(t);
                        bar.request_focus();
                    }
                    // dragging: the diamond follows the pointer on the frame grid, between its
                    // neighbours; the key moves when the button is let go
                    let before = if j > 0 {
                        num(&keys[j - 1]["time"])
                    } else {
                        0.0
                    };
                    let after = keys.get(j + 1).map_or(duration, |n| num(&n["time"]));
                    if m.drag_started_by(egui::PointerButton::Primary) {
                        self.anim.drag = Some(KeyDrag {
                            track: i,
                            target: tr["target"].clone(),
                            from: t,
                            to: t,
                        });
                    }
                    if m.dragged_by(egui::PointerButton::Primary)
                        && let Some(p) = m.interact_pointer_pos()
                        && let Some(d) = self.anim.drag.as_mut()
                        && d.track == i
                        && (d.from - t).abs() < 1e-9
                    {
                        d.to = drag_time(t_of(p.x), fps, before, after, duration);
                    }
                    let mut is_dragged = false;
                    if let Some(d) = &self.anim.drag
                        && d.track == i
                        && (d.from - t).abs() < 1e-9
                    {
                        at.x = x_of(d.to);
                        is_dragged = true;
                    }
                    if m.drag_stopped_by(egui::PointerButton::Primary)
                        && let Some(d) = self.anim.drag.take()
                        && d.track == i
                        && (d.from - t).abs() < 1e-9
                        && (d.to - d.from).abs() > 1e-9
                    {
                        let taken = keys
                            .iter()
                            .enumerate()
                            .any(|(n, o)| n != j && (num(&o["time"]) - d.to).abs() < TIME_EPS);
                        if taken {
                            self.anim.error = Some(format!(
                                "There is already a key at {} s on this track. Drop the key on a free frame.",
                                nice(d.to)
                            ));
                        } else {
                            moves.push((d.target, d.from, d.to));
                        }
                    }
                    let m = crate::tips::on(m, "anim:Key marker", &name, None);
                    diamonds.push((at, m.hovered() || is_dragged, t));
                }
            }
            for (target, from, to) in moves {
                let mut args = self.anim_current_args();
                args["target"] = target;
                args["from"] = json!(from);
                args["to"] = json!(to);
                self.anim_send("anim.key_move", args);
            }
            if let Some(t) = new_time {
                self.anim_set_time(t.clamp(0.0, duration));
            }
            // painting
            let start = self.anim.bar_start;
            let x_of = |t: f64| inner.left() + ((t - start) / span) as f32 * inner.width();
            let painter = ui.painter().with_clip_rect(outer);
            let visuals = ui.visuals();
            let ink = visuals.text_color();
            painter.rect_filled(outer, 3.0, visuals.extreme_bg_color);
            for i in 0..rows {
                if i % 2 == 1 {
                    let top = outer.top() + RULER + ROW * i as f32;
                    painter.rect_filled(
                        egui::Rect::from_min_size(
                            egui::pos2(outer.left(), top),
                            egui::vec2(outer.width(), ROW),
                        ),
                        0.0,
                        visuals.faint_bg_color,
                    );
                }
            }
            // ticks: every second, half second, tenth or frame, as far in as it is zoomed; a longer
            // tick and the time where there is room for it
            let per_second = f64::from(inner.width()) / span;
            let (tick, label) = ruler_steps(per_second, fps);
            self.anim.ruler = (tick, label);
            let first = (start / tick).floor() as i64;
            let last = ((start + span) / tick).ceil() as i64;
            for n in first..=last {
                let t = n as f64 * tick;
                if t < -1e-9 || t > duration + 1e-9 {
                    continue;
                }
                let x = x_of(t);
                let q = t / label;
                let major = (q - q.round()).abs() < 1e-6;
                let top = if major { 8.0 } else { 4.0 };
                painter.line_segment(
                    [
                        egui::pos2(x, outer.top() + RULER - top),
                        egui::pos2(x, outer.top() + RULER),
                    ],
                    egui::Stroke::new(1.0, visuals.weak_text_color()),
                );
                if major {
                    painter.text(
                        egui::pos2(x, outer.top() + 1.0),
                        egui::Align2::CENTER_TOP,
                        nice(t),
                        egui::FontId::proportional(10.0),
                        visuals.weak_text_color(),
                    );
                }
            }
            painter.line_segment(
                [
                    egui::pos2(inner.left(), outer.top() + RULER),
                    egui::pos2(inner.right(), outer.top() + RULER),
                ],
                egui::Stroke::new(1.0, visuals.weak_text_color()),
            );
            let mut drawn = Vec::new();
            for (at, hovered, t) in &diamonds {
                let on = (t - self.anim.time).abs() < 1e-9;
                drawn.push((at.x, at.y, on));
                let r = if *hovered { 6.0 } else { 5.0 };
                let pts = vec![
                    egui::pos2(at.x, at.y - r),
                    egui::pos2(at.x + r, at.y),
                    egui::pos2(at.x, at.y + r),
                    egui::pos2(at.x - r, at.y),
                ];
                painter.add(egui::Shape::convex_polygon(
                    pts,
                    if on { ink } else { visuals.extreme_bg_color },
                    egui::Stroke::new(1.5, ink),
                ));
            }
            let px = x_of(self.anim.time.clamp(0.0, duration));
            self.anim.bar_drawn = (px, drawn);
            painter.line_segment(
                [egui::pos2(px, outer.top()), egui::pos2(px, outer.bottom())],
                egui::Stroke::new(1.5, crate::theme::tokens_of(ui).accent),
            );
            if bar.has_focus() {
                painter.rect_stroke(
                    outer,
                    3.0,
                    visuals.selection.stroke,
                    egui::StrokeKind::Outside,
                );
            }
            });
    }

    /// What the key points at: a drop-down of what the document has (a text box when the list is
    /// empty). Picking a parameter, a joint or a layer puts its value now in the value box.
    fn anim_target_ui(&mut self, ui: &mut egui::Ui) {
        let kind = TARGETS[self.anim.target].1;
        let entries: Vec<(String, Option<f64>)> = match kind {
            "parameter" => self
                .anim
                .params
                .iter()
                .map(|(n, v)| (n.clone(), Some(*v)))
                .collect(),
            "joint" => self
                .anim
                .joints
                .iter()
                .map(|(n, v)| (n.clone(), Some(*v)))
                .collect(),
            "explode" => self.anim.views.iter().map(|n| (n.clone(), None)).collect(),
            "sculpt_layer_weight" => self
                .anim
                .sculpts
                .iter()
                .map(|(n, _)| (n.clone(), None))
                .collect(),
            _ => Vec::new(),
        };
        if entries.is_empty() {
            let n = ui.add(
                egui::TextEdit::singleline(&mut self.anim.name_text)
                    .desired_width(90.0)
                    .hint_text("name"),
            );
            n.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Key target name"));
        } else {
            let shown = if self.anim.name_text.is_empty() {
                "(pick one)".to_owned()
            } else {
                self.anim.name_text.clone()
            };
            let mut picked: Option<(String, Option<f64>)> = None;
            crate::featureui::combo(ui, "Key target name", "anim_name", shown, |ui| {
                for (n, v) in &entries {
                    if ui.selectable_label(*n == self.anim.name_text, n).clicked() {
                        picked = Some((n.clone(), *v));
                    }
                }
            });
            if let Some((n, v)) = picked {
                self.anim.name_text = n;
                if kind == "sculpt_layer_weight" {
                    self.anim.layer_text.clear();
                }
                if let Some(v) = v {
                    self.anim.value_text = nice(v);
                }
            }
        }
        if kind == "sculpt_layer_weight" {
            let layers: Vec<(String, f64)> = self
                .anim
                .sculpts
                .iter()
                .find(|(n, _)| *n == self.anim.name_text)
                .map(|(_, l)| l.clone())
                .unwrap_or_default();
            if layers.is_empty() {
                let l = ui.add(
                    egui::TextEdit::singleline(&mut self.anim.layer_text)
                        .desired_width(70.0)
                        .hint_text("layer"),
                );
                l.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Key layer"));
            } else {
                let shown = if self.anim.layer_text.is_empty() {
                    "(pick one)".to_owned()
                } else {
                    self.anim.layer_text.clone()
                };
                let mut picked: Option<(String, f64)> = None;
                crate::featureui::combo(ui, "Key layer", "anim_layer", shown, |ui| {
                    for (n, w) in &layers {
                        if ui.selectable_label(*n == self.anim.layer_text, n).clicked() {
                            picked = Some((n.clone(), *w));
                        }
                    }
                });
                if let Some((n, w)) = picked {
                    self.anim.layer_text = n;
                    self.anim.value_text = nice(w);
                }
            }
        }
    }

    fn anim_footer(&mut self, ui: &mut egui::Ui, close: &mut bool) {
        if let Some(e) = &self.anim.error {
            ui.label(RichText::new(e).color(crate::theme::tokens_of(ui).danger));
        } else if let Some(n) = &self.anim.note {
            ui.label(RichText::new(n).weak());
        } else {
            // the line is kept when there is nothing to say, so the window does not change height
            ui.label(RichText::new(" ").weak());
        }
        ui.horizontal(|ui| {
            let b = ui.button("Timeline");
            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Open timeline window"));
            if crate::tips::on(b, "anim:Timeline window", "Timeline window", None).clicked() {
                self.anim_timeline_open();
            }
            let b = ui.button("Close");
            b.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, true, "Close animation window")
            });
            if crate::tips::on(b, "anim:Close", "Close", None).clicked() {
                *close = true;
            }
        });
    }
}
