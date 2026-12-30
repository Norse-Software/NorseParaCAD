//! The Sculpt tab (F14.2): making a sculpt of the open part, the brushes, the layers with their
//! stretch mode, the stretch heat map, the stretched areas, loose anchors, the frame, and the
//! health check with the exports. Everything the windows do is one of the `sculpt.*` commands
//! (the same an agent gives); the windows read the sculpts back with `sculpt.list`, so what is
//! shown is what the session holds.
//!
//! Commands are given one at a time, in order (each waits for the answer of the one before), so
//! a brush stroke that is many dabs is one undo step (`session.begin_group` ... `end_group`) and
//! the dabs land in the order they were made.

use std::collections::{HashMap, VecDeque};

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::shell::Shell;

/// What the Create Sculpt window says first: the two things a sculpt is made of.
pub const CREATE_EXPLAINED: [&str; 3] = [
    "A sculpt has two parts. The frame is the solid underneath: the bodies of your part, or a \
     simple box, cylinder or sphere. The skin is one fine mesh laid over the whole frame.",
    "You sculpt the skin, never the frame. Bodies that touch or overlap share one skin, so a \
     stroke runs across the joins as if they were one piece.",
    "Change the frame later (a size in Parameters, or Resize frame) and the skin follows it.",
];

/// What the status line says when the Sculpt tab is opened on a part with no sculpt yet.
pub const FIRST_HINT: &str = "Sculpt: Create Sculpt lays one skin over a frame (the bodies of the \
     part, or a box, cylinder or sphere); bodies that touch share the skin. Then pick a brush.";

/// What the tab says when there is a sculpt but no brush in the hand: a click on the skin does
/// not pick a side of it, a brush does the work (a tester could not sculpt with the mouse alone
/// without knowing this).
pub const BRUSH_HINT: &str = "Sculpt: pick a brush in the Brushes group (Draw, Smooth, Pinch, \
     Inflate, Flatten, Grab or Mask), then press and drag over the skin with the left button. \
     There is no side to pick first: the brush works where you drag. Without a brush the left \
     button turns the view.";

pub const W_CREATE: &str = "sculpt_create_window";
pub const W_BRUSH: &str = "sculpt_brush_window";
pub const W_LAYERS: &str = "sculpt_layers_window";
pub const W_STRETCH: &str = "sculpt_stretch_window";
pub const W_LOOSE: &str = "sculpt_loose_window";
pub const W_FRAME: &str = "sculpt_frame_window";
pub const W_HEALTH: &str = "sculpt_health_window";

/// The brushes, in the order of the ribbon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Brush {
    Draw,
    Smooth,
    Pinch,
    Inflate,
    Flatten,
    Grab,
    Mask,
}

impl Brush {
    pub const ALL: [Brush; 7] = [
        Brush::Draw,
        Brush::Smooth,
        Brush::Pinch,
        Brush::Inflate,
        Brush::Flatten,
        Brush::Grab,
        Brush::Mask,
    ];

    /// The ribbon label, and the name in the window.
    pub fn label(self) -> &'static str {
        match self {
            Brush::Draw => "Draw",
            Brush::Smooth => "Smooth",
            Brush::Pinch => "Pinch",
            Brush::Inflate => "Inflate",
            Brush::Flatten => "Flatten",
            Brush::Grab => "Grab",
            Brush::Mask => "Mask",
        }
    }

    /// The word the `sculpt.stroke` command knows it by.
    pub fn word(self) -> &'static str {
        match self {
            Brush::Draw => "draw",
            Brush::Smooth => "smooth",
            Brush::Pinch => "pinch",
            Brush::Inflate => "inflate",
            Brush::Flatten => "flatten",
            Brush::Grab => "grab",
            Brush::Mask => "mask",
        }
    }

    pub fn from_label(l: &str) -> Option<Brush> {
        Brush::ALL.into_iter().find(|b| b.label() == l)
    }
}

/// What a layer does when the sizes of the part change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StretchMode {
    KeepDepth,
    KeepProportions,
    Free,
}

impl StretchMode {
    pub const ALL: [StretchMode; 3] = [
        StretchMode::KeepDepth,
        StretchMode::KeepProportions,
        StretchMode::Free,
    ];

