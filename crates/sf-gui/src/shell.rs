//! The window's contents: documents, the panels that show the active one, and the 3D view.

use std::collections::{HashMap, HashSet};

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, WidgetInfo, WidgetType};
use eframe::egui_wgpu::RenderState;
use eframe::wgpu;
use sf_viewport::Viewport;

use crate::docs::{Doc, Kind, Sel};
use crate::icons::{Icons, size};
use crate::ribbon::Edition;
use crate::viewcube;
use sf_nav::nav::{Action as NavAction, Move, Nav};
use sf_nav::overlay::Button;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tab {
    Model,
    Properties,
    Agent,
    View,
}

/// What the card holds for one document's view.
pub struct ViewGpu {
    vp: Viewport,
    view: wgpu::TextureView,
    size: (u32, u32),
    id: egui::TextureId,
    last_hover: Option<(i32, i32)>,
    hidden: HashSet<u32>,
    synced_gen: u64,
}

impl ViewGpu {
    /// The id of the view's texture in egui's renderer.
    pub fn texture_id(&self) -> egui::TextureId {
        self.id
    }
}

/// What the person asked of a feature in the tree.
#[derive(Debug, Clone, PartialEq)]
enum FeatureAct {
    Suppress(i64, bool),
    Remove(i64),
    Move(i64, usize),
    Rename(i64, String),
    Rollback(Option<usize>),
}

/// How many components were checked, and the pairs that overlap: a, b and the volume.
pub type Overlaps = (usize, Vec<(String, String, f64)>);

pub struct Shell {
    pub docs: Vec<Doc>,
    pub active: usize,
    pub views: HashMap<usize, ViewGpu>,
    pub render: Option<RenderState>,
    pub status: String,
    pub ribbon_tab: usize,
    /// The document and kind the ribbon last picked a tab for (a drawing or a cutting sheet
    /// brought to the front shows the Manage tab).
    pub ribbon_doc_seen: Option<(usize, Option<sf_core::model::DocKind>)>,
    /// The tab that was in front when the Sketch tab came: it is brought back when the sketch is
    /// finished (`None` while no sketch is open).
    pub ribbon_before_sketch: Option<usize>,
    pub dark: bool,
    pub show_edges: bool,
    /// How the surfaces are drawn: shaded, shaded with the triangle edges over it, or the edges
    /// alone (the Wireframe button of the Sculpt and View tabs, and its key). One setting for
    /// every view; it is kept between runs.
    pub wire: sf_viewport::WireMode,
    /// More triangles than this in view and the wire shows only the sharp edges.
    pub wire_cap: usize,
    /// The reduced wire has been announced in the status line (until the picture is whole again).
    wire_reduced_said: bool,
    /// How the navigation cube is painted.
    pub cube_style: viewcube::CubeStyle,
    pub viewport_rects: HashMap<usize, Rect>,
    /// Where the pointer was over each view the last time it was looked at, for a window with no graphics card.
    cpu_hover: HashMap<usize, Option<(i32, i32)>>,
    pub renders: u64,
    pub picks: u64,
    pub last_pick_ms: f64,
    pub pick_ms_sum: f64,
    pub draw_ms_sum: f64,
    pub log: Vec<String>,
    pub live: Option<crate::live::Live>,
    pub icons: Icons,
    /// The size of the whole window's interface, 1.0 to 2.0.
    pub ui_scale: f32,
    pub edition: Edition,
    /// The person asked to leave.
    pub quit: bool,
    /// Leaving with documents that have changes: the questions asked one by one (`quitprompt`).
    pub quitting: Option<crate::quitprompt::Quitting>,
    /// Whether the window may start other programs (the browser for the release page, the new
    /// AppImage after an update). Set by the program's `main`; a test window starts nothing.
    pub spawns_processes: bool,
    /// Restart now was pressed: the AppImage to start once the window has closed (`updateui`).
    pub update_restart: Option<std::path::PathBuf>,
    /// The AppImage that was (or, in a test, would have been) started on leaving.
    pub update_restarted: Option<std::path::PathBuf>,
    /// Autosave of documents with changes, and the copies of a program that stopped.
    pub autosave: crate::autosave::Autosave,
    /// What the last run said when it crashed (shown with the recovered documents).
    pub crash_note: Option<String>,
    /// Memory errors of the graphics card, seen by the device's handler (`gpumem`).
    pub gpu_watch: std::sync::Arc<crate::gpumem::Watch>,
    /// Set while the graphics memory is full: the window and the attempts to draw again.
    pub gpu_full: Option<crate::gpumem::Full>,
    /// Copy diagnostics, and what the status line said last (for the log).
    pub diag: crate::diagnostics::DiagUi,
    /// Numbers handed out to documents that have no file yet, per kind (part, assembly, other).
    untitled: [usize; 4],
    /// The document the session said was active last time, so a switch is told from a repeat.
    last_active: Option<String>,
    /// The document a feature dialog was opened on: the dialog closes when another is shown.
    pub(crate) dialog_doc: Option<String>,
    /// A cutting extrude waiting to be checked for having removed something.
    pub(crate) cut_watch: Option<crate::featureui::CutWatch>,
    /// A document the person closed that has changes not saved: waiting for their answer.
    pub confirm_close: Option<String>,
    /// The window that asks what kind of document to make.
    pub new_open: bool,
    /// The document a close was asked of, to know which one a refusal is about.
    pub(crate) closing: Option<String>,
    /// Ids of documents the session no longer has (ids are never reused). A scene still on its
    /// way for one of them must not land in the blank placeholder tab.
    gone: std::collections::HashSet<String>,
    /// The file dialog that is open, and what it is for.
    pub picking: Option<crate::files::Picking>,
    /// The folder the last file was chosen in.
    pub last_folder: Option<std::path::PathBuf>,
    /// The files opened or saved last, newest first.
    pub recent: Vec<String>,
    /// A command that writes a file and was refused because the file is there: waiting for the
    /// person to say replace it.
    pub replace: Option<(String, serde_json::Value)>,
    /// The file command last given, so that a refusal can be told from another command's.
    pub file_cmd: Option<(String, serde_json::Value)>,
    /// The file being opened, to remember it when it has opened.
    pub(crate) opening: Option<String>,
    /// A document from a file whose rules wait for the person to allow them.
    pub trust: Option<String>,
    /// The windows that choose a material and an appearance.
    pub material_open: bool,
    pub appearance_open: bool,
    pub(crate) material_filter: String,
    pub(crate) custom_material: (String, String),
    pub(crate) custom_colour: String,
    /// The Appearance window's state while it is open.
    pub surf: Option<crate::surfaceui::SurfaceUi>,
    /// Measuring: a click in the view is a point.
    pub measuring: bool,
    /// The window that sets the cut through the model.
    pub section_open: bool,
    /// The sketch being edited, if there is one, and the window that asks for its plane.
    pub sketch: Option<crate::sketchui::SketchEdit>,
    /// Snap to Grid and Show Grid as the person last left them in a sketch: the next sketch
    /// opens the same way. Snap off and the grid shown at first, as in common parametric CAD.
    pub sketch_grid: (bool, bool),
    /// Free Colour as the person last left it in a sketch (on at first); kept like the grid.
    pub sketch_free_colour: bool,
    /// The 3D sketch being edited in the model view.
    pub space: Option<crate::spacesketch::SpaceEdit>,
    /// The window of the feature being made or changed, and the count of previews asked for.
    pub dialog: Option<crate::featureui::FeatureDialog>,
    /// The window of the rules of a document, and the form a rule asks.
    pub rules: Option<crate::rulesui::RulesUi>,
    /// The keys, the windows of settings and About, and the action waiting for a key.
    pub keys: crate::shortcuts::Keys,
    pub settings_open: bool,
    /// Which sections of the Settings window are open (remembered in the settings file).
    pub settings_sections: crate::settings::Sections,
    pub about_open: bool,
    /// The Keyboard shortcuts window (shortcutsheet.rs).
    pub sheet_open: bool,
    pub capturing: Option<&'static str>,
    pub key_note: String,
    pub scripts: Option<crate::scriptsui::ScriptsUi>,
    /// The windows about files among files and about macros.
    pub filewins: crate::filesui::FileWins,
    pub rule_form: Option<crate::rulesui::RuleForm>,
    /// The field of the open window that waits for a file chosen in the file dialog.
    pub(crate) browse_key: Option<String>,
    /// The templates of the library, as `feature.template_list` last said (Insert Template).
    pub templates: Vec<serde_json::Value>,
    /// The component chosen in the list of an assembly (the view's selection is the other way).
    pub picked_component: Option<String>,
    /// A drawing's view, per document: where it is looked at, and what it was fitted to.
    pub sheet_cam: HashMap<usize, crate::sketchedit::Cam2>,
    pub(crate) sheet_fit: HashMap<usize, (u64, u64)>,
    /// What is picked in the lists of a drawing, and the tool in use on the sheet.
    pub sheet_sel: Option<crate::drawingui::SheetPick>,
    pub sheet_tool: Option<String>,
    /// A straight edge of a view picked with a click while no tool is on: it is shown lit and a
    /// Dimension pressed next measures it.
    pub sheet_edge: Option<crate::drawingui::SheetEdge>,
    /// The part picked on a cutting sheet, one being dragged, and whether the toolpath is drawn.
    pub cam_sel: Option<i64>,
    pub cam_drag: Option<crate::camui::CamDrag>,
    pub show_toolpath: bool,
    /// Machining a part: the Machining window, its dialogs and the toolpath in the view.
    pub machine: crate::machineui::MachineUi,
    /// The clicks made so far for a dimension: the view, and the place on the sheet.
    pub sheet_clicks: Vec<(i64, crate::sketchedit::V2)>,
    /// A dimension is straight between its points, not along the axis they are further apart on.
    pub sheet_aligned: bool,
    /// The options and windows of the markup tools of a drawing (centre marks, stacks, tables).
    pub markup: crate::drawingmarkup::Markup,
    /// A note being written: its view, its place on the view and the words so far.
    pub note_edit: Option<(i64, crate::sketchedit::V2, String)>,
    /// What is typed in the fields of a drawing's lists, until it is let go of.
    pub(crate) sheet_buf: HashMap<String, String>,
    /// Dragging components with the pointer is on, and the one being dragged.
    pub drag_mode: bool,
    pub drag: Option<crate::assemblyui::AsmDrag>,
    /// What to say when the move that ends a drag has been done.
    pub(crate) drag_note: Option<String>,
    /// The lines of the bill of materials the session last gave, and whether its window is open.
    pub bom: Option<Vec<serde_json::Value>>,
    /// The pairs of components that overlap, as the session last found them: a, b and the volume.
    pub overlaps: Option<Overlaps>,
    /// What is typed in the offset of a constraint in the list, until it is let go of.
    pub(crate) asm_buf: HashMap<String, String>,
    pub(crate) preview_token: u64,
    pub plane_open: bool,
    /// The exploded views of the assembly in front, and the one being shown.
    pub explo: crate::explodeui::ExploUi,
    /// The windows and lists of patterns, copies, replaced files and joints of an assembly.
    pub ops: crate::assemblyops::AsmOps,
    /// The Drive dialog and the constraints that fight (F13.8b).
    pub asm_more: crate::asmdrive::AsmMore,
    /// The Part Family window (F13.7).
    pub family: Option<crate::partfamily::FamilyForm>,
    /// The Representations window of an assembly.
    pub reps: Option<crate::asmreps::RepsWin>,
    /// The window of the parts catalogue, when it is open.
    pub catalogue: Option<crate::catalogueui::CatalogueUi>,
    /// The flat pattern window of a sheet-metal part.
    pub sheet: crate::sheetui::SheetUi,
    /// The Render window: a realistic picture of the part or assembly in front.
    pub picture_ui: crate::renderui::RenderUi,
    /// The Animate window: the timeline of the document in front.
    pub anim: crate::animui::AnimUi,
    /// The film part of the Render window.
    pub video: crate::videoui::VideoUi,
    /// The Sculpt tab: its windows, brush and the sculpts of the part in front.
    pub sculpt: crate::sculptui::SculptUi,
    /// The Stress check window: the indicative stress check of the part in front (F17).
    pub stress: crate::analysisui::AnalysisUi,
    /// The shape-analysis windows of the Inspect tab: draft, curvature, smallest radius, wall thickness.
    pub inspect: crate::inspectui::InspectUi,
    /// The Print window (F16, preview).
    pub print: crate::printui::PrintUi,
    /// Whether the Print tab is shown (the setting "Show Print (preview)").
    pub show_print: bool,
    /// The radial quick menu on a right drag (the setting "Radial quick menu"; on by default).
    pub radial_menu: bool,
    /// A right drag in progress that belongs to the radial quick menu.
    pub quick: Option<crate::quickmenu::Quick>,
    /// What a finished gesture chose, run when the document is free to change.
    pub(crate) quick_pending: Option<crate::quickmenu::Act>,
    /// The command given last (a ribbon or menu button), for "Repeat last".
    pub last_command: Option<crate::quickmenu::Last>,
    /// A command is being given again: it is not remembered a second time.
    pub(crate) repeating: bool,
    /// A feature being renamed in the tree: which, and the name so far.
    pub rename: Option<(i64, String)>,
    /// What is typed in the parameter table, by document and name, until it is let go of.
    pub(crate) param_buf: HashMap<String, String>,
    /// A parameter being renamed: its name and the new one so far.
    pub(crate) param_rename: Option<(String, String)>,
    /// The name and expression of a parameter about to be made.
    pub(crate) new_param: (String, String),
    /// The windows of multi-value, linked and imported parameters and of document properties.
    pub param_win: crate::paramwin::ParamWin,
    /// Where settings are kept; `None` keeps nothing (tests).
    pub settings_path: Option<std::path::PathBuf>,
    /// Show the start page instead of a document.
    pub home: bool,
    /// A panel the person asked for, for the app to open or close.
    pub want_panel: Option<Tab>,
    /// Whether the agent panel on the right is wanted open (kept in the settings; the cross on its
    /// tab, View > Agent panel and the settings all change it).
    pub agent_open: bool,
    /// Generations of scenes drawn, for the timing the check script reads.
    pub drawn_scene: u64,
    /// The view cube and its buttons: what the pointer is doing to them.
    pub nav: Nav,
    /// The SpaceMouse: what it said and how it is tuned.
    pub sm: crate::mouse3d::Panel,
    /// A press that the cube took, so the click it ends is not the picture's.
    nav_swallow: bool,
    /// Camera moves under way, per document, with the time they began.
    pub moves: HashMap<usize, (Move, f64)>,
    /// The view-options menu open under the third round button.
    nav_menu: Option<(usize, Pos2, u64)>,
    /// The camera and the pointer when the right button went down.
    trackball: Option<(sf_viewport::OrbitCamera, [f64; 2])>,
    /// What a click in the 3D view may pick: anything, faces, edges or bodies.
    pub select_filter: crate::selection::Filter,
    /// What was under the pointer when the 3D view's menu was opened.
    menu_target: Option<Sel>,
    /// The central area of the window (the views and the panels beside them) and the window
    /// itself, as last drawn: where the dialogs and floating windows open.
    pub central: Rect,
    /// The rectangle of the whole ribbon panel (quick-access bar, tabs and groups) last frame.
    pub ribbon_rect: Rect,
    pub screen: Rect,
    /// Which of the modal dialogs (file, New, Material, Sketch plane) were open the frame before.
    pub(crate) modal_seen: [bool; 6],
}