    pub fn label(self) -> &'static str {
        match self {
            StretchMode::KeepDepth => "Keep depth",
            StretchMode::KeepProportions => "Keep proportions",
            StretchMode::Free => "Free",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            StretchMode::KeepDepth => "keep_depth",
            StretchMode::KeepProportions => "keep_proportions",
            StretchMode::Free => "free",
        }
    }

    pub fn from_word(w: &str) -> StretchMode {
        match w {
            "keep_proportions" => StretchMode::KeepProportions,
            "free" => StretchMode::Free,
            _ => StretchMode::KeepDepth,
        }
    }

    /// A line in plain words for under the layer: what happens when the sizes change.
    pub fn explain(self) -> &'static str {
        match self {
            StretchMode::KeepDepth => {
                "When you change the sizes, bumps and dents keep their depth in millimetres."
            }
            StretchMode::KeepProportions => {
                "When you change the sizes, bumps and dents grow and shrink with the part."
            }
            StretchMode::Free => {
                "When you change the sizes, this layer is left as it is. You steer it yourself."
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LayerRow {
    pub name: String,
    pub mode: StretchMode,
    pub weight: f64,
    pub visible: bool,
    pub offsets: u64,
    pub strokes: u64,
    pub loose: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SculptRow {
    pub name: String,
    pub frame: Value,
    pub triangles: u64,
    pub volume: f64,
    pub layers: Vec<LayerRow>,
}

impl SculptRow {
    fn from_view(v: &sf_bridge::sculpt::SculptView, frame: Option<&Value>) -> SculptRow {
        SculptRow {
            name: v.name.clone(),
            frame: frame.cloned().unwrap_or_else(|| json!({"shape": v.frame})),
            triangles: v.triangles.len() as u64,
            volume: v.volume,
            layers: v
                .layers
                .iter()
                .map(|l| LayerRow {
                    name: l.name.clone(),
                    mode: StretchMode::from_word(&l.mode),
                    weight: l.weight,
                    visible: l.visible,
                    offsets: l.offsets as u64,
                    strokes: l.strokes as u64,
                    loose: l.loose as u64,
                })
                .collect(),
        }
    }

    /// `box`, `cylinder`, `sphere` (or what the engine calls a frame hung on a real body).
    pub fn shape(&self) -> &str {
        self.frame["shape"].as_str().unwrap_or("")
    }
}

/// A loose anchor, as the scene lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct LooseRow {
    pub layer: String,
    pub anchor: [u64; 3],
}

/// Which window a command's trouble is to be written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Where {
    Create,
    Brush,
    Layers,
    Stretch,
    Loose,
    Frame,
    Health,
}

/// A command waiting its turn.
#[derive(Debug, Clone)]
struct Queued {
    name: String,
    args: Value,
    place: Where,
}

pub struct SculptUi {
    pub create_open: bool,
    pub layers_open: bool,
    pub stretch_open: bool,
    pub loose_open: bool,
    pub frame_open: bool,
    pub health_open: bool,
    /// The sculpts of the document in front, as the session lists them.
    pub sculpts: Vec<SculptRow>,
    /// The sculpt worked on (its name) and the layer strokes go on (its name).
    pub current: Option<String>,
    pub layer: Option<String>,
    /// The text in the boxes of the windows.
    pub new_name: String,
    pub new_resolution: u32,
    pub new_layer: String,
    pub rename_to: String,
    /// What is wrong, in words, by window.
    pub errors: HashMap<Where, String>,
    /// What the session says about the loose anchors.
    pub loose: Vec<LooseRow>,
    /// The sculpt list was answered for this document and picture.
    pub asked: Option<(String, u64)>,
    queue: VecDeque<Queued>,
    in_flight: Option<Queued>,
    /// How many `sculpt.*` answers have come, for tests.
    pub answers: u64,
    /// The values of the weight sliders while they are dragged.
    pub weights: HashMap<String, f32>,
    /// The last answer of `sculpt.resize_frame` that had stretch figures: max ratio, above, total.
    pub last_stretch: Option<(f64, u64, u64)>,
    /// The brush in use (none: the left button turns the view), and its settings.
    pub brush: Option<Brush>,
    pub radius: f32,
    /// The depth of a dab at the middle of the brush in millimetres, and the share of the
    /// effect that is applied (0 to 1).
    pub depth: f32,
    pub strength: f32,
    pub falloff: Falloff,
    pub cut_in: bool,
    /// The brush stops where it would push the skin through itself (on by default).
    pub collide: bool,
    pub symmetry: [bool; 3],
    pub radial: u32,
    /// The stretch heat map is shown in the view, and the ratio above which an area is listed.
    pub heat: bool,
    pub threshold: f32,
    /// The stretched area picked in the list.
    pub area: Option<usize>,
    /// The sizes typed in the Resize frame window, by name.
    pub sizes: HashMap<&'static str, String>,
    /// The health window: the limits typed, the answer, and whether overhangs are painted.
    pub min_wall: String,
    pub overhang_angle: String,
    pub health: Option<Value>,
    pub show_overhangs: bool,
    pub show_thin: bool,
    /// The sculpt and the picture (revision) the answer in `health` was made for: the triangle
    /// numbers in it mean nothing for another picture.
    pub health_mark: Option<(String, u64)>,
    /// The loose anchor picked in the list, and the last file written.
    pub loose_pick: Option<usize>,
    pub exported: Option<String>,
    /// The Create Sculpt window: what the skin hangs on, which body, and the sizes of a frame.
    pub frame_kind: FrameKind,
    pub body_choice: Option<String>,
    pub create_sizes: HashMap<&'static str, String>,
    /// The place on the skin under the pointer while a brush is in use.
    pub hover: Option<sf_bridge::sculpt::SculptPick>,
    /// The tallest the inside of the brush bar has been while the Sculpt tab is in front: the
    /// bar keeps that height, so the 3D view under it keeps its size when a brush is picked,
    /// put down or changed (a view that changes size moves a camera the program framed).
    pub bar_h: f32,
    /// The width the kept height is for, and where the bar was drawn last (for the floating
    /// layout's cards and for tests).
    pub bar_w: f32,
    pub bar_rect: Option<eframe::egui::Rect>,
    /// The layout the bar was drawn in last (`bar_rect` is that layout's).
    pub bar_layout: Option<crate::theme::Layout>,
    /// A drag with a brush is under way, and where its touches go.
    pub stroking: bool,
    pub sampler: crate::sculptview::Sampler,
    pub last_dab: Option<[f64; 3]>,
    /// The grab being dragged: the place on the frame it holds (the parameters of the anchor it
    /// began on), the point of the skin it began on (the plane of the view through it is where
    /// the pointer is followed) and where the pointer was last in that plane.
    pub grab: Option<([f64; 3], [f64; 3], [f64; 3])>,
    /// How many drags were started and how many touches were given, for tests.
    pub drags: u64,
    pub dabs: u64,
    /// How many `sculpt.stroke` / `sculpt.strokes` commands were given to the session (a touch
    /// that waited for the one before it is joined to it, so this is far below `dabs` in a long
    /// fast drag).
    pub stroke_commands: u64,
    /// The triangles the heat map and the overhang overlay painted last time.
    pub painted_heat: usize,
    pub painted_overhang: usize,
    pub painted_thin: usize,
    pub painted_mask: usize,
    /// The heat map and the mask as they were painted last, kept while the skin, the camera
    /// and the view stay the same (painting them works over every triangle of the skin).
    pub overlays: Vec<crate::sculptview::KeptOverlay>,
    /// The resolution typed for a remesh.
    pub remesh_to: String,
    /// The frames of the sculpts as `sculpt.list` gave them (their sizes), by sculpt name.
    pub frames: HashMap<String, Value>,
    /// The commands given, newest last (the last 200), for tests and the log.
    pub sent: Vec<(String, Value)>,
    /// Where the Sculpt tab was last opened (Home, document, ribbon tab), so the first hint is
    /// given once each time the tab is opened.
    pub hint_at: Option<(bool, usize, usize)>,
    /// Where sculpting started (Home in front, the document in front, the ribbon tab): when
    /// any of them changes, sculpting ends (see `Shell::sculpt_leave_check`).
    pub mode_at: Option<(bool, usize, usize)>,
}

/// What the skin of a new sculpt hangs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameKind {
    Body,
    Box,
    Cylinder,
    Sphere,
}

impl FrameKind {
    pub const ALL: [FrameKind; 4] = [
        FrameKind::Body,
        FrameKind::Box,
        FrameKind::Cylinder,
        FrameKind::Sphere,
    ];

    pub fn label(self) -> &'static str {
        match self {
            FrameKind::Body => "The body of the part",
            FrameKind::Box => "A box",
            FrameKind::Cylinder => "A cylinder",
            FrameKind::Sphere => "A sphere",
        }
    }

    /// The sizes this frame has: the key of the command and what the window calls it.
    pub fn sizes(self) -> &'static [(&'static str, &'static str, &'static str)] {
        match self {
            FrameKind::Body => &[],
            FrameKind::Box => &[
                ("width", "Width (X)", "40"),
                ("depth", "Depth (Y)", "40"),
                ("height", "Height (Z)", "40"),
            ],
            FrameKind::Cylinder => &[("radius", "Radius", "20"), ("height", "Height (Z)", "40")],
            FrameKind::Sphere => &[("radius", "Radius", "20")],
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            FrameKind::Body => "body",
            FrameKind::Box => "box",
            FrameKind::Cylinder => "cylinder",
            FrameKind::Sphere => "sphere",
        }
    }
}

/// How a brush fades from the centre to its edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Falloff {
    Smooth,
    Linear,
    Sharp,
    Constant,
}

impl Falloff {
    pub const ALL: [Falloff; 4] = [
        Falloff::Smooth,
        Falloff::Linear,
        Falloff::Sharp,
        Falloff::Constant,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Falloff::Smooth => "Smooth",
            Falloff::Linear => "Linear",
            Falloff::Sharp => "Sharp",
            Falloff::Constant => "Constant",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Falloff::Smooth => "smooth",
            Falloff::Linear => "linear",
            Falloff::Sharp => "sharp",
            Falloff::Constant => "constant",
        }
    }
}

impl Default for SculptUi {
    fn default() -> Self {
        SculptUi {
            create_open: false,
            layers_open: false,
            stretch_open: false,
            loose_open: false,
            frame_open: false,
            health_open: false,
            sculpts: Vec::new(),
            current: None,
            layer: None,
            new_name: String::new(),
            new_resolution: 24,
            new_layer: String::new(),
            rename_to: String::new(),
            errors: HashMap::new(),
            loose: Vec::new(),
            asked: None,
            queue: VecDeque::new(),
            in_flight: None,
            answers: 0,
            weights: HashMap::new(),
            last_stretch: None,
            brush: None,
            radius: 8.0,
            depth: 1.0,
            strength: 1.0,
            falloff: Falloff::Smooth,
            cut_in: false,
            collide: true,
            symmetry: [false; 3],
            radial: 1,
            heat: false,
            threshold: 1.2,
            area: None,
            sizes: HashMap::new(),
            min_wall: "1.2".to_owned(),
            overhang_angle: "45".to_owned(),
            health: None,
            show_overhangs: false,
            show_thin: false,
            health_mark: None,
            loose_pick: None,
            exported: None,
            frame_kind: FrameKind::Body,
            body_choice: None,
            create_sizes: HashMap::new(),
            hover: None,
            bar_h: 0.0,
            bar_w: 0.0,
            bar_rect: None,
            bar_layout: None,
            stroking: false,
            sampler: crate::sculptview::Sampler::default(),
            last_dab: None,
            grab: None,
            drags: 0,
            dabs: 0,
            stroke_commands: 0,
            painted_heat: 0,
            painted_overhang: 0,
            painted_thin: 0,
            painted_mask: 0,
            overlays: Vec::new(),
            remesh_to: "32".to_owned(),
            frames: HashMap::new(),
            sent: Vec::new(),
            mode_at: None,
            hint_at: None,
        }
    }
}

/// Short tooltip helper: the keys of this tab all start with `sculpt:`.
fn tipped(r: egui::Response, key: &str, title: &str) -> egui::Response {
    crate::tips::on(r, &format!("sculpt:{key}"), title, None)
}

fn text_edit(ui: &mut egui::Ui, text: &mut String, name: &str, width: f32) -> egui::Response {
    let r = ui.add(egui::TextEdit::singleline(text).desired_width(width));
    r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, name));
    r
}

fn button(ui: &mut egui::Ui, label: &str, key: &str, enabled: bool) -> bool {
    let b = ui.add_enabled(enabled, egui::Button::new(label));
    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
    tipped(b, key, label).clicked()
}

fn error_line(ui: &mut egui::Ui, e: Option<&String>) {
    if let Some(e) = e {
        ui.label(RichText::new(e).color(crate::theme::tokens_of(ui).danger));
    }
}

/// The settings of the brush as a stroke takes them.
#[derive(Debug, Clone, Copy)]
pub struct BrushSettings {
    pub radius: f64,
    pub depth: f64,
    pub strength: f64,
    pub falloff: Falloff,
    pub cut_in: bool,
    /// Stop at surfaces (`brush.collide` of the stroke).
    pub collide: bool,
    pub mirror: [bool; 3],
    pub radial: u32,
}

impl SculptUi {
    pub fn settings(&self) -> BrushSettings {
        BrushSettings {
            radius: f64::from(self.radius),
            depth: f64::from(self.depth),
            strength: f64::from(self.strength),
            falloff: self.falloff,
            cut_in: self.cut_in,
            collide: self.collide,
            mirror: self.symmetry,
            radial: self.radial,
        }
    }

    /// The triangle numbers `sculpt.health` gave under `key` (`thin_triangles` or
    /// `overhang_triangles`) for this picture of the skin; none when the check was made for
    /// another picture (or sculpt), or left the list out.
    pub fn health_triangles(&self, key: &str, skin: &sf_bridge::sculpt::SculptView) -> Vec<usize> {
        let fresh = self
            .health_mark
            .as_ref()
            .is_some_and(|(n, r)| *n == skin.name && *r == skin.revision);
        if !fresh {
            return Vec::new();
        }
        let Some(list) = self.health.as_ref().and_then(|h| h[key].as_array()) else {
            return Vec::new();
        };
        list.iter()
            .filter_map(Value::as_u64)
            .map(|t| t as usize)
            .filter(|t| *t < skin.triangles.len())
            .collect()
    }

    /// The check in `health` was made for the picture of the skin that is shown now.
    pub fn health_is_fresh(&self, skin: &sf_bridge::sculpt::SculptView) -> bool {
        self.health.is_some()
            && self
                .health_mark
                .as_ref()
                .is_some_and(|(n, r)| *n == skin.name && *r == skin.revision)
    }

    /// The commands that wait for their turn: name and arguments, the next one first.
    pub fn queued(&self) -> Vec<(&str, &Value)> {
        self.queue
            .iter()
            .map(|q| (q.name.as_str(), &q.args))
            .collect()
    }

    /// How many commands wait for their turn.
    pub fn pending(&self) -> usize {
        self.queue.len()
    }

    /// The overhang limit typed in the health window (degrees; 45 when it is not a number).
    pub fn overhang_limit(&self) -> f64 {
        crate::sculptwin::parse_number(&self.overhang_angle)
            .filter(|a| (0.0..=90.0).contains(a))
            .unwrap_or(45.0)
    }

    pub fn sculpt(&self) -> Option<&SculptRow> {
        let name = self.current.as_deref()?;
        self.sculpts.iter().find(|s| s.name == name)
    }