// egui reads a texture of its own making as gamma-encoded values: plain Rgba8Unorm, which is
// what the viewport writes when it is made for that format
const TEXTURE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// A drawing device on the processor (the software Vulkan), for tests that need the 3D view
/// really drawn without a window. None when the machine has no such device.
pub fn software_render_state() -> Option<RenderState> {
    let adapter = sf_viewport::adapters()
        .into_iter()
        .find(|a| a.get_info().device_type == wgpu::DeviceType::Cpu)?;
    let (device, queue) =
        pollster_block(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;
    let renderer = eframe::egui_wgpu::Renderer::new(
        &device,
        TEXTURE,
        eframe::egui_wgpu::RendererOptions::default(),
    );
    Some(RenderState {
        adapter,
        available_adapters: Vec::new(),
        instance: sf_viewport::instance(),
        device,
        queue,
        target_format: TEXTURE,
        renderer: std::sync::Arc::new(egui::mutex::RwLock::new(renderer)),
        surface_config: eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY,
    })
}

/// Wait for a future on this thread (the device request is ready at once on a local device).
fn pollster_block<F: std::future::Future>(f: F) -> F::Output {
    use std::task::{Context, Poll, Waker};
    let mut f = std::pin::pin!(f);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::yield_now();
    }
}

fn background(dark: bool) -> [u8; 3] {
    if dark { [79, 79, 82] } else { [222, 228, 238] }
}

/// Where the view-options menu opens: under the round buttons, as the old program has it.
fn menu_anchor(view: Rect) -> Pos2 {
    view.right_top() + egui::vec2(-85.0 + 30.0, 85.0 + 124.0)
}

fn standard_view(shell: &mut Shell, view: sf_render::StandardView) {
    // the shape of the view as it is drawn
    let aspect = shell.viewport_rects.get(&shell.active).map_or(1.5, |r| {
        f64::from(r.width()) / f64::from(r.height().max(1.0))
    });
    let doc = &mut shell.docs[shell.active];
    doc.camera.look_from(view);
    // a standard view is a drawing view: parallel edges stay parallel
    doc.camera.perspective = false;
    if let Some(b) = doc.shown_bounds() {
        doc.camera.fit(b, aspect, 1.1);
    }
    doc.dirty = true;
}

/// The next size up or down: 100, 110, 125, 150, 175, 200 per cent.
pub fn next_scale(now: f32, step: i32) -> f32 {
    const STEPS: [f32; 6] = [1.0, 1.1, 1.25, 1.5, 1.75, 2.0];
    let at = STEPS
        .iter()
        .position(|s| (*s - now).abs() < 0.01)
        .unwrap_or(0) as i32;
    STEPS[(at + step).clamp(0, STEPS.len() as i32 - 1) as usize]
}

impl Shell {
    pub fn new(docs: Vec<Doc>) -> Shell {
        Shell {
            docs,
            active: 0,
            views: HashMap::new(),
            render: None,
            status: "Ready".into(),
            ribbon_tab: 1,
            ribbon_doc_seen: None,
            ribbon_before_sketch: None,
            dark: true,
            show_edges: true,
            wire: sf_viewport::WireMode::default(),
            wire_cap: sf_viewport::WIRE_CAP_TRIANGLES,
            wire_reduced_said: false,
            cube_style: viewcube::CubeStyle::default(),
            viewport_rects: HashMap::new(),
            cpu_hover: HashMap::new(),
            renders: 0,
            picks: 0,
            last_pick_ms: 0.0,
            pick_ms_sum: 0.0,
            draw_ms_sum: 0.0,
            log: Vec::new(),
            live: None,
            icons: Icons::default(),
            ui_scale: 1.0,
            edition: Edition::Full,
            quit: false,
            quitting: None,
            spawns_processes: false,
            update_restart: None,
            update_restarted: None,
            autosave: crate::autosave::Autosave::default(),
            crash_note: None,
            gpu_watch: crate::gpumem::Watch::new(),
            gpu_full: None,
            diag: crate::diagnostics::DiagUi::default(),
            untitled: [0; 4],
            last_active: None,
            dialog_doc: None,
            cut_watch: None,
            confirm_close: None,
            new_open: false,
            closing: None,
            gone: std::collections::HashSet::new(),
            picking: None,
            last_folder: None,
            recent: Vec::new(),
            replace: None,
            file_cmd: None,
            opening: None,
            trust: None,
            measuring: false,
            section_open: false,
            sketch: None,
            sketch_grid: (false, true),
            sketch_free_colour: true,
            space: None,
            dialog: None,
            rules: None,
            keys: crate::shortcuts::Keys::default(),
            settings_open: false,
            settings_sections: crate::settings::Sections::default(),
            about_open: false,
            sheet_open: false,
            capturing: None,
            key_note: String::new(),
            scripts: None,
            filewins: crate::filesui::FileWins::default(),
            rule_form: None,
            browse_key: None,
            templates: Vec::new(),
            picked_component: None,
            sheet_cam: HashMap::new(),
            sheet_fit: HashMap::new(),
            sheet_sel: None,
            sheet_tool: None,
            sheet_edge: None,
            cam_sel: None,
            cam_drag: None,
            show_toolpath: true,
            machine: Default::default(),
            sheet_clicks: Vec::new(),
            sheet_aligned: false,
            markup: crate::drawingmarkup::Markup::default(),
            note_edit: None,
            sheet_buf: HashMap::new(),
            drag_mode: false,
            drag: None,
            drag_note: None,
            bom: None,
            overlaps: None,
            asm_buf: HashMap::new(),
            preview_token: 0,
            plane_open: false,
            explo: crate::explodeui::ExploUi::default(),
            ops: crate::assemblyops::AsmOps::default(),
            asm_more: crate::asmdrive::AsmMore::default(),
            family: None,
            reps: None,
            catalogue: None,
            sheet: crate::sheetui::SheetUi::default(),
            picture_ui: crate::renderui::RenderUi::default(),
            anim: crate::animui::AnimUi::default(),
            video: crate::videoui::VideoUi::default(),
            sculpt: crate::sculptui::SculptUi::default(),
            stress: crate::analysisui::AnalysisUi::default(),
            inspect: crate::inspectui::InspectUi::default(),
            print: crate::printui::PrintUi::default(),
            show_print: false,
            radial_menu: true,
            quick: None,
            quick_pending: None,
            last_command: None,
            repeating: false,
            material_open: false,
            appearance_open: false,
            material_filter: String::new(),
            custom_material: (String::new(), String::new()),
            custom_colour: String::new(),
            surf: None,
            rename: None,
            param_buf: HashMap::new(),
            param_rename: None,
            new_param: (String::new(), String::new()),
            param_win: crate::paramwin::ParamWin::default(),
            settings_path: None,
            home: false,
            want_panel: None,
            agent_open: true,
            drawn_scene: 0,
            nav: Nav::default(),
            sm: crate::mouse3d::Panel::default(),
            nav_swallow: false,
            moves: HashMap::new(),
            nav_menu: None,
            trackball: None,
            select_filter: crate::selection::Filter::Anything,
            menu_target: None,
            central: Rect::NOTHING,
            ribbon_rect: Rect::NOTHING,
            screen: Rect::NOTHING,
            modal_seen: [false; 6],
        }
    }

    /// Can this button do its work now? A command on the session needs the session and a document
    /// of the right kind in front; a tool of one kind of document (a drawing's views, a cutting
    /// sheet's nest, a part's extrude) needs that kind in front; everything else can always be
    /// pressed (what is not made yet says so).
    pub fn can_run(&self, label: &str) -> bool {
        self.why_grey(label).is_none()
    }

    /// The kind of the document in front, as far as it is known.
    pub fn kind_now(&self) -> Option<sf_core::model::DocKind> {
        use sf_core::model::DocKind;
        if self.home {
            return None;
        }
        let d = self.docs.get(self.active)?;
        Some(d.session_kind.unwrap_or(match d.kind {
            Kind::Assembly => DocKind::Assembly,
            Kind::Part | Kind::Stress => DocKind::Part,
        }))
    }

    /// Why this button is grey now, or nothing when it can be pressed.
    pub fn why_grey(&self, label: &str) -> Option<String> {
        if crate::filesui::is_label(label) {
            return self.filewins_why(label);
        }
        if self.home && !crate::home::works_on_home(label) {
            return Some("Open or make a document first".into());
        }
        // making geometry belongs to the 3D Model tab
        if crate::actions::creates_cad(label) && self.on_print_tab() {
            return Some(crate::actions::PRINT_TAB_WHY.into());
        }
        if let (Some(needs), Some(kind)) = (crate::actions::needs_of(label), self.kind_now())
            && !needs.allows(kind)
        {
            return Some(needs.reason().into());
        }
        if crate::printui::is_label(label) {
            return self.print_why_grey(label);
        }
        if crate::sculptui::is_label(label) {
            return self
                .command_target(crate::actions::Needs::Part)
                .err()
                .map(str::to_owned);
        }
        match crate::actions::action(label) {
            Some(crate::actions::Do::Command { needs, .. }) => {
                self.command_target(needs).err().map(str::to_owned)
            }
            _ => None,
        }
    }