    pub fn layer_row(&self) -> Option<&LayerRow> {
        let name = self.layer.as_deref()?;
        self.sculpt()?.layers.iter().find(|l| l.name == name)
    }

    /// Sculpting is going on: a brush is in the hand, a window of the tab is open, or the view
    /// is painted with the heat map or the health check.
    pub fn in_mode(&self) -> bool {
        self.brush.is_some()
            || self.create_open
            || self.layers_open
            || self.stretch_open
            || self.loose_open
            || self.frame_open
            || self.health_open
            || self.heat
            || self.show_overhangs
            || self.show_thin
    }

    /// The flag of one open window of the Sculpt tab (Esc closes them one at a time).
    pub fn tool_window_open_mut(&mut self) -> Option<&mut bool> {
        [
            &mut self.health_open,
            &mut self.frame_open,
            &mut self.loose_open,
            &mut self.stretch_open,
            &mut self.layers_open,
        ]
        .into_iter()
        .find(|f| **f)
    }

    /// Nothing is being sent and nothing waits.
    pub fn idle(&self) -> bool {
        self.queue.is_empty() && self.in_flight.is_none()
    }

    /// Choose the sculpt and layer to work on after the list changed: keep what is there.
    fn reselect(&mut self) {
        if !self
            .current
            .as_ref()
            .is_some_and(|c| self.sculpts.iter().any(|s| &s.name == c))
            && !self.sculpts.is_empty()
        {
            self.current = self.sculpts.first().map(|s| s.name.clone());
        }
        let layers: Vec<String> = self
            .sculpt()
            .map(|s| s.layers.iter().map(|l| l.name.clone()).collect())
            .unwrap_or_default();
        if !self.layer.as_ref().is_some_and(|l| layers.contains(l)) {
            self.layer = layers.last().cloned();
        }
        self.weights.retain(|k, _| layers.contains(k));
    }
}

/// The static name of a frame size (the keys of the size boxes).
fn k_static(k: &str) -> &'static str {
    match k {
        "width" => "width",
        "depth" => "depth",
        "height" => "height",
        _ => "radius",
    }
}

/// The ribbon labels of this tab that need a part to be in front.
pub fn is_label(label: &str) -> bool {
    Brush::from_label(label).is_some()
        || matches!(
            label,
            "Create Sculpt"
                | "Layers"
                | "Heat map"
                | "Stretched areas"
                | "Re-bake"
                | "Retarget"
                | "Loose anchors"
                | "Voxel Remesh"
                | "Resize frame"
                | "Health & Export"
        )
}

impl Shell {
    fn sculpt_doc(&self) -> Option<String> {
        if self.home {
            return None;
        }
        self.docs.get(self.active).and_then(|d| d.id.clone())
    }

    /// Give a command, in its turn. `doc` and (when there is one) `sculpt` are put into the
    /// arguments.
    pub fn sculpt_send(&mut self, name: &str, mut args: Value, place: Where) {
        let Some(doc) = self.sculpt_doc() else {
            return;
        };
        if name.starts_with("sculpt.") {
            args["doc"] = json!(doc);
        }
        if args.get("sculpt").is_none()
            && name.starts_with("sculpt.")
            && name != "sculpt.create"
            && name != "sculpt.list"
            && let Some(s) = &self.sculpt.current
        {
            args["sculpt"] = json!(s);
        }
        // what was wrong before is not said again over a new try
        if place != Where::Brush && place != Where::Layers {
            self.sculpt.errors.remove(&place);
        }
        self.sculpt.queue.push_back(Queued {
            name: name.to_owned(),
            args,
            place,
        });
    }

    /// The most strokes `sculpt.strokes` takes in one command.
    pub const MAX_STROKES: usize = 5000;

    /// Give one touch of a brush as a `sculpt.stroke` (`stroke` has the fields of the command
    /// without `doc` and `sculpt`). When the touch before it still waits in the queue (the
    /// session is busy), the two become one `sculpt.strokes`, and the next ones are added to it,
    /// so a fast drag does not pile up a command per touch. The strokes are done in order, as
    /// one undo step and one rebuild.
    pub fn sculpt_stroke(&mut self, stroke: Value) {
        let current = self.sculpt.current.clone().map(Value::from);
        if let Some(back) = self.sculpt.queue.back_mut()
            && back.place == Where::Brush
            && Some(&back.args["sculpt"]) == current.as_ref()
        {
            // a step of a grab that waits behind another of the same grab is added to it
            if back.name == "sculpt.stroke" && crate::sculptview::join_grab(&mut back.args, &stroke)
            {
                return;
            }
            if back.name == "sculpt.strokes"
                && let Some(last) = back.args["strokes"]
                    .as_array_mut()
                    .and_then(|l| l.last_mut())
                && crate::sculptview::join_grab(last, &stroke)
            {
                return;
            }
            if back.name == "sculpt.stroke" {
                let mut first = back.args.clone();
                if let Some(o) = first.as_object_mut() {
                    o.remove("doc");
                    o.remove("sculpt");
                }
                back.args["strokes"] = json!([first, stroke]);
                if let Some(o) = back.args.as_object_mut() {
                    for k in [
                        "layer", "at_point", "centre", "radius", "depth", "brush", "symmetry",
                        "drag",
                    ] {
                        o.remove(k);
                    }
                }
                back.name = "sculpt.strokes".to_owned();
                return;
            }
            if back.name == "sculpt.strokes"
                && let Some(list) = back.args["strokes"].as_array_mut()
                && list.len() < Self::MAX_STROKES
            {
                list.push(stroke);
                return;
            }
        }
        self.sculpt_send("sculpt.stroke", stroke, Where::Brush);
    }

    fn sculpt_pump(&mut self) {
        if self.sculpt.in_flight.is_some() {
            return;
        }
        let Some(q) = self.sculpt.queue.pop_front() else {
            return;
        };
        if let Some(l) = &self.live {
            l.command(&q.name, q.args.clone());
            if q.name == "sculpt.stroke" || q.name == "sculpt.strokes" {
                self.sculpt.stroke_commands += 1;
            }
            self.sculpt.sent.push((q.name.clone(), q.args.clone()));
            if self.sculpt.sent.len() > 200 {
                self.sculpt.sent.remove(0);
            }
            self.sculpt.in_flight = Some(q);
        } else {
            self.sculpt.queue.clear();
        }
    }

    /// The ribbon buttons of the Sculpt tab. `true`: it was one of them.
    pub fn sculpt_button(&mut self, name: &str) -> bool {
        if !is_label(name) {
            return false;
        }
        if self.command_target_part().is_err() {
            return true;
        }
        let has = self.sculpt.sculpt().is_some();
        if let Some(b) = Brush::from_label(name) {
            if !has {
                self.status = format!("{name}: make a sculpt first (Create Sculpt)");
                return true;
            }
            self.sculpt_brush_set(b);
            return true;
        }
        match name {
            "Create Sculpt" => {
                // an Extrude (or another feature) being made shows the part as it would be, but
                // the body is not made until the person says OK: say so, change nothing
                if let Some(d) = &self.dialog
                    && self
                        .docs
                        .get(self.active)
                        .is_some_and(|x| x.preview.is_some())
                {
                    self.status = format!("Finish the {} first: press OK or Cancel", d.spec.button);
                    return true;
                }
                self.sculpt.create_open = true;
                self.sculpt.errors.remove(&Where::Create);
                if self.sculpt.new_name.is_empty() {
                    let mut n = 1;
                    while self
                        .sculpt
                        .sculpts
                        .iter()
                        .any(|s| s.name == format!("Sculpt{n}"))
                    {
                        n += 1;
                    }
                    self.sculpt.new_name = format!("Sculpt{n}");
                }
                self.status = "Create Sculpt: choose a name and how fine the skin is".into();
            }
            "Layers" => self.sculpt.layers_open = !self.sculpt.layers_open,
            "Stretched areas" => self.sculpt.stretch_open = !self.sculpt.stretch_open,
            "Loose anchors" => {
                self.sculpt.loose_open = !self.sculpt.loose_open;
                self.sculpt.asked = None;
            }
            "Resize frame" => {
                self.sculpt.frame_open = !self.sculpt.frame_open;
                self.sculpt.asked = None;
            }
            "Health & Export" => self.sculpt.health_open = !self.sculpt.health_open,
            _ => {
                if !has {
                    self.status = format!("{name}: make a sculpt first (Create Sculpt)");
                    return true;
                }
                self.sculpt_other(name);
            }
        }
        true
    }

    /// Buttons that need a sculpt: the heat map and re-bake / retarget.
    fn sculpt_other(&mut self, name: &str) {
        match name {
            "Heat map" => {
                self.sculpt.heat = !self.sculpt.heat;
                for d in &mut self.docs {
                    d.dirty = true;
                }
                self.status = if self.sculpt.heat {
                    "Heat map: blue is not stretched, red is stretched most".into()
                } else {
                    "Heat map is off".into()
                };
            }
            "Re-bake" => {
                self.sculpt_send("sculpt.rebake", json!({}), Where::Stretch);
                self.status = "Re-bake...".into();
            }
            "Retarget" => {
                self.sculpt_send("sculpt.retarget", json!({}), Where::Stretch);
                self.status = "Retarget...".into();
            }
            "Voxel Remesh" => self.sculpt_voxel_remesh(),
            _ => {}
        }
    }

    /// Voxel remesh of the sculpt in front (button *Voxel Remesh*, or Ctrl+R on the Sculpt tab):
    /// a new, even skin over the whole volume, overlapping parts melted into one. The session
    /// works on it while the window goes on; the status line says so until the answer comes.
    pub fn sculpt_voxel_remesh(&mut self) {
        if self.sculpt.current.is_none() {
            self.status = "Voxel Remesh: make a sculpt first (Create Sculpt)".into();
            return;
        }
        self.sculpt_send("sculpt.voxel_remesh", json!({}), Where::Stretch);
        self.status = "Voxel remesh: making an even skin over the whole volume...".into();
    }

    /// The brush buttons: pick the brush, or put it down again by pressing it a second time.
    pub fn sculpt_brush_set(&mut self, b: Brush) {
        if self.sculpt.brush == Some(b) {
            self.sculpt.brush = None;
            self.sculpt_end_drag();
            self.status = format!("{} is off: the left button turns the view", b.label());
            return;
        }
        self.sculpt.brush = Some(b);
        self.status = format!("{}: drag over the model to sculpt (Esc to stop)", b.label());
        if self.sculpt.layer.is_none() {
            self.status = format!("{}: add a layer first (Layers)", b.label());
        }
    }

    /// The answers to the commands of this tab. `true`: nothing more to do with it.
    pub fn sculpt_answered(&mut self, name: &str, result: &Value) -> bool {
        let Some(q) = self.sculpt.in_flight.clone() else {
            return false;
        };
        if q.name != name {
            return false;
        }
        self.sculpt.in_flight = None;
        self.sculpt.answers += 1;
        let ok = result["ok"] == json!(true);
        if !ok {
            let msg = result["error"]["message"]
                .as_str()
                .unwrap_or("The sculpt command failed.")
                .to_owned();
            self.sculpt.errors.insert(q.place, msg.clone());
            self.status = format!("{name}: {msg}");
            // a group left open would swallow what comes next
            if name != "session.end_group" && self.sculpt.queue.is_empty() && name != "sculpt.list"
            {
                // nothing to close
            }
            return true;
        }
        self.sculpt.errors.remove(&q.place);
        let r = &result["result"];
        match name {
            "sculpt.list" => {
                // the sizes of the frames, for the Resize frame window; the rest comes with the scene
                for row in r["sculpts"].as_array().into_iter().flatten() {
                    let name = row["sculpt"].as_str().unwrap_or("").to_owned();
                    let old = self.sculpt.frames.get(&name).cloned();
                    if old.as_ref() != Some(&row["frame"]) {
                        // a size the person has not touched follows the frame; one being typed stays
                        for k in ["width", "depth", "height", "radius"] {
                            let was = old
                                .as_ref()
                                .and_then(|f| f[k].as_f64())
                                .map(crate::sheetui::nice);
                            let now = row["frame"][k].as_f64().map(crate::sheetui::nice);
                            if let Some(now) = now {
                                let typed = self.sculpt.sizes.get(k).cloned();
                                if typed.as_deref().is_none_or(str::is_empty) || typed == was {
                                    self.sculpt.sizes.insert(k_static(k), now);
                                }
                            }
                        }
                        self.sculpt.frames.insert(name, row["frame"].clone());
                    }
                }
            }
            "sculpt.create" => {
                self.sculpt.create_open = false;
                self.sculpt.current = r["sculpt"].as_str().map(str::to_owned);
                self.sculpt.layer = None;
                self.status = format!(
                    "Made the sculpt {}. Now pick a brush (Draw, Smooth ...) and drag over the skin",
                    r["sculpt"].as_str().unwrap_or("")
                );
                self.sculpt.asked = None;
                // strokes go on a layer: the first one is made for the person
                self.sculpt_send(
                    "sculpt.layer_add",
                    json!({"name": "Layer 1", "sculpt": r["sculpt"]}),
                    Where::Layers,
                );
            }
            "sculpt.layer_add" | "sculpt.layer_rename" => {
                // the layer just made (or renamed) is the one strokes go on
                if let Some(n) = r["layer"]["name"].as_str() {
                    self.sculpt.layer = Some(n.to_owned());
                }
            }
            "sculpt.resize_frame" => {
                let s = &r["stretch"];
                self.sculpt.last_stretch = Some((
                    s["max_ratio"].as_f64().unwrap_or(1.0),
                    s["anchors_above"].as_u64().unwrap_or(0),
                    s["anchors"].as_u64().unwrap_or(0),
                ));
                self.status = "The frame has the new sizes".into();
            }
            "sculpt.health" => {
                let mut h = r.clone();
                h["warnings"] = result["warnings"].clone();
                self.sculpt.health_mark = r["sculpt"].as_str().and_then(|n| {
                    let view = self
                        .docs
                        .get(self.active)?
                        .sculpts
                        .iter()
                        .find(|s| s.name == n)?;
                    Some((n.to_owned(), view.revision))
                });
                self.sculpt.health = Some(h);
            }
            "sculpt.mesh" => {
                self.sculpt.exported = r["files"][0].as_str().map(str::to_owned);
                self.status = format!(
                    "Wrote {}",
                    self.sculpt.exported.as_deref().unwrap_or("the file")
                );
            }
            _ => {}
        }
        true
    }