    /// Why a command cannot be given now, or `Ok`.
    fn command_target(&self, needs: crate::actions::Needs) -> Result<(), &'static str> {
        use crate::actions::Needs;
        if self.live.is_none() {
            return Err("there is no session here (these documents are only to look at)");
        }
        if needs == Needs::Session {
            return Ok(());
        }
        let Some(d) = self.docs.get(self.active).filter(|_| !self.home) else {
            return Err("no document is open");
        };
        if !d.session {
            return Err("this document is only to look at; make one with New");
        }
        match (needs, d.kind) {
            (Needs::Part, Kind::Part) | (Needs::Assembly, Kind::Assembly) => Ok(()),
            (Needs::Part, _) => Err("it works on a part"),
            (Needs::Assembly, _) => Err("it works on an assembly"),
            _ => Err("it works on another kind of document"),
        }
    }

    /// Whether a part the session holds is in front, or why not.
    pub fn command_target_part(&mut self) -> Result<(), &'static str> {
        let r = self.command_target(crate::actions::Needs::Part);
        if let Err(why) = r {
            self.status = format!("This needs a part: {why}");
        }
        r
    }

    pub fn run_command(&mut self, name: &str) {
        use crate::actions::Do;
        // (a key, the quick menu and "Repeat last" come through here too)
        if crate::actions::creates_cad(name) && self.on_print_tab() {
            self.status = format!("{name}: {}", crate::actions::PRINT_TAB_WHY);
            return;
        }
        self.note_last(crate::quickmenu::Last::Ribbon(name.to_owned()));
        use sf_render::StandardView::*;
        match crate::actions::action(name) {
            Some(Do::Command {
                name: command,
                args,
                needs,
            }) => {
                match self.command_target(needs) {
                    Ok(()) => {
                        if let Some(l) = &self.live {
                            l.command(command, args);
                        }
                        self.status = format!("{}...", name);
                    }
                    Err(why) => self.status = format!("{}: {why}", name),
                }
                return;
            }
            Some(Do::Later(step)) => {
                self.status = format!("{}: not made yet ({step})", name);
                return;
            }
            _ => {}
        }
        if self.print_press(name) {
            return;
        }
        if name == "Settings" {
            self.settings_open = !self.settings_open;
            return;
        }
        if name == "About" {
            self.about_open = !self.about_open;
            return;
        }
        if name == "Keyboard shortcuts" {
            self.sheet_open = !self.sheet_open;
            return;
        }
        if name == "Scripts" {
            self.scripts_open();
            return;
        }
        if self.filewins_press(name) {
            return;
        }
        if name == "Rules" {
            self.rules_open();
            return;
        }
        if name == "Catalogue" {
            self.catalogue_open();
            return;
        }
        if name == "Unfold" {
            self.sheet_unfold_open();
            return;
        }
        if name == "Sheet Styles" {
            self.styles_open();
            return;
        }
        if name == "Render" {
            self.render_open();
            return;
        }
        if name == "Stress check" {
            self.stress_open();
            return;
        }
        if self.inspect_button(name) {
            return;
        }
        if name == "Animate" {
            self.animate_open();
            return;
        }
        if self.sculpt_button(name) {
            return;
        }
        if self.ops_button(name) {
            return;
        }
        if self.more_button(name) {
            return;
        }
        if self.family_button(name) || self.reps_button(name) {
            return;
        }
        if self.machine_button(name) {
            return;
        }
        if name == "Nest" {
            if self.cam_in_front() {
                self.cam_command("cam.arrange", serde_json::json!({}));
            } else {
                self.status = "Nest: it works on a cutting sheet".into();
            }
            return;
        }
        if name == "Toolpath" {
            if self.cam_in_front() {
                self.show_toolpath = !self.show_toolpath;
                self.status = if self.show_toolpath {
                    "The toolpath is shown".into()
                } else {
                    "The toolpath is hidden".into()
                };
            } else {
                self.status = "Toolpath: it works on a cutting sheet".into();
            }
            return;
        }
        if crate::drawingmarkup::is_action(name) {
            self.markup_action(name);
            return;
        }
        // the tools of the sheet: a click on a view at a time
        if matches!(
            name,
            "Dimension" | "Angular" | "Radius" | "Diameter" | "Note"
        ) || crate::drawingmarkup::is_tool(name)
        {
            if !self.drawing_in_front() {
                self.status = format!("{name}: it works on a drawing");
                return;
            }
            self.sheet_clicks.clear();
            // an edge picked first and then Dimension: the edge is measured, no points to click
            if name == "Dimension" && self.sheet_tool.is_none() && self.sheet_edge.is_some() {
                self.dimension_picked_edge();
                return;
            }
            if self.sheet_tool.as_deref() == Some(name) {
                self.sheet_tool = None;
                self.status = format!("{name} is off");
            } else {
                self.sheet_edge = None;
                self.sheet_tool = Some(name.to_owned());
                self.status = crate::drawingui::sheet_prompt(name, 0).into();
            }
            return;
        }
        // the dialogs of the features and the constraints (a part's Move Body and an assembly's
        // are not the same dialog)
        let button = if name == "Move Body" && self.assembly_in_front() {
            "Move Component"
        } else {
            name
        };
        if crate::featuredlg::spec_for(button).is_some() {
            // (the reason, if it does not open, is in the status already)
            self.feature_dialog_open(button);
            return;
        }
        match name {
            "Fit" => {
                // the shape of the view as it is drawn, and what is shown: a window being filled
                // in shows its result (a body moved, say), and that is what is to be in the view
                let aspect = self.viewport_rects.get(&self.active).map_or(1.5, |r| {
                    f64::from(r.width()) / f64::from(r.height().max(1.0))
                });
                let d = &mut self.docs[self.active];
                if let Some(b) = d.shown_bounds() {
                    d.camera.fit(b, aspect, 1.1);
                    d.dirty = true;
                }
            }
            "Front" => standard_view(self, Front),
            "Top" => standard_view(self, Top),
            "Right" => standard_view(self, Right),
            "Iso" => standard_view(self, Iso),
            "Dark theme" => self.dark = true,
            "Light theme" => self.dark = false,
            "Bigger" => self.set_scale(next_scale(self.ui_scale, 1)),
            "Smaller" => self.set_scale(next_scale(self.ui_scale, -1)),
            "Reset size" => self.set_scale(1.0),
            "Properties panel" | "Parameters" => self.want_panel = Some(Tab::Properties),
            "Orthographic" => {
                let d = &mut self.docs[self.active];
                d.camera.perspective = !d.camera.perspective;
                d.dirty = true;
            }
            "Exit" => self.request_quit(),
            "Start 3D Sketch" => match self.command_target(crate::actions::Needs::Part) {
                Ok(()) => {
                    if let Some(l) = &self.live {
                        l.command("sketch.new_space", serde_json::json!({}));
                        self.status = "3D sketch...".into();
                    }
                }
                Err(why) => self.status = format!("{name}: {why}"),
            },
            "Start 2D Sketch" => match self.command_target(crate::actions::Needs::Part) {
                Ok(()) => {
                    // a flat face that is already chosen is where the person means to draw
                    let face = self
                        .docs
                        .get(self.active)
                        .filter(|d| d.face_selected())
                        .and_then(|d| d.element_point());
                    match (face, &self.live) {
                        (Some(at), Some(l)) => {
                            l.command("sketch.new", serde_json::json!({"face": {"near": at}}));
                            self.status = "Sketch on the selected face...".into();
                        }
                        _ => self.plane_open = true,
                    }
                }
                Err(why) => {
                    self.status = format!("{}: {why}", name);
                    return;
                }
            },
            "Grid" => {
                match &mut self.sketch {
                    Some(e) => {
                        e.snap_grid = !e.snap_grid;
                        self.sketch_grid.0 = e.snap_grid;
                        self.status =
                            format!("Grid snap {}", if e.snap_grid { "on" } else { "off" });
                    }
                    None => self.status = "Grid: open a sketch first".into(),
                }
                return;
            }
            "Measure" => {
                self.measuring = !self.measuring;
                for d in &mut self.docs {
                    d.measure.clear();
                }
                self.status = if self.measuring {
                    "Measure: click two points of the model (Esc to stop)".into()
                } else {
                    "Measure: off".into()
                };
                return;
            }
            "Section" | "Section Analysis" => {
                if self.section_open {
                    self.close_section();
                } else {
                    self.section_open = true;
                }
            }
            "Place" => {
                self.ask_file(crate::files::Purpose::Place);
                return;
            }
            "Ground" => {
                self.assembly_ground();
                return;
            }
            "Drag" => {
                if !self.assembly_in_front() {
                    self.status = "Drag: it works on an assembly".into();
                    return;
                }
                self.drag_mode = !self.drag_mode;
                self.status = if self.drag_mode {
                    "Drag: pull a component that is not grounded (Esc to stop)".into()
                } else {
                    "Drag is off".into()
                };
                return;
            }
            "Material" => self.material_open = true,
            "Appearance" => self.appearance_open = true,
            "New" => self.new_open = true,
            "Open" | "Save" | "Save As" | "Import" | "Export STEP" | "Export DXF"
            | "Export PNG" | "Export PDF" | "Export SVG" => {
                match name {
                    "Open" => self.ask_file(crate::files::Purpose::Open),
                    "Save" => self.save_active(),
                    "Save As" => self.ask_file(crate::files::Purpose::SaveAs),
                    "Import" => self.ask_file(crate::files::Purpose::Import),
                    "Export STEP" => self.ask_file(crate::files::Purpose::ExportStep),
                    "Export DXF" => self.ask_file(crate::files::Purpose::ExportDxf),
                    "Export PNG" => self.ask_file(crate::files::Purpose::ExportPng),
                    "Export PDF" => self.ask_file(crate::files::Purpose::ExportPdf),
                    _ => self.ask_file(crate::files::Purpose::ExportSvg),
                }
                return;
            }
            "Agent panel" => self.want_panel = Some(Tab::Agent),
            "SpaceMouse" => self.sm.open = !self.sm.open,
            "Edition" => {
                self.edition = if self.edition == Edition::Full {
                    Edition::Basic
                } else {
                    Edition::Full
                };
                self.status = format!(
                    "Edition: {}",
                    if self.edition == Edition::Full {
                        "everything"
                    } else {
                        "everyday tools only"
                    }
                );
                return;
            }
            "Show edges" => {
                self.show_edges = !self.show_edges;
                for d in &mut self.docs {
                    d.dirty = true;
                }
            }
            "Wireframe" => {
                self.wire = self.wire.next();
                self.wire_reduced_said = false;
                for d in &mut self.docs {
                    d.dirty = true;
                }
                self.status = format!("Wireframe: {}", self.wire.label());
                return;
            }
            other => {
                self.status = format!("{other}: not wired in the spike");
                return;
            }
        }
        self.status = name.to_owned();
    }

    /// What is remembered between runs, as it is now.
    pub fn settings(&self) -> crate::settings::Settings {
        crate::settings::Settings {
            ui_scale: self.ui_scale,
            dark: self.dark,
            edition: self.edition,
            show_edges: self.show_edges,
            wire: self.wire,
            cube_style: self.cube_style,
            agent_panel: self.agent_open,
            recent: self.recent.clone(),
            keys: self.keys.clone(),
            show_print: self.show_print,
            radial_menu: self.radial_menu,
            sketch_snap: self.sketch_grid.0,
            sketch_show_grid: self.sketch_grid.1,
            sketch_free_colour: self.sketch_free_colour,
            sections: self.settings_sections,
        }
    }

    /// Take remembered settings into the window.
    pub fn apply_settings(&mut self, s: &crate::settings::Settings) {
        self.ui_scale = s.ui_scale;
        self.dark = s.dark;
        self.edition = s.edition;
        self.show_edges = s.show_edges;
        self.wire = s.wire;
        self.cube_style = s.cube_style;
        self.agent_open = s.agent_panel;
        self.recent.clone_from(&s.recent);
        self.keys = s.keys.clone();
        self.show_print = s.show_print;
        self.radial_menu = s.radial_menu;
        self.sketch_grid = (s.sketch_snap, s.sketch_show_grid);
        self.sketch_free_colour = s.sketch_free_colour;
        self.settings_sections = s.sections;
        for d in &mut self.docs {
            d.dirty = true;
        }
    }

    // ------------------------------------------------------------------ the session's documents

    fn kind_slot(kind: sf_core::model::DocKind) -> (usize, &'static str) {
        use sf_core::model::DocKind;
        match kind {
            DocKind::Part => (0, "Part"),
            DocKind::Assembly => (1, "Assembly"),
            DocKind::Drawing => (2, "Drawing"),
            DocKind::Cam => (3, "Cutting"),
        }
    }

    /// What the session says is open: a tab for each, in the order they were opened, the
    /// file or a number for a name, and the one it says is active shown.
    pub fn reconcile_docs(&mut self, infos: &[sf_bridge::DocInfo]) {
        for info in infos {
            let at = self
                .docs
                .iter()
                .position(|d| d.id.as_deref() == Some(info.id.as_str()))
                .or_else(|| self.docs.iter().position(|d| d.session && d.id.is_none()));
            let i = match at {
                Some(i) => i,
                None => {
                    let mut d = Doc::new("", Kind::Part, vec![], vec![]);
                    d.session = true;
                    self.docs.push(d);
                    self.docs.len() - 1
                }
            };
            let (slot, word) = Self::kind_slot(info.kind);
            let d = &mut self.docs[i];
            if d.id.is_none() || d.session_kind != Some(info.kind) {
                d.untitled = 0;
            }
            d.id = Some(info.id.clone());
            d.session = true;
            d.session_kind = Some(info.kind);
            d.kind = if info.kind == sf_core::model::DocKind::Assembly {
                Kind::Assembly
            } else {
                Kind::Part
            };
            d.path.clone_from(&info.path);
            if info.path.is_some() {
                // saved to a file: it is an ordinary document now
                self.autosave.recovered.remove(&info.id);
            }
            let recovered = self.autosave.recovered.get(&info.id).cloned();
            d.modified = info.dirty;
            d.state.clone_from(&info.state);
            d.read_only = info.read_only;
            if d.untitled == 0 && info.path.is_none() && recovered.is_none() {
                self.untitled[slot] += 1;
                d.untitled = self.untitled[slot];
            }
            d.title = match (&info.path, &info.title) {
                (Some(p), _) => std::path::Path::new(p)
                    .file_name()
                    .map_or_else(|| p.clone(), |n| n.to_string_lossy().into_owned()),
                (None, _) if recovered.is_some() => {
                    recovered.map(|r| r.title()).unwrap_or_default()
                }
                // a part with a title of its own (one made from the catalogue) is called that
                (None, Some(t)) => t.clone(),
                (None, None) => format!("{word}{}", d.untitled),
            };
        }
        // what the session no longer has is gone from the tabs
        let open: Vec<&str> = infos.iter().map(|i| i.id.as_str()).collect();
        let mut keep_active = self.docs.get(self.active).and_then(|d| d.id.clone());
        for d in &self.docs {
            if d.session
                && let Some(id) = d.id.as_deref()
                && !open.contains(&id)
            {
                self.gone.insert(id.to_owned());
            }
        }
        self.docs
            .retain(|d| !(d.session && d.id.as_deref().is_some_and(|id| !open.contains(&id))));
        if self.docs.is_empty() {
            // nothing open: a blank one that is not shown, so that the window always has a document
            let mut d = Doc::new("", Kind::Part, vec![], vec![]);
            d.session = true;
            self.docs.push(d);
            self.home = true;
            keep_active = None;
        }
        self.active = keep_active
            .and_then(|id| {
                self.docs
                    .iter()
                    .position(|d| d.id.as_deref() == Some(id.as_str()))
            })
            .unwrap_or(0)
            .min(self.docs.len() - 1);
        // a switch the session made (a new document, an opened file, a tab) shows that document
        let now = infos.iter().find(|i| i.active).map(|i| i.id.clone());
        if now != self.last_active {
            if let Some(id) = &now
                && let Some(i) = self
                    .docs
                    .iter()
                    .position(|d| d.id.as_deref() == Some(id.as_str()))
            {
                self.active = i;
                self.home = false;
            }
            self.last_active = now;
        }
    }

    /// A scene the session made of a document: the tab it belongs to takes it.
    pub fn apply_scene(&mut self, scene: sf_bridge::Scene) {
        // a scene built before its document was closed arrives late: it belongs to nobody now
        if self.gone.contains(scene.doc.as_str()) {
            return;
        }
        let at = self
            .docs
            .iter()
            .position(|d| d.id.as_deref() == Some(scene.doc.as_str()))
            .or_else(|| self.docs.iter().position(|d| d.session && d.id.is_none()));
        if let Some(i) = at {
            self.docs[i].apply_scene(scene);
        }
    }

    /// What a command the person gave answered.
    pub fn answered(&mut self, name: &str, result: &serde_json::Value) {
        // "<command>..." says a command is under way; its answer ends that, also when the window
        // that asked for it (a list read in the background) has nothing of its own to say
        if self.status == format!("{name}...") {
            self.status = "Ready".into();
        }
        self.quit_answered(name, result);
        self.diagnostics_answered(name, result);
        if self.recover_answered(name, result) {
            return;
        }
        self.anim_observe(name, result);
        if self.cut_watch_answered(name, result) {
            return;
        }
        if name.starts_with("drawing.") && self.symbols_answered(name, result) {
            return;
        }
        if self.sculpt_answered(name, result) {
            return;
        }
        if self.surface_answered(name, result) {
            return;
        }
        let ok = result["ok"] == serde_json::json!(true);
        if ok && name == "assembly.bom" {
            self.bom = result["result"]["rows"].as_array().cloned();
        }
        if ok && name == "assembly.interference" {
            self.overlaps = Some(crate::assemblyui::overlaps_from(&result["result"]));
        }
        if self.family_answered(name, result)
            || self.standard_answered(name, result)
            || self.reps_answered(name, result)
        {
            return;
        }
        if name.starts_with("assembly.") && self.more_answered(name, result) {
            return;
        }
        if name.starts_with("assembly.") && self.ops_answered(name, result) {
            return;
        }
        if name.starts_with("explode.") && self.explode_answered(name, result) {
            return;
        }
        if self.catalogue_answered(name, result) {
            return;
        }
        if (name.starts_with("rule.") || name == "script.check")
            && self.rules_answered(name, result)
        {
            return;
        }
        if (name.starts_with("macro.")
            || matches!(
                name,
                "document.references"
                    | "document.update_references"
                    | "document.replace_reference"
                    | "document.pack"
                    | "document.save_copy"
                    | "document.info"
                    | "document.history"
                    | "document.revision_list"
                    | "document.revision_save"
                    | "document.revision_open"
                    | "document.revision_restore"
                    | "document.set_state"
                    | "document.set_read_only"
                    | "document.set_user_name"
            ))
            && self.filewins_answered(name, result)
        {
            return;
        }
        if name.starts_with("script.") && self.scripts_answered(name, result) {
            return;
        }
        if (name.starts_with("param.") || name.starts_with("part.property"))
            && self.paramwin_answered(name, result)
        {
            return;
        }
        if name.starts_with("sheetmetal.") && self.sheet_answered(name, result) {
            return;
        }
        if self.inspect_answered(name, result) {
            return;
        }
        if self.stress_answered(name, result) {
            return;
        }
        if self.print_layers_answered(name, result) || self.print_answered(name, result) {
            return;
        }
        if name.starts_with("cam.") && self.machine_answered(name, result) {
            return;
        }
        if self.render_answered(name, result) {
            return;
        }
        if name.starts_with("video.") && self.video_answered(name, result) {
            return;
        }
        if self.anim_answered(name, result) {
            return;
        }
        if name == "feature.get" && ok {
            self.feature_edit_open(result);
            return;
        }
        if name == "feature.template_list" {
            if ok {
                self.templates = result["result"]["templates"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
            }
            return;
        }
        if ok
            && matches!(name, "feature.template_save" | "feature.template_delete")
            && let Some(l) = &self.live
        {
            l.command("feature.template_list", serde_json::json!({}));
        }
        if self.space_answered(name, result) {
            return;
        }
        let failed_quietly = self.sketch_answered(name, result);
        if name == "sketch.info" && !failed_quietly {
            return;
        }
        // the import says what it read (and what it could not) in its own words
        if (name == "sketch.import_dxf" || name == "sketch.underlay_data") && ok {
            return;
        }
        if name == "document.close"
            && result["error"]["code"] == "unsaved_changes"
            && let Some(id) = self.closing.take()
        {
            self.confirm_close = Some(id);
            self.status = "This document has changes that are not saved".into();
            return;
        }
        if !ok
            && result["error"]["code"] == "file_exists"
            && let Some((n, args)) = self.file_cmd.clone()
            && n == name
        {
            self.replace = Some((n, args));
            self.status = "That file is there already".into();
            return;
        }
        if ok && name == "document.open" {
            if let Some(p) = self.opening.take() {
                self.remember_file(&p);
            }
            let late = result["warnings"].as_array().is_some_and(|w| {
                w.iter()
                    .any(|t| t.as_str().is_some_and(|t| t.contains("do not run until")))
            });
            if late && let Some(doc) = result["result"]["doc"].as_str() {
                self.trust = Some(doc.to_owned());
            }
        }
        if ok
            && name == "document.save"
            && let Some(p) = result["result"]["path"].as_str()
        {
            self.remember_file(p);
        }
        if name == "script.allow" && ok {
            self.trust = None;
            // allowing changes what the code builds to, but no document changed as far as the
            // events say: ask for the view to be made again, or it keeps showing the empty part
            if let Some(l) = &self.live {
                l.refresh_view();
            }
        }
        if !ok && name == "document.open" {
            self.opening = None;
        }
        self.status = crate::actions::said(name, result);
        if ok
            && name == "assembly.move"
            && let Some(note) = self.drag_note.take()
        {
            self.status = note;
        }
    }

    /// Put a file at the top of the list of those used last.
    pub fn remember_file(&mut self, path: &str) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(10);
        if let Some(dir) = std::path::Path::new(path).parent() {
            self.last_folder = Some(dir.to_path_buf());
        }
    }

    /// Close a document the person is done with; the session refuses if it has changes not saved.
    pub fn close_document(&mut self, i: usize, discard: bool) {
        self.feature_dialog_close(false);
        self.sketch = None;
        let Some(id) = self.docs.get(i).and_then(|d| d.id.clone()) else {
            return;
        };
        self.closing = Some(id.clone());
        if let Some(l) = &self.live {
            l.command(
                "document.close",
                serde_json::json!({"doc": id, "discard": discard}),
            );
        }
    }

    /// Show a document: the tab, and the session's active document.
    pub fn show_document(&mut self, i: usize) {
        self.feature_dialog_close(false);
        self.sketch = None;
        self.active = i;
        self.home = false;
        if let Some(id) = self.docs.get(i).and_then(|d| d.id.clone())
            && let Some(l) = &self.live
        {
            l.command("document.activate", serde_json::json!({"doc": id}));
        }
    }

    pub fn set_scale(&mut self, scale: f32) {
        self.ui_scale = scale.clamp(1.0, 2.0);
        self.status = format!("Interface size {:.0}%", self.ui_scale * 100.0);
    }

    // ------------------------------------------------------------------ the document tabs

    /// The tabs of the open documents. Drawn here and not by the dock, because the dock's tab
    /// headers are painted text that the accessibility tree does not see.
    pub fn document_tabs_ui(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        // the room each label has: the strip's width shared between the tabs, never under a few
        // letters (what does not fit then is reached by scrolling the strip)
        let shown_tabs = 1 + self
            .docs
            .iter()
            .filter(|d| !(d.session && d.id.is_none() && d.title.is_empty()))
            .count();
        let chrome = size::SMALL + 20.0 + 18.0;
        let budget = ((ui.available_width() - 2.0 * shown_tabs as f32) / shown_tabs as f32
            - chrome)
            .max(48.0);
        egui::ScrollArea::horizontal()
            .id_salt("document-tabs")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let tab = |ui: &mut egui::Ui,
                               icons: &mut Icons,
                               icon: &str,
                               title: &str,
                               selected: bool,
                               closable: bool|
                     -> (egui::Response, bool) {
                        let font = egui::FontId::proportional(size::CAPTION);
                        let label = fit_text(ui, title, &font, budget);
                        let w = ui
                            .painter()
                            .layout_no_wrap(label.clone(), font.clone(), Color32::WHITE)
                            .size()
                            .x
                            + size::SMALL
                            + 20.0
                            + if closable { 18.0 } else { 0.0 };
                        let (rect, r) = ui.allocate_exact_size(
                            egui::vec2(w, size::TAB_STRIP - 3.0),
                            Sense::click(),
                        );
                        r.widget_info(|| {
                            WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, title)
                        });
                        let r = if label != title {
                            r.on_hover_text(title)
                        } else {
                            r
                        };
                        let v = ui.visuals();
                        if selected {
                            ui.painter().rect(
                                rect,
                                3.0,
                                v.selection.bg_fill,
                                egui::Stroke::NONE,
                                egui::StrokeKind::Inside,
                            );
                        } else if r.hovered() {
                            ui.painter().rect(
                                rect,
                                3.0,
                                v.widgets.hovered.bg_fill,
                                egui::Stroke::NONE,
                                egui::StrokeKind::Inside,
                            );
                        }
                        let ir = Rect::from_min_size(
                            egui::pos2(rect.left() + 6.0, rect.center().y - size::SMALL / 2.0),
                            egui::Vec2::splat(size::SMALL),
                        );
                        icons.paint(ui, icon, ir, false);
                        ui.painter().text(
                            egui::pos2(ir.right() + 5.0, rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            &label,
                            font,
                            ui.visuals().text_color(),
                        );
                        let mut close = false;
                        if closable {
                            let cr = Rect::from_center_size(
                                egui::pos2(rect.right() - 11.0, rect.center().y),
                                egui::Vec2::splat(14.0),
                            );
                            let c = ui.interact(cr, r.id.with("close"), Sense::click());
                            c.widget_info(|| {
                                WidgetInfo::labeled(
                                    WidgetType::Button,
                                    true,
                                    format!("Close {title}"),
                                )
                            });
                            let col = if c.hovered() {
                                ui.visuals().strong_text_color()
                            } else {
                                ui.visuals().text_color()
                            };
                            ui.painter().text(
                                cr.center(),
                                egui::Align2::CENTER_CENTER,
                                "×",
                                egui::FontId::proportional(size::CAPTION + 2.0),
                                col,
                            );
                            close = c.clicked();
                        }
                        (r, close)
                    };
                    if tab(ui, &mut self.icons, "home", "Home", self.home, false)
                        .0
                        .clicked()
                    {
                        self.home = true;
                    }
                    let mut close_asked = None;
                    let mut show_asked = None;
                    for i in 0..self.docs.len() {
                        let selected = !self.home && self.active == i;
                        let icon = if self.docs[i].kind == Kind::Assembly {
                            "assembly"
                        } else {
                            "feature"
                        };
                        let d = &self.docs[i];
                        if d.session && d.id.is_none() && d.title.is_empty() {
                            continue; // the blank one that stands in when nothing is open
                        }
                        let title = d.label();
                        let (r, close) =
                            tab(ui, &mut self.icons, icon, &title, selected, d.session);
                        if close {
                            close_asked = Some(i);
                        } else if r.clicked() {
                            show_asked = Some(i);
                        }
                    }
                    if let Some(i) = close_asked {
                        self.close_document(i, false);
                    } else if let Some(i) = show_asked {
                        if self.docs[i].session {
                            self.show_document(i);
                        } else {
                            self.active = i;
                            self.home = false;
                        }
                    }
                });
            });
    }

    // the start page (`home_ui`) is in home.rs

    // ------------------------------------------------------------------ the tree

    pub fn model_ui(&mut self, ui: &mut egui::Ui) {
        // these panels are taller than the window when it is narrow (things wrap), so they scroll
        if self.assembly_in_front() {
            // the bars take room of their own: a floating bar would sit over the last row (the
            // buttons of the exploded views) and take the clicks meant for it
            ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
            egui::ScrollArea::both()
                .id_salt("model-assembly")
                .auto_shrink(false)
                .show(ui, |ui| {
                    self.selection_label(ui);
                    self.assembly_ui(ui);
                });
            return;
        }
        if self.drawing_in_front() {
            egui::ScrollArea::both()
                .id_salt("model-drawing")
                .auto_shrink(false)
                .show(ui, |ui| self.drawing_panel_ui(ui));
            return;
        }
        if self.cam_in_front() {
            egui::ScrollArea::both()
                .id_salt("model-cam")
                .auto_shrink(false)
                .show(ui, |ui| self.cam_panel_ui(ui));
            return;
        }
        let i = self.active;
        let rows = self.docs[i].visible_rows();
        let row_h = ui.text_style_height(&egui::TextStyle::Body) + 6.0;
        ui.label(RichText::new(format!("Model: {}", self.docs[i].title)).strong());
        self.selection_label(ui);
        let icons = &mut self.icons;
        let mut hovered_row: Option<Sel> = None;
        let mut clicked: Option<Sel> = None;
        let mut toggled: Option<u32> = None;
        let mut hide: Option<u32> = None;
        let mut act: Option<FeatureAct> = None;
        let mut pick_feature: Option<i64> = None;
        let mut pick_sculpt: Option<String> = None;
        let mut toggle_sketch: Option<i64> = None;
        let mut toggle_work: Option<i64> = None;
        let mut start_rename: Option<(i64, String)> = None;
        let mut edit_sketch: Option<i64> = None;
        let mut edit_feature: Option<i64> = None;
        let mut end_rename = false;
        egui::ScrollArea::both().auto_shrink(false).show_rows(
            ui,
            row_h,
            rows.len(),
            |ui, range| {
                for r in range {
                    let doc = &self.docs[i];
                    let n = &doc.nodes[rows[r]];
                    ui.horizontal(|ui| {
                        ui.add_space(4.0 + 14.0 * n.depth as f32);
                        if n.has_children {
                            let open = doc.expanded.contains(&n.id);
                            let b = ui
                                .add(egui::Button::new(if open { "▾" } else { "▸" }).frame(false));
                            let name =
                                format!("{} {}", if open { "Collapse" } else { "Expand" }, n.label);
                            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &name));
                            if b.clicked() {
                                toggled = Some(n.id);
                            }
                        } else {
                            ui.add_space(18.0);
                        }
                        {
                            let (ir, _) = ui
                                .allocate_exact_size(egui::Vec2::splat(size::TREE), Sense::hover());
                            icons.paint(ui, n.icon, ir, n.label.contains("(hidden)"));
                        }
                        if let Some(fi) = n.feature
                            && let Some(f) = doc.features.get(fi)
                        {
                            let count = doc.features.len();
                            let rolled = doc.rollback.is_some_and(|b| fi >= b);
                            let selected = doc.selected_feature == Some(f.id);
                            if let Some((rid, text)) = self.rename.as_mut()
                                && *rid == f.id
                            {
                                let e =
                                    ui.add(egui::TextEdit::singleline(text).desired_width(160.0));
                                e.widget_info(|| {
                                    WidgetInfo::labeled(WidgetType::TextEdit, true, "New name")
                                });
                                if !e.has_focus() && !e.lost_focus() {
                                    e.request_focus();
                                }
                                // Enter keeps the name; Escape, or a click elsewhere, leaves it
                                if e.lost_focus() {
                                    if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                        act = Some(FeatureAct::Rename(f.id, text.clone()));
                                    }
                                    end_rename = true;
                                }
                                return;
                            }
                            let mut text = f.name.clone();
                            let mut said = f.name.clone();
                            if f.suppressed {
                                text.push_str("  (suppressed)");
                                said.push_str(" (suppressed)");
                            }
                            let err = f.error.as_ref().map(|e| {
                                crate::actions::script_wait_words(e).unwrap_or_else(|| e.clone())
                            });
                            if let Some(err) = &err {
                                text.push_str("  ⚠");
                                said = format!("{said}, does not build: {err}");
                            }
                            if rolled {
                                said.push_str(" (rolled back)");
                            }
                            let mut rich = RichText::new(text);
                            if f.suppressed || rolled {
                                rich = rich.weak().strikethrough();
                            } else if f.error.is_some() {
                                rich = rich.color(Color32::from_rgb(235, 140, 60));
                            }
                            if crate::sketch3d::is_sketch(&f.kind)
                                && crate::sketch3d::eye(ui, &f.name, doc.sketch3d.visible(f))
                                    .clicked()
                            {
                                toggle_sketch = Some(f.id);
                            }
                            if crate::workview::is_work(&f.kind)
                                && crate::workview::eye(ui, &f.name, doc.sketch3d.work_visible(f))
                                    .clicked()
                            {
                                toggle_work = Some(f.id);
                            }
                            let resp = ui.selectable_label(selected, rich);
                            resp.widget_info(|| {
                                WidgetInfo::selected(
                                    WidgetType::SelectableLabel,
                                    true,
                                    selected,
                                    &said,
                                )
                            });
                            let resp = match &err {
                                Some(e) => resp.on_hover_text(e.as_str()),
                                None => resp,
                            };
                            if resp.clicked() {
                                pick_feature = Some(f.id);
                            }
                            if resp.double_clicked()
                                && matches!(f.kind.as_str(), "sketch" | "space_sketch")
                            {
                                edit_sketch = Some(f.id);
                            } else if resp.double_clicked()
                                && crate::featuredlg::spec_of_type(&f.kind).is_some()
                            {
                                edit_feature = Some(f.id);
                            }
                            resp.context_menu(|ui| {
                                if f.kind == "sketch" && ui.button("Edit sketch").clicked() {
                                    edit_sketch = Some(f.id);
                                    ui.close();
                                }
                                if crate::featuredlg::spec_of_type(&f.kind).is_some()
                                    && ui.button("Edit").clicked()
                                {
                                    edit_feature = Some(f.id);
                                    ui.close();
                                }
                                if ui
                                    .button(if f.suppressed {
                                        "Unsuppress"
                                    } else {
                                        "Suppress"
                                    })
                                    .clicked()
                                {
                                    act = Some(FeatureAct::Suppress(f.id, !f.suppressed));
                                    ui.close();
                                }
                                if ui.button("Rename").clicked() {
                                    start_rename = Some((f.id, f.name.clone()));
                                    ui.close();
                                }
                                if ui.button("Roll back to here").clicked() {
                                    act = Some(FeatureAct::Rollback(
                                        (fi + 1 < count).then_some(fi + 1),
                                    ));
                                    ui.close();
                                }
                                if ui
                                    .add_enabled(fi > 0, egui::Button::new("Move up"))
                                    .clicked()
                                {
                                    act = Some(FeatureAct::Move(f.id, fi - 1));
                                    ui.close();
                                }
                                if ui
                                    .add_enabled(fi + 1 < count, egui::Button::new("Move down"))
                                    .clicked()
                                {
                                    act = Some(FeatureAct::Move(f.id, fi + 1));
                                    ui.close();
                                }
                                if ui.button("Delete").clicked() {
                                    act = Some(FeatureAct::Remove(f.id));
                                    ui.close();
                                }
                            });
                            return;
                        }
                        if n.end_mark {
                            let resp = ui.selectable_label(false, n.label.as_str());
                            resp.widget_info(|| {
                                WidgetInfo::labeled(WidgetType::Button, true, &n.label)
                            });
                            if doc.rollback.is_some() && resp.clicked() {
                                act = Some(FeatureAct::Rollback(None));
                            }
                            resp.context_menu(|ui| {
                                if doc.rollback.is_some() && ui.button("Roll forward").clicked() {
                                    act = Some(FeatureAct::Rollback(None));
                                    ui.close();
                                }
                            });
                            return;
                        }
                        if crate::docs::is_sculpt_node(n) {
                            // a sculpt of the part: clicking it makes it the one worked on
                            let selected = self.sculpt.current.as_deref() == Some(n.label.as_str());
                            let resp = ui.selectable_label(selected, n.label.as_str());
                            resp.widget_info(|| {
                                WidgetInfo::selected(
                                    WidgetType::SelectableLabel,
                                    true,
                                    selected,
                                    &n.label,
                                )
                            });
                            if resp.clicked() {
                                pick_sculpt = Some(n.label.clone());
                            }
                            return;
                        }
                        let hidden = n.body.is_some_and(|b| doc.hidden.contains(&b));
                        let selected = n.body.is_some() && doc.selected.map(|s| s.0) == n.body;
                        let text = format!("{}{}", n.label, if hidden { "  (hidden)" } else { "" });
                        let resp = ui.selectable_label(selected, text);
                        let name = format!("{}{}", n.label, if hidden { " (hidden)" } else { "" });
                        resp.widget_info(|| {
                            WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, &name)
                        });
                        if let Some(b) = n.body {
                            if resp.hovered() {
                                hovered_row = Some((b, None));
                            }
                            if resp.clicked() {
                                clicked = Some((b, None));
                            }
                            resp.context_menu(|ui| {
                                if ui.button(if hidden { "Show" } else { "Hide" }).clicked() {
                                    hide = Some(b);
                                    ui.close();
                                }
                                if ui.button("Select").clicked() {
                                    clicked = Some((b, None));
                                    ui.close();
                                }
                            });
                        }
                    });
                }
            },
        );
        if end_rename {
            self.rename = None;
        }
        if let Some(id) = edit_sketch {
            let space = self.docs.get(self.active).is_some_and(|d| {
                d.features
                    .iter()
                    .any(|f| f.id == id && f.kind == "space_sketch")
            });
            if space {
                self.space_enter(id);
            } else {
                self.sketch_enter(id);
            }
        }
        if let Some(id) = edit_feature {
            self.feature_edit_request(id);
        }
        if let Some(r) = start_rename {
            self.rename = Some(r);
        }
        if let Some(id) = pick_feature {
            self.docs[i].selected_feature = Some(id);
        }
        if let Some(name) = pick_sculpt {
            self.status = format!("Sculpt {name}");
            self.sculpt.current = Some(name);
        }
        if let Some(id) = toggle_work {
            let doc = &mut self.docs[i];
            if let Some(f) = doc.features.iter().find(|f| f.id == id).cloned() {
                doc.sketch3d.work_toggle(&f);
            }
        }
        if let Some(id) = toggle_sketch {
            let doc = &mut self.docs[i];
            if let Some(f) = doc.features.iter().find(|f| f.id == id).cloned() {
                doc.sketch3d.toggle(&f);
            }
        }
        if let Some(a) = act {
            self.do_feature(i, a);
        }
        let doc = &mut self.docs[i];
        if let Some(id) = toggled
            && !doc.expanded.remove(&id)
        {
            doc.expanded.insert(id);
        }
        if let Some(b) = hide {
            if !doc.hidden.remove(&b) {
                doc.hidden.insert(b);
            }
            doc.dirty = true;
        }
        if let Some(s) = clicked {
            doc.select(Some(s));
            self.status = format!(
                "Selected {}",
                self.docs[i].body(s.0).map_or("?", |b| b.name.as_str())
            );
        }
        // the tree row under the pointer lights up in the view, unless the view has the pointer
        if hovered_row.is_some() || ui.rect_contains_pointer(ui.max_rect()) {
            self.docs[i].hover(hovered_row);
        }
    }

    /// Give the session what the person asked of a feature of the part in front.
    fn do_feature(&mut self, i: usize, act: FeatureAct) {
        let Some(doc) = self.docs.get(i).and_then(|d| d.id.clone()) else {
            return;
        };
        let (name, args, said) = match act {
            FeatureAct::Suppress(id, on) => (
                "feature.suppress",
                serde_json::json!({"doc": doc, "feature": id, "suppressed": on}),
                if on { "Suppressed" } else { "Unsuppressed" },
            ),
            FeatureAct::Remove(id) => (
                "feature.remove",
                serde_json::json!({"doc": doc, "feature": id}),
                "Deleted",
            ),
            FeatureAct::Move(id, to) => (
                "feature.move",
                serde_json::json!({"doc": doc, "feature": id, "index": to}),
                "Moved",
            ),
            FeatureAct::Rename(id, new) => (
                "feature.update",
                serde_json::json!({"doc": doc, "feature": id, "set": {"name": new}}),
                "Renamed",
            ),
            FeatureAct::Rollback(at) => (
                "part.rollback",
                serde_json::json!({"doc": doc, "index": at}),
                "Rolled",
            ),
        };
        if let Some(l) = &self.live {
            l.command(name, args);
        }
        self.status = format!("{said}...");
    }

    /// A point inside the picture that is a body, as fractions of the view: the pixel of the
    /// nearest body to the middle. For the driver to aim at something.
    pub fn aim_at_a_body(&mut self, i: usize) -> Option<(f32, f32)> {
        let v = self.views.get_mut(&i)?;
        let doc = &self.docs[i];
        let cam = doc.camera.camera_for(doc.clip_bounds());
        let size = v.size;
        let ids = v.vp.id_image(size, &cam);
        let (cx, cy) = (size.0 as f32 / 2.0, size.1 as f32 / 2.0);
        let mut best: Option<(f32, usize)> = None;
        for (k, px) in ids.iter().enumerate() {
            // a face pixel, not an edge line, with room round it
            if px[0] != 0 && px[1] >> 30 == 1 {
                let (x, y) = ((k as u32 % size.0) as f32, (k as u32 / size.0) as f32);
                let d = (x - cx).hypot(y - cy);
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, k));
                }
            }
        }
        best.map(|(_, k)| {
            (
                ((k as u32 % size.0) as f32 + 0.5) / size.0 as f32,
                ((k as u32 / size.0) as f32 + 0.5) / size.1 as f32,
            )
        })
    }

    // ------------------------------------------------------------------ the agent

    /// Without the agent socket nothing can connect, so the agent panel starts closed whatever
    /// the settings file says (View > Agent panel opens it). Called once at the start, after the
    /// settings are applied.
    pub fn close_agent_panel_without_socket(&mut self) {
        if self.live.as_ref().is_some_and(|l| l.server.is_none()) {
            self.agent_open = false;
        }
    }

    pub fn agent_ui(&mut self, ui: &mut egui::Ui) {
        use sf_mcp::gate::{Outcome, WriteLevel};
        let Some(live) = &self.live else {
            ui.label("No agent can connect: the window was not started with --live.");
            return;
        };
        let view = live.gate.view();
        let doc_id = self.docs.get(self.active).and_then(|d| d.id.clone());
        // a command without a document acts on the one in front
        live.gate.set_active_doc(doc_id.as_deref());
        ui.label(RichText::new("Agent").strong());
        if live.server.is_none() {
            ui.label(
                RichText::new(
                    "No agent can connect: the program was started without the agent socket.",
                )
                .weak(),
            );
        } else {
            ui.label(format!("{} connected", view.connections));
        }
        // the agents there are, with the names the person gives them
        for ag in &view.agents {
            ui.horizontal(|ui| {
                ui.label(&ag.who);
                let key = format!("agent|{}", ag.who);
                let shown = ag.name.clone();
                let buf = self
                    .sheet_buf
                    .entry(key.clone())
                    .or_insert_with(|| shown.clone());
                let t = ui.add(
                    egui::TextEdit::singleline(buf)
                        .desired_width(110.0)
                        .hint_text("a name"),
                );
                t.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::TextEdit, true, format!("Name of {}", ag.who))
                });
                if t.lost_focus() {
                    if *buf != shown
                        && ui.input(|i| {
                            i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Tab)
                        })
                    {
                        live.gate.set_agent_name(&ag.who, buf);
                    }
                    self.sheet_buf.remove(&key);
                } else if !t.has_focus() && *buf != shown {
                    self.sheet_buf.remove(&key);
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            let mut level = view.level;
            ui.label("May change:");
            ui.radio_value(&mut level, WriteLevel::Never, "Nothing");
            ui.radio_value(&mut level, WriteLevel::AskAlways, "Ask every time");
            ui.radio_value(&mut level, WriteLevel::AskDestructive, "Ask for removals");
            if level != view.level {
                live.gate.set_level(level);
            }
        });
        // the document in front may have a level of its own
        if let Some(doc) = &doc_id {
            let own = view
                .doc_levels
                .iter()
                .find(|(d, _)| d == doc)
                .map(|(_, l)| *l);
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("In {}:", self.docs[self.active].title));
                let mut choice = own;
                let r = ui.radio_value(&mut choice, None, "The same");
                r.widget_info(|| {
                    WidgetInfo::selected(
                        WidgetType::RadioButton,
                        true,
                        own.is_none(),
                        "This document follows the general level",
                    )
                });
                for (l, text, name) in [
                    (WriteLevel::Never, "Nothing", "This document: nothing"),
                    (
                        WriteLevel::AskAlways,
                        "Ask every time",
                        "This document: ask every time",
                    ),
                    (
                        WriteLevel::AskDestructive,
                        "Ask for removals",
                        "This document: ask for removals",
                    ),
                ] {
                    let r = ui.radio_value(&mut choice, Some(l), text);
                    r.widget_info(|| {
                        WidgetInfo::selected(WidgetType::RadioButton, true, own == Some(l), name)
                    });
                }
                if choice != own {
                    live.gate.set_doc_level(doc, choice);
                }
            });
        }
        let stop = ui.add(
            egui::Button::new(RichText::new("Stop agent").color(Color32::WHITE))
                .fill(Color32::from_rgb(170, 40, 40)),
        );
        stop.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Stop agent"));
        if stop.clicked() {
            live.gate.stop();
            self.status = "Agent stopped".into();
        }
        ui.separator();
        if view.pending.is_empty() {
            ui.label(RichText::new("Nothing is waiting for you.").weak());
        }
        for p in &view.pending {
            ui.group(|ui| {
                ui.label(RichText::new(format!("{} wants to run {}", p.who, p.command)).strong());
                ui.label(RichText::new(p.input.as_str()).monospace().small());
                ui.horizontal_wrapped(|ui| {
                    let allow = ui.button("Allow");
                    allow.widget_info(|| {
                        WidgetInfo::labeled(
                            WidgetType::Button,
                            true,
                            format!("Allow {}", p.command),
                        )
                    });
                    if allow.clicked() {
                        live.gate.approve(p.id);
                    }
                    let always =
                        ui.add_enabled(!p.destructive, egui::Button::new("Always allow this"));
                    always.widget_info(|| {
                        WidgetInfo::labeled(
                            WidgetType::Button,
                            !p.destructive,
                            format!("Always allow {}", p.command),
                        )
                    });
                    let always = crate::tips::on(
                        always,
                        "agent:Always allow",
                        "Always allow this",
                        p.destructive
                            .then_some("A change that takes something away always asks."),
                    );
                    if always.clicked() {
                        live.gate.approve_always(p.id);
                    }
                    let deny = ui.button("Refuse");
                    deny.widget_info(|| {
                        WidgetInfo::labeled(
                            WidgetType::Button,
                            true,
                            format!("Refuse {}", p.command),
                        )
                    });
                    if deny.clicked() {
                        live.gate.deny(p.id);
                    }
                });
            });
        }
        if !view.always.is_empty() {
            ui.separator();
            ui.label(RichText::new("Always allowed").strong());
            for (who, command) in &view.always {
                ui.horizontal(|ui| {
                    ui.label(format!("{who}: {command}"));
                    let x = ui.small_button("x");
                    x.widget_info(|| {
                        WidgetInfo::labeled(
                            WidgetType::Button,
                            true,
                            format!("Stop allowing {command} for {who}"),
                        )
                    });
                    if x.clicked() {
                        live.gate.forget_always(who, command);
                    }
                });
            }
        }
        ui.separator();
        ui.label(RichText::new("What the agent did").strong());
        for e in view.log.iter().rev().take(8) {
            let how = match &e.outcome {
                Outcome::Running => "running",
                Outcome::Done(true) => "done",
                Outcome::Done(false) => "failed",
                Outcome::Waiting => "waiting for you",
                Outcome::Allowed => "allowed",
                Outcome::Refused => "refused",
                Outcome::Blocked => "blocked (set to nothing)",
                Outcome::TimedOut => "timed out",
                Outcome::Stopped => "stopped",
            };
            ui.label(format!("{}  {}  {}", e.who, e.command, how));
        }
        ui.separator();
        ui.label(RichText::new("Rules said").strong());
        for l in live.rule_log.iter().rev().take(6) {
            ui.label(RichText::new(l.as_str()).small());
        }
        ui.separator();
        ui.label(RichText::new("History").strong());
        ui.horizontal(|ui| {
            let u = ui.add_enabled(!live.undo.is_empty(), egui::Button::new("Undo"));
            u.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, !live.undo.is_empty(), "Undo last step")
            });
            if u.clicked() {
                live.undo_step();
            }
            let r = ui.add_enabled(!live.redo.is_empty(), egui::Button::new("Redo"));
            r.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, !live.redo.is_empty(), "Redo step")
            });
            if r.clicked() {
                live.redo_step();
            }
        });
        for h in live.undo.iter().rev().take(8) {
            ui.label(format!(
                "{}: {}",
                h.origin.as_deref().unwrap_or("?"),
                h.label
            ));
        }
    }

    // ------------------------------------------------------------------ the properties

    pub fn properties_ui(&mut self, ui: &mut egui::Ui) {
        let a = self.active;
        ui.label(RichText::new("Properties").strong());
        let props = self.docs[a].properties();
        egui::Grid::new("properties")
            .striped(true)
            .num_columns(2)
            .show(ui, |ui| {
                for (k, v) in props {
                    ui.label(RichText::new(k).weak());
                    ui.label(v);
                    ui.end_row();
                }
            });
        if self.live.is_some() && self.docs[a].session && !self.home {
            self.parameters_ui(ui, a);
        }
        ui.add_space(8.0);
        ui.label(RichText::new("Comment").weak());
        let r = ui.add(
            egui::TextEdit::singleline(&mut self.docs[a].comment)
                .id(egui::Id::new("comment"))
                .hint_text("Write a note"),
        );
        r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, "Comment"));
    }

    // ------------------------------------------------------------------ the 3D view

    fn ensure_view(&mut self, i: usize, size: (u32, u32)) -> bool {
        let Some(render) = self.render.clone() else {
            return false;
        };
        let make = |size: (u32, u32)| {
            let tex = render.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("3D view"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: TEXTURE,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            tex.create_view(&wgpu::TextureViewDescriptor::default())
        };
        match self.views.get_mut(&i) {
            None => {
                let mut vp = Viewport::new(render.device.clone(), render.queue.clone(), TEXTURE);
                vp.sync(&self.docs[i].bodies);
                let view = make(size);
                let id = render.renderer.write().register_native_texture(
                    &render.device,
                    &view,
                    wgpu::FilterMode::Linear,
                );
                let synced_gen = self.docs[i].scene_gen ^ (self.docs[i].view_gen << 32);
                self.views.insert(
                    i,
                    ViewGpu {
                        vp,
                        view,
                        size,
                        id,
                        last_hover: None,
                        hidden: HashSet::new(),
                        synced_gen,
                    },
                );
                self.docs[i].dirty = true;
            }
            Some(v) if v.size != size => {
                v.view = make(size);
                v.size = size;
                render
                    .renderer
                    .write()
                    .update_egui_texture_from_wgpu_texture(
                        &render.device,
                        &v.view,
                        wgpu::FilterMode::Linear,
                        v.id,
                    );
                self.docs[i].dirty = true;
            }
            _ => {}
        }
        true
    }

    fn draw_view(&mut self, i: usize) {
        let Some(render) = self.render.clone() else {
            return;
        };
        let (dark, edges) = (self.dark, self.show_edges);
        let (wire, wire_cap) = (self.wire, self.wire_cap);
        let doc = &mut self.docs[i];
        let Some(v) = self.views.get_mut(&i) else {
            return;
        };
        // a new scene from the session: the card holds exactly these bodies. While a feature is
        // being tried, the card holds what it would make instead (numbered apart from scenes).
        let (shown, shown_gen) = match &doc.preview {
            Some(p) if !p.is_empty() => (p, u64::MAX / 2 + doc.preview_gen),
            // bodies replaced in the window (the plate, the pulled-apart view) count as new too
            // (a preview with no body in it shows the part, not an empty view)
            _ => (&doc.bodies, doc.scene_gen ^ (doc.view_gen << 32)),
        };
        if v.synced_gen != shown_gen {
            v.vp.sync(shown);
            v.synced_gen = shown_gen;
            for id in &v.hidden {
                v.vp.remove(*id);
            }
        }
        // bodies hidden or shown since the last picture
        for b in &doc.bodies {
            let hide = doc.hidden.contains(&b.id);
            if hide && !v.hidden.contains(&b.id) {
                v.vp.remove(b.id);
                v.hidden.insert(b.id);
            } else if !hide && v.hidden.remove(&b.id) {
                v.vp.upsert(b);
            }
        }
        v.vp.set_highlights(&doc.highlights());
        v.vp.set_section(doc.section);
        v.vp.set_show_edges(edges);
        v.vp.set_wire_mode(wire);
        v.vp.set_wire_cap(wire_cap);
        // a camera the program framed, untouched since, follows the view's size: a new tab's
        // first picture can come before the window has its final size, and a frame made for that
        // size is a close-up (or runs off) in the final one
        if doc.fitted
            && doc
                .auto_fit
                .is_some_and(|(cam, size)| cam == doc.camera && size != v.size)
        {
            doc.fitted = false;
        }
        if !doc.fitted {
            // a part with nothing in it is fitted to a box round its origin
            let sketches = doc.sketch3d.extent(&doc.features, doc.scene_gen);
            let b = doc.bounds.or(sketches).unwrap_or(([-60.0; 3], [60.0; 3]));
            doc.camera
                .fit(b, f64::from(v.size.0) / f64::from(v.size.1), 1.1);
            doc.fitted = true;
            doc.auto_fit = Some((doc.camera, v.size));
        }
        let t = std::time::Instant::now();
        let cam = doc.camera.camera_for(doc.clip_bounds());
        let mut enc = render
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        v.vp.draw(&mut enc, &v.view, v.size, &cam, background(dark));
        render.queue.submit([enc.finish()]);
        let wire_info = v.vp.wire_info();
        doc.dirty = false;
        self.renders += 1;
        // too many triangles for every edge: say what is shown, once
        if wire_info.reduced && !self.wire_reduced_said {
            self.wire_reduced_said = true;
            self.status = format!(
                "Wireframe: {} triangles in view, so only the sharp edges (more than {:.0} degrees) are drawn",
                wire_info.triangles,
                sf_viewport::WIRE_CREASE_DEGREES
            );
        } else if !wire_info.reduced {
            self.wire_reduced_said = false;
        }
        if self.docs[i].scene_gen != self.drawn_scene {
            self.drawn_scene = self.docs[i].scene_gen;
            if let Some(l) = &self.live {
                println!(
                    "{}",
                    serde_json::json!({"event": "drawn", "generation": l.last_generation, "unix_ms": crate::live::unix_ms() as u64})
                );
            }
        }
        self.draw_ms_sum += t.elapsed().as_secs_f64() * 1000.0;
    }

    /// Where the camera is part of the way through a move it was sent on; a move that is over
    /// is dropped.
    fn advance_move(&mut self, ctx: &egui::Context, i: usize) {
        let now = ctx.input(|inp| inp.time);
        let Some((mv, t0)) = self.moves.get(&i).copied() else {
            return;
        };
        let (cam, done) = mv.at((now - t0) * 1000.0);
        self.docs[i].camera = cam;
        self.docs[i].dirty = true;
        if done {
            self.moves.remove(&i);
        } else {
            ctx.request_repaint();
        }
    }

    /// The 3D view of document `i` as the card holds it, drawn offscreen with the document's
    /// camera at the size of the view: width, height and RGBA bytes (top row first). None without
    /// a graphics device or before the view was first shown. For tests of what is really drawn.
    pub fn view_rgba(&mut self, i: usize) -> Option<(u32, u32, Vec<u8>)> {
        let dark = self.dark;
        let doc = &self.docs[i];
        let v = self.views.get_mut(&i)?;
        let cam = doc.camera.camera_for(doc.clip_bounds());
        let px = v.vp.render_rgba(v.size, &cam, background(dark));
        Some((v.size.0, v.size.1, px))
    }

    /// The background of the 3D view.
    pub fn view_background(&self) -> [u8; 3] {
        background(self.dark)
    }

    /// A move under way ends where it was going, as the old program does when the pointer takes
    /// the camera over.
    pub fn finish_move_of(&mut self, i: usize) {
        self.finish_move(i);
    }

    fn finish_move(&mut self, i: usize) {
        if let Some((mv, _)) = self.moves.remove(&i) {
            self.docs[i].camera = mv.end();
            self.docs[i].dirty = true;
        }
    }

    /// Send the camera where an action of the cube or its buttons asks.
    fn start_nav_move(&mut self, ctx: &egui::Context, i: usize, action: NavAction, aspect: f64) {
        self.finish_move(i);
        let doc = &self.docs[i];
        let cam = doc.camera;
        let bounds = doc.shown_bounds();
        let about = bounds.map_or(cam.target, |(lo, hi)| {
            [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0)
        });
        let fit = |c: &mut sf_viewport::OrbitCamera| {
            // the cube's faces and Home are standard views: orthographic, like the toolbar's
            c.perspective = false;
            if let Some(b) = bounds {
                c.fit(b, aspect, 1.1);
            }
        };
        if let Some(mv) = sf_nav::nav::plan(action, &cam, about, fit) {
            let now = ctx.input(|inp| inp.time);
            self.moves.insert(i, (mv, now));
            ctx.request_repaint();
        }
    }

    /// The 3D view of a document, with `reserve` points left under it for the tabs.
    pub fn viewport_ui(&mut self, ui: &mut egui::Ui, i: usize, reserve: f32) {
        if self.docs[i].kind == Kind::Stress {
            ui.centered_and_justified(|ui| {
                ui.label("This document has no 3D content (it is the tree stress test).");
            });
            return;
        }
        if self.drawing_in_front() && i == self.active {
            self.drawing_canvas(ui, i, reserve);
            return;
        }
        if self.cam_in_front() && i == self.active {
            self.cam_canvas(ui, i, reserve);
            return;
        }
        if self.sketch.as_ref().is_some_and(|s| s.doc == i) {
            self.sketch_canvas(ui, reserve);
            return;
        }
        // the settings of a brush of the Sculpt tab, above the view and not over the model
        if self.sculpt_active(i) {
            self.sculpt_brush_bar(ui);
        }
        let mut avail = ui.available_size();
        avail.y = (avail.y - reserve).max(40.0);
        let (rect, resp) = ui.allocate_exact_size(avail, Sense::click_and_drag());
        self.viewport_rects.insert(i, rect);
        let ppp = ui.ctx().pixels_per_point();
        let size = (
            ((rect.width() * ppp).round() as u32).max(1),
            ((rect.height() * ppp).round() as u32).max(1),
        );
        if resp.clicked()
            || resp.drag_started()
            || resp.hovered() && ui.input(|inp| inp.pointer.any_pressed())
        {
            self.active = i;
        }
        resp.widget_info(|| WidgetInfo::labeled(WidgetType::Image, true, "3D view"));
        let gpu = self.ensure_view(i, size);
        if !gpu {
            // no GPU (a test without one): the widget is there, the picture is not
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "No GPU view",
                egui::FontId::proportional(14.0),
                Color32::GRAY,
            );
        }
        let to_px = |p: Pos2| ((p.x - rect.min.x) * ppp, (p.y - rect.min.y) * ppp);
        let aspect = f64::from(rect.width()) / f64::from(rect.height().max(1.0));
        self.advance_move(ui.ctx(), i);

        // the cube and the buttons round it have the pointer first: a press on them is not the
        // camera's
        let local = |p: Pos2| [f64::from(p.x - rect.min.x), f64::from(p.y - rect.min.y)];
        let (pressed, down, released, pointer) = ui.input(|inp| {
            (
                inp.pointer.primary_pressed(),
                inp.pointer.primary_down(),
                inp.pointer.primary_released(),
                inp.pointer.interact_pos(),
            )
        });
        let room = viewcube::has_room(rect);
        let over_view = pointer.is_some_and(|p| {
            rect.contains(p) && ui.ctx().layer_id_at(p).is_none_or(|l| l == ui.layer_id())
        });
        let width = f64::from(rect.width());
        if room
            && pressed
            && over_view
            && let Some(p) = pointer
        {
            let [x, y] = local(p);
            self.finish_move(i);
            let cam = self.docs[i].camera;
            let (taken, action) = self.nav.press(&cam, width, x, y);
            self.nav_swallow = taken;
            match action {
                Some(NavAction::Button(Button::Menu)) => {
                    self.nav_menu = Some((i, menu_anchor(rect), ui.ctx().cumulative_pass_nr()));
                }
                Some(a) => self.start_nav_move(ui.ctx(), i, a, aspect),
                None => {}
            }
        }
        if self.nav.pressing()
            && down
            && let Some(p) = pointer
        {
            let [x, y] = local(p);
            let cam = self.docs[i].camera;
            let about = self.docs[i].bounds.map_or(cam.target, |(lo, hi)| {
                [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0)
            });
            let size = [width, f64::from(rect.height())];
            if let Some(c) = self.nav.drag(&cam, x, y, size, about) {
                self.docs[i].camera = c;
                self.docs[i].dirty = true;
            }
        }
        if released
            && self.nav.pressing()
            && let Some(a) = self.nav.release()
        {
            self.start_nav_move(ui.ctx(), i, a, aspect);
        }
        let nav_busy = self.nav.pressing() || self.nav_swallow;
        if released {
            self.nav_swallow = false;
        }

        // pulling a component of an assembly: the pointer is the component's, not the camera's
        if self.drag_mode && self.assembly_in_front() && !nav_busy {
            let sz = (f64::from(size.0), f64::from(size.1));
            if resp.drag_started_by(egui::PointerButton::Primary)
                && let Some(p) = ui.input(|inp| inp.pointer.press_origin())
            {
                // (the drag is noticed after the pointer has moved: what was pressed is where it began)
                let (x, y) = to_px(p);
                self.drag_begin(f64::from(x), f64::from(y), sz);
            }
            if self.drag.is_some()
                && resp.dragged_by(egui::PointerButton::Primary)
                && let Some(p) = resp.interact_pointer_pos()
            {
                let (x, y) = to_px(p);
                self.drag_move(f64::from(x), f64::from(y), sz);
            }
            if resp.drag_stopped() && self.drag.is_some() {
                self.drag_end();
            }
        }
        // a support of the Print tab pressed and dragged moves on the plate
        let moving_support = !nav_busy
            && (self.print_support_pointer(i, &resp, to_px, size)
                || self.print_brush_pointer(i, &resp, to_px, size)
                || self.print_tool_pointer(i, &resp));
        // a 3D sketch being edited takes the left button for its tools and grips
        let spacing = !nav_busy && self.space_pointer(ui, i, &resp, rect);
        let pulling = self.drag.is_some() || moving_support || spacing;
        // a brush of the Sculpt tab takes the left button
        let sculpting = self.sculpt_active(i);
        self.sculpt_pointer(ui, i, rect, pointer, pressed, down, over_view, nav_busy);
        // a right drag that starts on a figure opens the radial quick menu; one that starts on
        // nothing, and the middle button, move the view as before
        let radial = if !nav_busy && !sculpting && !self.measuring && !self.drag_mode {
            self.quick_start(
                ui,
                &resp,
                crate::quickmenu::Scope::View3d(i),
                crate::quickmenu::Context::Empty,
                |s| s.quick_under_3d(i),
            );
            self.quick_step(ui, crate::quickmenu::Scope::View3d(i), None)
        } else {
            false
        };
        self.quick_flush();
        // moving the camera
        let (shift, scroll) = ui.input(|inp| (inp.modifiers.shift, inp.smooth_scroll_delta.y));
        if (resp.dragged() || scroll != 0.0) && !nav_busy {
            self.finish_move(i);
        }
        let doc = &mut self.docs[i];
        if resp.dragged_by(egui::PointerButton::Primary)
            && !shift
            && !nav_busy
            && !pulling
            && !sculpting
        {
            let d = resp.drag_delta() * ppp;
            doc.camera.orbit(f64::from(d.x), f64::from(d.y), 0.008);
            doc.dirty = true;
        } else if resp.dragged_by(egui::PointerButton::Secondary) && !radial {
            // the right button turns the model like a trackball, as the old program's does
            if resp.drag_started_by(egui::PointerButton::Secondary) {
                self.trackball = resp.interact_pointer_pos().map(|p| (doc.camera, local(p)));
            }
            if let (Some((start, from)), Some(p)) = (self.trackball, resp.interact_pointer_pos()) {
                let about = doc.bounds.map_or(start.target, |(lo, hi)| {
                    [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0)
                });
                doc.camera =
                    start.trackball(from, local(p), [width, f64::from(rect.height())], about);
                doc.dirty = true;
            }
        } else if resp.dragged_by(egui::PointerButton::Middle)
            || (resp.dragged_by(egui::PointerButton::Primary) && shift && !nav_busy && !pulling)
        {
            let d = resp.drag_delta() * ppp;
            doc.camera
                .pan(f64::from(d.x), f64::from(d.y), f64::from(size.1));
            doc.dirty = true;
        }
        if resp.hovered()
            && scroll != 0.0
            && let Some(p) = resp.hover_pos()
        {
            let (x, y) = to_px(p);
            let ndc = [
                f64::from(x) / f64::from(size.0) * 2.0 - 1.0,
                1.0 - f64::from(y) / f64::from(size.1) * 2.0,
            ];
            doc.camera
                .zoom_at((-f64::from(scroll) * 0.0015).exp(), ndc, aspect);
            doc.dirty = true;
        }
        // what is under the pointer
        let kind = doc.kind;
        let dragging = resp.dragged();
        let hover_px = resp
            .hover_pos()
            .map(to_px)
            .map(|(x, y)| (x as i32, y as i32));
        // in an assembly a click names the component, except while a window is open that asks for a
        // face or an edge of one (a mate, a flush, an angle ...)
        let wants_sides = self.ops_wants_sides()
            || self.dialog.as_ref().is_some_and(|d| {
                d.spec
                    .fields
                    .iter()
                    .any(|f| f.kind == crate::featuredlg::FieldKind::Side)
            });
        let reach = crate::selection::edge_reach(
            self.dialog
                .iter()
                .flat_map(|d| d.spec.fields.iter().map(|f| f.kind)),
        );
        let mut pick: Option<Option<Sel>> = None;
        if !dragging && gpu {
            let moved = self.views[&i].last_hover != hover_px;
            if moved || self.docs[i].dirty {
                if let Some(v) = self.views.get_mut(&i) {
                    v.last_hover = hover_px;
                }
                pick = Some(match hover_px {
                    Some((x, y)) if x >= 0 && y >= 0 => {
                        // the picture must be current for the pick to be about what is shown
                        let cam = self.docs[i].camera.camera_for(self.docs[i].clip_bounds());
                        let t = std::time::Instant::now();
                        let p = self
                            .views
                            .get_mut(&i)
                            .and_then(|v| v.vp.pick(size, &cam, x as u32, y as u32, reach));
                        self.last_pick_ms = t.elapsed().as_secs_f64() * 1000.0;
                        self.pick_ms_sum += self.last_pick_ms;
                        self.picks += 1;
                        p.map(|p| {
                            (
                                p.body,
                                if kind == Kind::Assembly && !wants_sides {
                                    None
                                } else {
                                    Some(p.element)
                                },
                            )
                        })
                    }
                    _ => None,
                });
            }
        }
        if !dragging && !gpu {
            // no graphics card: the pick is found on the processor, the same way
            let moved = self.cpu_hover.get(&i) != Some(&hover_px);
            if moved || self.docs[i].dirty {
                self.cpu_hover.insert(i, hover_px);
                let d = &self.docs[i];
                pick = Some(match hover_px {
                    Some((x, y)) if x >= 0 && y >= 0 => sf_viewport::pick_cpu(
                        d.bodies.iter().filter(|b| !d.hidden.contains(&b.id)),
                        &d.camera,
                        f64::from(size.0),
                        f64::from(size.1),
                        f64::from(x),
                        f64::from(y),
                        f64::from(reach),
                    )
                    .map(|p| {
                        (
                            p.body,
                            if kind == Kind::Assembly && !wants_sides {
                                None
                            } else {
                                Some(p.element)
                            },
                        )
                    }),
                    _ => None,
                });
            }
        }
        if let Some(p) = pick {
            // only what the filter lets through: a face under an edge, the body of a face ...
            let filter = self.select_filter;
            let d = &self.docs[i];
            let p = crate::selection::filtered(filter, p, || {
                let (x, y) = hover_px?;
                let (o, dir) = d.camera.ray(
                    f64::from(x),
                    f64::from(y),
                    f64::from(size.0),
                    f64::from(size.1),
                );
                d.bodies
                    .iter()
                    .filter(|b| !d.hidden.contains(&b.id))
                    .filter_map(|b| b.ray_face(o, dir).map(|(k, t)| (b.id, k, t)))
                    .min_by(|a, b| a.2.total_cmp(&b.2))
                    .map(|(b, k, _)| (b, Some(sf_viewport::Element::Face(k))))
            });
            self.docs[i].hover(p);
        }
        if resp.clicked()
            && !nav_busy
            && !sculpting
            && !self.measuring
            && let Some(p) = resp.interact_pointer_pos()
            && self.print_support_click(i, to_px(p), size)
        {
            // a support was placed or picked
        } else if resp.clicked()
            && !nav_busy
            && self.space_click(ui, i, resp.interact_pointer_pos(), rect)
        {
            // a click of the 3D sketch: a point drawn or picked
        } else if resp.clicked()
            && !nav_busy
            && self.measuring
            && let Some(p) = resp.interact_pointer_pos()
        {
            // a point on the model under the pointer: a measurement has two
            let (px, py) = to_px(p);
            let (o, d) = self.docs[i].camera.ray(
                f64::from(px),
                f64::from(py),
                f64::from(size.0),
                f64::from(size.1),
            );
            let doc = &mut self.docs[i];
            if doc.measure.len() >= 2 {
                doc.measure.clear();
            }
            match doc.ray_point(o, d) {
                Some(pt) => {
                    let pt = doc.snap_to_corner(
                        pt,
                        f64::from(px),
                        f64::from(py),
                        f64::from(size.0),
                        f64::from(size.1),
                    );
                    doc.measure.push(pt);
                    self.status = match doc.measurement() {
                        Some((len, s)) => format!(
                            "Distance {len:.3} mm  (x {:.3}, y {:.3}, z {:.3})",
                            s[0], s[1], s[2]
                        ),
                        None => "Measure: click the second point".into(),
                    };
                }
                None => self.status = "Measure: that is not on the model".into(),
            }
        } else if resp.clicked()
            && !nav_busy
            && !sculpting
            && !self.measuring
            // a body edge or face under the pointer wins over a sketch outline
            && self.docs[i].hovered.is_none()
            && self.pick_sketch3d(i, resp.interact_pointer_pos())
        {
            // a dashed sketch was picked
        } else if resp.clicked() && !nav_busy && !sculpting {
            let h = self.docs[i].hovered;
            // Ctrl (or Shift) and a click adds to the selection or takes out of it
            let adding =
                ui.input(|inp| inp.modifiers.ctrl || inp.modifiers.command || inp.modifiers.shift);
            match (adding, h) {
                (true, Some(s)) => self.docs[i].toggle_select(s),
                // Ctrl and a click on nothing leaves the selection as it is
                (true, None) => {}
                (false, _) => self.docs[i].select(h),
            }
            let set = self.docs[i].selected_set();
            self.status = match (set.len(), h) {
                (0, _) => "Selection cleared".into(),
                (1, Some((b, _))) if !adding => format!(
                    "Selected {}",
                    self.docs[i].body(b).map_or("?", |b| b.name.as_str())
                ),
                _ => format!("Selected {}", crate::selection::describe(&set)),
            };
            self.log.push(format!("select {:?}", h));
        }
        if resp.secondary_clicked() {
            self.menu_target = self.docs[i].hovered.or(self.docs[i].selected);
        }
        resp.context_menu(|ui| {
            for name in ["Fit", "Front", "Top", "Right", "Iso"] {
                if ui.button(name).clicked() {
                    self.run_command(name);
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("Hide selected").clicked() {
                if let Some((b, _)) = self.docs[i].selected {
                    self.docs[i].hidden.insert(b);
                    self.docs[i].dirty = true;
                }
                ui.close();
            }
            if ui.button("Show all").clicked() {
                self.docs[i].hidden.clear();
                self.docs[i].dirty = true;
                ui.close();
            }
            if ui.button("Clear selection").clicked() {
                self.docs[i].select(None);
                ui.close();
            }
            self.selection_menu(ui, i);
        });
        if gpu {
            if self.docs[i].dirty {
                self.draw_view(i);
            }
            let id = self.views[&i].id;
            ui.painter().image(
                id,
                rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        // what is drawn over the picture: the origin of a part with nothing in it yet, the axes, the cube
        let cam = self.docs[i].camera;
        if self.docs[i].bodies.is_empty() {
            viewcube::origin(ui, rect, &cam, 50.0);
        }
        viewcube::triad(ui, rect, &cam, self.cube_style);
        self.sculpt_overlay(ui, rect, i);
        self.sketch3d_overlay(ui, rect, i);
        self.machine_overlay(ui, rect, i);
        self.sheet_overlay(ui, rect, i);
        self.space_overlay(ui, rect, i);
        self.stress_overlay(ui, rect, i);
        self.inspect_overlay(ui, rect, i);
        self.measure_overlay(ui, rect, i);
        self.print_support_overlay(ui, rect, i);
        self.print_layers_overlay(ui, rect, i);
        self.print_brush_overlay(ui, rect, i);
        self.print_tools_overlay(ui, rect, i);
        self.print_info_card(ui.ctx(), rect, i);
        self.explode_overlay(ui, rect, i);
        let hover = match pointer {
            Some(p) if room && over_view && !self.nav.dragging() => {
                let [x, y] = local(p);
                self.nav.hover(&cam, width, x, y)
            }
            _ => sf_nav::nav::Hover {
                facet: None,
                button: None,
            },
        };
        let by_key = viewcube::paint_nav(
            ui,
            &viewcube::NavLook {
                view: rect,
                cam: &cam,
                nav: &self.nav,
                hover,
                down: None,
                style: self.cube_style,
            },
        );
        if let Some(b) = by_key {
            match b {
                Button::Menu => {
                    self.nav_menu = Some((i, menu_anchor(rect), ui.ctx().cumulative_pass_nr()));
                }
                b => self.start_nav_move(ui.ctx(), i, NavAction::Button(b), aspect),
            }
        }
        if hover.facet.is_some() || hover.button.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        self.nav_menu_ui(ui.ctx(), i, aspect);
    }

    /// The 3D view's menu entries that select more: the chain of edges that run on smoothly from
    /// the one under the pointer, the edges round a face, the faces of a body.
    fn selection_menu(&mut self, ui: &mut egui::Ui, i: usize) {
        use sf_viewport::Element;
        let target = self.menu_target.or(self.docs[i].selected);
        let body = target.and_then(|(b, _)| self.docs[i].body(b));
        let edge = match target {
            Some((_, Some(Element::Edge(k)))) => Some(k),
            _ => None,
        };
        let face = match target {
            Some((_, Some(Element::Face(k)))) => Some(k),
            _ => None,
        };
        ui.separator();
        let mut chosen: Option<Vec<Sel>> = None;
        let b = ui.add_enabled(edge.is_some(), egui::Button::new("Select tangent edges"));
        b.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, edge.is_some(), "Select tangent edges")
        });
        let b = crate::tips::on(b, "view:Select tangent edges", "Select tangent edges", None);
        if b.clicked()
            && let (Some(k), Some(body)) = (edge, body)
        {
            let chain = crate::selection::tangent_chain(&body.edges, k as usize, 15.0);
            chosen = Some(
                chain
                    .into_iter()
                    .rev()
                    .map(|e| (body.id, Some(Element::Edge(e as u32))))
                    .collect(),
            );
        }
        let b = ui.add_enabled(
            face.is_some(),
            egui::Button::new("Select all edges of this face"),
        );
        b.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Button,
                face.is_some(),
                "Select all edges of this face",
            )
        });
        let b = crate::tips::on(
            b,
            "view:Select all edges of this face",
            "Select all edges of this face",
            None,
        );
        if b.clicked()
            && let (Some(k), Some(body)) = (face, body)
        {
            chosen = Some(
                crate::selection::face_edges(body, k)
                    .into_iter()
                    .map(|e| (body.id, Some(Element::Edge(e))))
                    .collect(),
            );
        }
        let b = ui.add_enabled(
            body.is_some(),
            egui::Button::new("Select all faces of this body"),
        );
        b.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Button,
                body.is_some(),
                "Select all faces of this body",
            )
        });
        let b = crate::tips::on(
            b,
            "view:Select all faces of this body",
            "Select all faces of this body",
            None,
        );
        if b.clicked()
            && let Some(body) = body
        {
            chosen = Some(crate::selection::body_faces(body));
        }
        if let Some(set) = chosen {
            self.status = format!("Selected {}", crate::selection::describe(&set));
            self.docs[i].select_all(set);
            ui.close();
        }
    }

    /// A line in the panel that says how much is selected in the 3D view.
    pub fn selection_label(&self, ui: &mut egui::Ui) {
        let Some(d) = self.docs.get(self.active) else {
            return;
        };
        let text = format!(
            "Selected: {}",
            crate::selection::describe(&d.selected_set())
        );
        let r = ui.label(RichText::new(&text).weak());
        r.widget_info(|| {
            // (a plain label would carry its words as its name: this one is named "Selection")
            let mut info = WidgetInfo::labeled(WidgetType::Other, true, "Selection");
            info.current_text_value = Some(text.clone());
            info
        });
    }

    /// The menu behind the cube's third round button: the projection and the framing.
    fn nav_menu_ui(&mut self, ctx: &egui::Context, i: usize, aspect: f64) {
        let Some((di, at, opened)) = self.nav_menu else {
            return;
        };
        if di != i {
            return;
        }
        let mut close = false;
        let area = egui::Area::new(egui::Id::new(("view options", i)))
            .order(egui::Order::Foreground)
            .fixed_pos(at)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(150.0);
                    let ortho = !self.docs[i].camera.perspective;
                    if ui.selectable_label(ortho, "Orthographic").clicked() {
                        self.docs[i].camera.perspective = false;
                        self.docs[i].dirty = true;
                        close = true;
                    }
                    if ui.selectable_label(!ortho, "Perspective").clicked() {
                        self.docs[i].camera.perspective = true;
                        self.docs[i].dirty = true;
                        close = true;
                    }
                    ui.separator();
                    if ui.button("Isometric").clicked() {
                        self.start_nav_move(ctx, i, NavAction::Button(Button::Home), aspect);
                        close = true;
                    }
                    if ui.button("Fit All").clicked() {
                        self.run_command("Fit");
                        close = true;
                    }
                    if ui.button("Fit Selection").clicked() {
                        self.fit_selection(i, aspect);
                        close = true;
                    }
                });
            });
        let clicked_away = opened != ctx.cumulative_pass_nr()
            && ctx.input(|inp| inp.pointer.any_pressed())
            && ctx
                .input(|inp| inp.pointer.interact_pos())
                .is_some_and(|p| !area.response.rect.contains(p));
        if close || clicked_away || ctx.input(|inp| inp.key_pressed(egui::Key::Escape)) {
            self.nav_menu = None;
        }
    }

    /// Frame what is selected, or everything when nothing is.
    fn fit_selection(&mut self, i: usize, aspect: f64) {
        self.finish_move(i);
        let doc = &mut self.docs[i];
        let bounds = doc
            .selected
            .and_then(|(b, _)| doc.bodies.iter().find(|x| x.id == b))
            .and_then(|b| sf_viewport::bounds_of(std::slice::from_ref(b)))
            .or(doc.shown_bounds());
        if let Some(b) = bounds {
            doc.camera.fit(b, aspect, 1.1);
            doc.dirty = true;
        }
    }
}

/// `text` cut with an ellipsis so that it is no wider than `max` points (as it is, when it fits).
pub fn fit_text(ui: &egui::Ui, text: &str, font: &egui::FontId, max: f32) -> String {
    let width = |t: &str| {
        ui.painter()
            .layout_no_wrap(t.to_owned(), font.clone(), Color32::WHITE)
            .size()
            .x
    };
    if width(text) <= max {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut n = chars.len();
    while n > 1 {
        n -= 1;
        let cut: String = chars[..n].iter().collect::<String>().trim_end().to_owned() + "\u{2026}";
        if width(&cut) <= max {
            return cut;
        }
    }
    "\u{2026}".to_owned()
}