    /// Ask for the sizes of the frames when the Resize frame window is open and the session's
    /// picture of the document has changed.
    fn sculpt_refresh(&mut self) {
        let now = self
            .docs
            .get(self.active)
            .and_then(|d| Some((d.id.clone()?, d.scene_gen)));
        if self.home
            || now.is_none()
            || now == self.sculpt.asked
            || self.live.is_none()
            || !self.sculpt.frame_open
        {
            return;
        }
        if !self.docs[self.active].session || self.docs[self.active].kind != crate::docs::Kind::Part
        {
            return;
        }
        self.sculpt.asked = now;
        self.sculpt_send("sculpt.list", json!({}), Where::Layers);
    }

    /// Sculpting ends when the person goes to another ribbon tab, another document or Home, as
    /// a sketch is left when its tab is: the brush is put down (the left button turns the view
    /// again), the windows of the Sculpt tab close and the heat map and health colours go. The
    /// sculpt itself, its layers and what was checked stay. Called every frame.
    pub fn sculpt_leave_check(&mut self) {
        let at = (self.home, self.active, self.ribbon_tab);
        // the first hint, each time the tab is opened on a part with no sculpt; on a part with
        // one and no brush in the hand, how to sculpt with the mouse
        if !self.on_sculpt_tab() {
            self.sculpt.hint_at = None;
        } else if self.sculpt.hint_at != Some(at) {
            self.sculpt.hint_at = Some(at);
            if self.docs[self.active].sculpts.is_empty() {
                self.status = FIRST_HINT.into();
            } else if self.sculpt.brush.is_none() {
                self.status = BRUSH_HINT.into();
            }
        }
        if !self.sculpt.in_mode() {
            self.sculpt.mode_at = None;
            return;
        }
        match self.sculpt.mode_at {
            None => self.sculpt.mode_at = Some(at),
            Some(was) if was != at => self.sculpt_leave(),
            Some(_) => {}
        }
    }

    /// The Sculpt tab of a part is in front.
    pub fn on_sculpt_tab(&self) -> bool {
        !self.home
            && self.docs.get(self.active).is_some_and(|d| {
                d.kind != crate::docs::Kind::Assembly
                    && crate::ribbon::tabs_now(false, self.ribbon_before_sketch.is_some())
                        .get(self.ribbon_tab)
                        == Some(&"Sculpt")
            })
    }

    /// End sculpting (see `sculpt_leave_check`).
    pub fn sculpt_leave(&mut self) {
        self.sculpt_end_drag();
        let had_brush = self.sculpt.brush.take().is_some();
        if std::mem::take(&mut self.sculpt.heat) {
            for d in &mut self.docs {
                d.dirty = true;
            }
        }
        let s = &mut self.sculpt;
        s.create_open = false;
        s.layers_open = false;
        s.stretch_open = false;
        s.loose_open = false;
        s.frame_open = false;
        s.health_open = false;
        s.show_overhangs = false;
        s.show_thin = false;
        s.asked = None;
        s.mode_at = None;
        self.status = if had_brush {
            "Sculpting ended: the brush is put down and the left button turns the view again".into()
        } else {
            "The windows of the Sculpt tab were closed: open them again from the Sculpt tab".into()
        };
    }

    /// All the windows of the tab.
    pub fn sculpt_ui(&mut self, ctx: &egui::Context) {
        self.sculpt_leave_check();
        if self.sculpt.brush.is_some() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.sculpt.brush = None;
            self.sculpt_end_drag();
            self.status = "Sculpting is off: the left button turns the view".into();
        }
        // Ctrl+R on the Sculpt tab: voxel remesh (not while a text field takes the keys)
        if self.on_sculpt_tab()
            && !ctx.egui_wants_keyboard_input()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::R))
        {
            self.sculpt_voxel_remesh();
        }
        self.sculpt_refresh();
        self.sculpt_from_scene();
        self.sculpt_pump();
        self.sculpt_create_window(ctx);
        self.sculpt_layers_window(ctx);
        self.sculpt_windows(ctx);
    }

    /// The sculpt worked on, as the scene of the document in front has it.
    /// The corners of the 3D view the windows of the tab start in (they can be moved): the
    /// brush panel at the top left, the layers and the frame at the top right, the lists and
    /// the health check at the bottom right. Inside the view, so the side panels stay free.
    pub fn sculpt_corners(&self) -> (egui::Pos2, egui::Pos2, egui::Pos2) {
        // (in the floating layout: the part of the view the cards leave free)
        if self.layout == crate::theme::Layout::Floating {
            let r = self.side_room().0;
            return (
                r.min + egui::vec2(12.0, 12.0),
                egui::pos2(r.max.x - 12.0, r.min.y + 12.0),
                egui::pos2(r.max.x - 12.0, r.max.y - 12.0),
            );
        }
        let r = self
            .viewport_rects
            .get(&self.active)
            .copied()
            .unwrap_or_else(|| {
                egui::Rect::from_min_size(egui::pos2(0.0, 120.0), egui::vec2(900.0, 640.0))
            });
        (
            r.min + egui::vec2(12.0, 12.0),
            egui::pos2(r.max.x - 12.0, r.min.y + 12.0),
            egui::pos2(r.max.x - 12.0, r.max.y - 12.0),
        )
    }

    pub fn sculpt_view(&self) -> Option<&sf_bridge::sculpt::SculptView> {
        let doc = self.docs.get(self.active)?;
        let name = self.sculpt.current.as_deref()?;
        doc.sculpts.iter().find(|s| s.name == name)
    }

    /// What the scene says that the windows show: the loose anchors.
    fn sculpt_from_scene(&mut self) {
        let rows: Vec<SculptRow> = if self.home {
            Vec::new()
        } else {
            self.docs
                .get(self.active)
                .map(|d| {
                    d.sculpts
                        .iter()
                        .map(|v| SculptRow::from_view(v, self.sculpt.frames.get(&v.name)))
                        .collect()
                })
                .unwrap_or_default()
        };
        if rows != self.sculpt.sculpts {
            self.sculpt.sculpts = rows;
            self.sculpt.reselect();
        }
        let loose: Vec<LooseRow> = self
            .sculpt_view()
            .map(|v| {
                v.loose
                    .iter()
                    .map(|l| LooseRow {
                        layer: l.layer.clone(),
                        anchor: l.anchor.map(u64::from),
                    })
                    .collect()
            })
            .unwrap_or_default();
        if loose != self.sculpt.loose {
            self.sculpt.loose = loose;
            self.sculpt.loose_pick = None;
        }
    }

    /// The stretched areas of the sculpt in front (none: nothing is stretched or no data).
    pub fn sculpt_areas(&self) -> Option<Vec<crate::sculptwin::Area>> {
        let v = self.sculpt_view()?;
        let points: Vec<[f64; 3]> = v.positions.iter().map(|p| p.map(f64::from)).collect();
        let ratio: Vec<f64> = v.heat.iter().map(|h| f64::from(*h)).collect();
        Some(crate::sculptwin::stretched_areas(
            &points,
            &v.triangles,
            &ratio,
            f64::from(self.sculpt.threshold),
        ))
    }

    /// The person picked a file for an export of the sculpt: write it.
    pub fn sculpt_export_picked(&mut self, format: &str, path: &std::path::Path) {
        self.sculpt_send(
            "sculpt.mesh",
            json!({"path": path.display().to_string(), "format": format}),
            Where::Health,
        );
        self.status = "Export...".into();
    }

    fn sculpt_create_window(&mut self, ctx: &egui::Context) {
        if !self.sculpt.create_open {
            return;
        }
        let (mut go, mut cancel) = (false, false);
        let body_names: Vec<String> = self
            .docs
            .get(self.active)
            .map(|d| d.solids().map(|b| b.name.clone()).collect())
            .unwrap_or_default();
        // in the dialog shell: the title row (with the close cross), the body and the footer
        // with Create as the one primary (run 3: a centred egui title and no primary)
        let head = crate::dialogshell::Head::new("Create Sculpt").closable();
        // (in the middle of the view, not the window: not over the ribbon at 125 % in 1280x720)
        let win = self.centred_fitting(
            ctx,
            egui::Window::new("Create Sculpt").resizable(false),
            egui::Id::new(W_CREATE),
        );
        let shown = crate::dialogshell::show(ctx, egui::Id::new(W_CREATE), win, &head, |ui| {
            ui.set_min_width(300.0);
            for line in CREATE_EXPLAINED {
                ui.label(line);
            }
            ui.horizontal(|ui| {
                ui.label("Name");
                let name = &mut self.sculpt.new_name;
                text_edit(ui, name, "Sculpt name", 180.0);
            });
            ui.horizontal(|ui| {
                ui.label("Frame");
                let mut k = self.sculpt.frame_kind;
                let combo = egui::ComboBox::from_id_salt("sculpt_frame_kind")
                    .selected_text(k.label())
                    .show_ui(ui, |ui| {
                        for o in FrameKind::ALL {
                            ui.selectable_value(&mut k, o, o.label());
                        }
                    });
                combo
                    .response
                    .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "Skin frame"));
                tipped(combo.response, "Skin frame", "Skin frame");
                self.sculpt.frame_kind = k;
            });
            if self.sculpt.frame_kind == FrameKind::Body {
                if body_names.is_empty() {
                    ui.colored_label(
                        crate::theme::tokens_of(ui).danger,
                        "No 3D body found. Extrude a sketch in 3D Model first.",
                    );
                }
                if body_names.len() > 1 {
                    ui.horizontal(|ui| {
                        ui.label("Body");
                        let mut choice = self
                            .sculpt
                            .body_choice
                            .clone()
                            .unwrap_or_else(|| body_names[0].clone());
                        let combo = egui::ComboBox::from_id_salt("sculpt_body_choice")
                            .selected_text(choice.clone())
                            .show_ui(ui, |ui| {
                                for n in &body_names {
                                    ui.selectable_value(&mut choice, n.clone(), n);
                                }
                            });
                        combo.response.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::ComboBox, true, "Skin body")
                        });
                        self.sculpt.body_choice = Some(choice);
                    });
                }
            } else {
                for (k, label, start) in self.sculpt.frame_kind.sizes() {
                    ui.horizontal(|ui| {
                        ui.label(*label);
                        let t = self
                            .sculpt
                            .create_sizes
                            .entry(k)
                            .or_insert_with(|| (*start).to_owned());
                        text_edit(ui, t, &format!("Frame {label}"), 80.0);
                    });
                }
            }
            ui.horizontal(|ui| {
                ui.label("Resolution");
                // (the label before it names it; the slider's own text said it again)
                let r = crate::theme::paint::slider(
                    ui,
                    egui::Slider::new(&mut self.sculpt.new_resolution, 4..=96),
                );
                let v = f64::from(self.sculpt.new_resolution);
                r.widget_info(|| WidgetInfo::slider(true, v, "Resolution"));
                tipped(r, "Resolution", "Resolution");
            });
            error_line(ui, self.sculpt.errors.get(&Where::Create));
            crate::dialogshell::footer(ui, Some(crate::dialogshell::ESC_HINT), |ui| {
                let b = crate::dialogshell::primary_button(ui, "Create", true);
                go = tipped(b, "Create", "Create").clicked();
                let b = crate::dialogshell::secondary_button(ui, "Cancel", true);
                cancel = tipped(b, "Cancel", "Cancel").clicked();
            });
        });
        cancel |= shown.closed;
        if cancel {
            self.sculpt.create_open = false;
        }
        if go {
            let name = self.sculpt.new_name.clone();
            let n = self.sculpt.new_resolution;
            match self.sculpt_create_args(&name, n) {
                Ok(args) => self.sculpt_send("sculpt.create", args, Where::Create),
                Err(e) => {
                    self.sculpt.errors.insert(Where::Create, e);
                }
            }
        }
    }

    /// The arguments of `sculpt.create` for what the window says, or the trouble in words.
    fn sculpt_create_args(&self, name: &str, resolution: u32) -> Result<Value, String> {
        let kind = self.sculpt.frame_kind;
        if kind == FrameKind::Body {
            let mut frame = json!({"kind": "body"});
            let bodies = self.docs.get(self.active).map_or(0, |d| d.bodies.len());
            if bodies > 1
                && let Some(b) = &self.sculpt.body_choice
            {
                frame["body"] = json!(b);
            }
            return Ok(json!({"name": name, "frame": frame, "resolution": resolution}));
        }
        let mut args = json!({"name": name, "shape": kind.word(), "resolution": resolution});
        for (k, label, start) in kind.sizes() {
            let text = self
                .sculpt
                .create_sizes
                .get(k)
                .cloned()
                .unwrap_or_else(|| (*start).to_owned());
            match crate::sculptwin::parse_number(&text) {
                Some(x) => args[*k] = json!(x),
                None => return Err(format!("{label}: type a number, for example 40.")),
            }
        }
        Ok(args)
    }

    fn sculpt_layers_window(&mut self, ctx: &egui::Context) {
        if !self.sculpt.layers_open {
            return;
        }
        let mut sends: Vec<(&'static str, Value)> = Vec::new();
        let mut pick: Option<String> = None;
        let spot_top = self.sculpt_corners().1;
        egui::Window::new("Sculpt layers")
            .id(egui::Id::new(W_LAYERS))
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::RIGHT_TOP)
            .default_pos(spot_top)
            // (inside the view when it has room: not over the ribbon or the status bar)
            .constrain_to(self.tool_window_keep(ctx, egui::Id::new(W_LAYERS)))
            .show(ctx, |ui| {
                ui.set_min_width(380.0);
                let Some(sc) = self.sculpt.sculpt().cloned() else {
                    crate::theme::panel::empty(ui, "There is no sculpt yet. Press Create Sculpt.");
                    return;
                };
                crate::theme::panel::title(ui, format!("Sculpt: {}", sc.name));
                if sc.layers.is_empty() {
                    crate::theme::panel::empty(ui, "No layers yet. Add one, then sculpt on it.");
                }
                for l in &sc.layers {
                    ui.horizontal(|ui| {
                        let mut vis = l.visible;
                        let r = crate::theme::paint::checkbox(ui, &mut vis, "");
                        r.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::Checkbox,
                                true,
                                l.visible,
                                format!("Show layer {}", l.name),
                            )
                        });
                        if tipped(r, "Show layer", &format!("Show layer {}", l.name)).clicked() {
                            sends.push((
                                "sculpt.layer_set_visible",
                                json!({"layer": l.name, "visible": vis}),
                            ));
                        }
                        let selected = self.sculpt.layer.as_deref() == Some(l.name.as_str());
                        let r = crate::theme::paint::selectable_row(ui, selected, l.name.as_str());
                        r.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::SelectableLabel,
                                true,
                                selected,
                                format!("Layer {}", l.name),
                            )
                        });
                        if r.clicked() {
                            pick = Some(l.name.clone());
                        }
                        let mut mode = l.mode;
                        let combo = egui::ComboBox::from_id_salt(("sculpt_mode", &l.name))
                            .selected_text(l.mode.label())
                            .show_ui(ui, |ui| {
                                for m in StretchMode::ALL {
                                    let r = ui.selectable_value(&mut mode, m, m.label());
                                    tipped(r, m.label(), m.label());
                                }
                            });
                        combo.response.widget_info(|| {
                            WidgetInfo::labeled(
                                WidgetType::ComboBox,
                                true,
                                format!("Stretch mode of {}", l.name),
                            )
                        });
                        tipped(
                            combo.response,
                            "Stretch mode",
                            &format!("Stretch mode of {}", l.name),
                        );
                        if mode != l.mode {
                            sends.push((
                                "sculpt.layer_set_mode",
                                json!({"layer": l.name, "mode": mode.word()}),
                            ));
                        }
                    });
                    ui.horizontal(|ui| {
                        crate::theme::panel::indent(ui, 1);
                        let w = self
                            .sculpt
                            .weights
                            .entry(l.name.clone())
                            .or_insert(l.weight as f32);
                        let before = *w;
                        let r = crate::theme::paint::slider(
                            ui,
                            egui::Slider::new(w, 0.0..=1.0)
                                .text(format!("Weight of {}", l.name))
                                .fixed_decimals(2),
                        );
                        let commit = r.drag_stopped() || (r.changed() && !r.dragged());
                        let value = *w;
                        tipped(r, "Layer weight", &format!("Weight of {}", l.name));
                        if commit && (f64::from(value) - l.weight).abs() > 1e-6 {
                            sends.push((
                                "sculpt.layer_set_weight",
                                json!({"layer": l.name, "weight": f64::from(value)}),
                            ));
                        }
                        let _ = before;
                    });
                    if self.sculpt.layer.as_deref() == Some(l.name.as_str()) {
                        ui.horizontal(|ui| {
                            crate::theme::panel::indent(ui, 1);
                            crate::theme::panel::note(ui, l.mode.explain());
                        });
                    }
                }
                ui.separator();
                ui.horizontal(|ui| {
                    text_edit(ui, &mut self.sculpt.new_layer, "New layer name", 130.0);
                    let name = self.sculpt.new_layer.trim().to_owned();
                    if button(ui, "Add layer", "Add layer", true) {
                        let name = if name.is_empty() {
                            format!("Layer{}", sc.layers.len() + 1)
                        } else {
                            name
                        };
                        sends.push(("sculpt.layer_add", json!({"name": name})));
                        self.sculpt.new_layer.clear();
                    }
                });
                let have = self.sculpt.layer.clone();
                ui.horizontal(|ui| {
                    text_edit(ui, &mut self.sculpt.rename_to, "Layer new name", 130.0);
                    if button(ui, "Rename layer", "Rename layer", have.is_some())
                        && let Some(l) = &have
                    {
                        sends.push((
                            "sculpt.layer_rename",
                            json!({"layer": l, "new_name": self.sculpt.rename_to.trim()}),
                        ));
                        self.sculpt.rename_to.clear();
                    }
                    if button(ui, "Delete layer", "Delete layer", have.is_some())
                        && let Some(l) = &have
                    {
                        sends.push(("sculpt.layer_remove", json!({"layer": l})));
                    }
                });
                error_line(ui, self.sculpt.errors.get(&Where::Layers));
            });
        if let Some(p) = pick {
            self.sculpt.layer = Some(p);
        }
        for (n, a) in sends {
            self.sculpt_send(n, a, Where::Layers);
        }
    }
}
