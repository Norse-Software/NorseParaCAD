//! An assembly in the window: its components and constraints, how free it still is, and the
//! buttons that place, hold, hide, suppress and remove components. Everything is a command on the
//! session (`assembly.place`, `assembly.ground` …), the commands an agent gives.

use eframe::egui::{self, Color32, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::docs::Kind;
use crate::shell::Shell;

/// The title of the parts-list window (also its id).
pub const BOM_TITLE: &str = "Bill of materials";

/// The tip keys of the assembly panel's crosses and the Interference window's rows (for
/// `tests/tips.rs`): remove a component, remove a constraint, pick an overlapping part.
pub const TIP_KEYS: [&str; 4] = [
    "assembly:Remove component",
    "assembly:Remove constraint",
    "assembly:Pick overlap",
    "assembly:Pick thread",
];

/// What the solver says about the assembly, in a few words, and how loud.
pub fn freedom(info: &sf_bridge::AssemblyInfo, t: &crate::theme::Tokens) -> (String, Color32) {
    let r = &info.report;
    if !r.ok {
        let why = if r.message.is_empty() {
            "The assembly has a problem".to_owned()
        } else {
            r.message.clone()
        };
        return (why, t.danger);
    }
    match r.dof {
        Some(0) => ("Fully constrained".to_owned(), t.success),
        Some(1) => ("1 degree of freedom".to_owned(), t.warning),
        Some(n) => (format!("{n} degrees of freedom"), t.warning),
        None => (r.message.clone(), t.text_muted),
    }
}

impl Shell {
    /// Give the session a command on the assembly in front.
    pub fn assembly_command(&mut self, name: &str, args: Value) {
        if let Some(l) = &self.live {
            l.command(name, args);
            self.status = format!("{name}...");
        }
    }

    /// The component that is selected in the view or the list, if any.
    pub fn selected_component(&self) -> Option<&sf_bridge::Component> {
        let d = self.docs.get(self.active)?;
        let info = d.assembly.as_ref()?;
        // what is selected in the view first; the list's choice when nothing is
        let name = match d.selected.and_then(|(b, _)| d.body(b)) {
            Some(b) => b.name.clone(),
            None => self.picked_component.clone()?,
        };
        info.components.iter().find(|c| c.name == name)
    }

    /// Whether the document in front is an assembly the session holds.
    pub fn assembly_in_front(&self) -> bool {
        !self.home
            && self.live.is_some()
            && self
                .docs
                .get(self.active)
                .is_some_and(|d| d.session && d.kind == Kind::Assembly)
    }

    /// The Ground button: hold the selected component where it is, or let it go.
    pub fn assembly_ground(&mut self) {
        let Some(c) = self.selected_component() else {
            self.status = "Ground: select a component first".into();
            return;
        };
        let (name, to) = (c.name.clone(), !c.grounded);
        self.assembly_command(
            "assembly.ground",
            json!({"occurrence": name, "grounded": to}),
        );
    }

    /// The components, the constraints and what the solver found.
    pub fn assembly_ui(&mut self, ui: &mut egui::Ui) {
        let a = self.active;
        let Some(info) = self.docs[a].assembly.clone() else {
            crate::theme::panel::empty(ui, "Reading the assembly...");
            return;
        };
        crate::theme::panel::title(ui, format!("Assembly: {}", self.docs[a].title));
        let (text, colour) = freedom(&info, &crate::theme::tokens_of(ui));
        ui.colored_label(colour, text);
        for e in &info.report.errors {
            ui.colored_label(crate::theme::tokens_of(ui).danger, e);
        }
        crate::theme::panel::section(ui, "Components");
        let mut cmd: Option<(&'static str, Value)> = None;
        let mut pick: Option<String> = None;
        let selected = self.selected_component().map(|c| c.name.clone());
        if info.components.is_empty() {
            crate::theme::panel::empty(ui, "None yet. Use Place to add a part.");
        }
        // the right-click menu of a component's row (contextmenu.rs)
        let row_items = self.tree_row_items(a);
        let mut row_act: Option<(String, crate::quickmenu::Act)> = None;
        for c in &info.components {
            ui.vertical(|ui| {
                let mut label = c.name.clone();
                if c.grounded {
                    label.push_str("  (grounded)");
                }
                if c.suppressed {
                    label.push_str("  (suppressed)");
                }
                if c.pattern.is_some() {
                    label.push_str("  (pattern copy)");
                }
                if c.mirrored {
                    label.push_str("  (mirrored)");
                }
                // a pattern's copy is held and removed by its pattern, not by hand
                let by_pattern = c.pattern.as_ref().map(|p| {
                    format!("A copy made by {p}. Change its source or the pattern instead.")
                });
                let mut rich = RichText::new(label.clone());
                if c.suppressed || !c.visible {
                    rich = rich.weak();
                }
                if c.error.is_some() {
                    rich = rich.color(crate::theme::tokens_of(ui).warning);
                }
                let on = selected.as_deref() == Some(c.name.as_str());
                let r = crate::theme::paint::selectable_row(ui, on, rich);
                r.widget_info(|| {
                    WidgetInfo::selected(WidgetType::SelectableLabel, true, on, label.clone())
                });
                let r = match &c.error {
                    Some(e) => r.on_hover_text(e.as_str()),
                    None => r,
                };
                if r.clicked() {
                    pick = Some(c.name.clone());
                }
                r.context_menu(|ui| {
                    if let Some(x) = crate::contextmenu::row_menu(ui, &row_items, false) {
                        row_act = Some((c.name.clone(), x));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    crate::theme::panel::indent(ui, 1);
                    let mut grounded = c.grounded;
                    let g = crate::theme::paint::check_enabled(
                        ui,
                        by_pattern.is_none(),
                        egui::Checkbox::new(&mut grounded, "Grounded"),
                    );
                    g.widget_info(|| {
                        WidgetInfo::selected(
                            WidgetType::Checkbox,
                            by_pattern.is_none(),
                            c.grounded,
                            format!("{} grounded", c.name),
                        )
                    });
                    let g = match &by_pattern {
                        Some(why) => g.on_disabled_hover_text(why.as_str()),
                        None => g,
                    };
                    if g.changed() {
                        cmd = Some((
                            "assembly.ground",
                            json!({"occurrence": c.name, "grounded": grounded}),
                        ));
                    }
                    let mut visible = c.visible;
                    let v = crate::theme::paint::checkbox(ui, &mut visible, "Visible");
                    v.widget_info(|| {
                        WidgetInfo::selected(
                            WidgetType::Checkbox,
                            true,
                            c.visible,
                            format!("{} visible", c.name),
                        )
                    });
                    if v.changed() {
                        cmd = Some((
                            "assembly.set_component",
                            json!({"occurrence": c.name, "visible": visible}),
                        ));
                    }
                    let mut sup = c.suppressed;
                    let s = crate::theme::paint::checkbox(ui, &mut sup, "Suppressed");
                    s.widget_info(|| {
                        WidgetInfo::selected(
                            WidgetType::Checkbox,
                            true,
                            c.suppressed,
                            format!("{} suppressed", c.name),
                        )
                    });
                    if s.changed() {
                        cmd = Some((
                            "assembly.set_component",
                            json!({"occurrence": c.name, "suppressed": sup}),
                        ));
                    }
                    let name = format!("Remove {}", c.name);
                    if crate::dialogshell::remove_button_for(
                        ui,
                        &name,
                        TIP_KEYS[0],
                        by_pattern.as_deref(),
                    )
                    .clicked()
                    {
                        cmd = Some(("assembly.remove", json!({"occurrence": c.name})));
                    }
                });
            });
        }
        crate::theme::panel::section(ui, "Constraints");
        let mut drive: Option<(crate::asmdrive::Target, f64)> = None;
        // what the menu or a double click on a constraint's row asked for
        let mut c_act: Option<(
            sf_bridge::AssemblyConstraint,
            crate::asmconstraint::ConstraintAct,
        )> = None;
        if info.constraints.is_empty() {
            crate::theme::panel::empty(ui, "None yet. Use Mate, Flush, Angle, Tangent or Insert.");
        }
        for c in &info.constraints {
            ui.vertical(|ui| {
                let colour = if c.error.is_some() {
                    crate::theme::tokens_of(ui).danger
                } else if c.suppressed {
                    crate::theme::tokens_of(ui).text_muted
                } else {
                    ui.visuals().text_color()
                };
                // (a suppressed one is drawn faint, as before: a longer text would wrap the row)
                let text = format!("{}: {} to {}", c.name, c.a.name, c.b.name);
                let l = ui.add(
                    egui::Label::new(RichText::new(text).color(colour)).sense(egui::Sense::click()),
                );
                let l = l.on_hover_text(match &c.error {
                    Some(e) => e.clone(),
                    None => c.does.clone(),
                });
                if l.double_clicked() {
                    c_act = Some((c.clone(), crate::asmconstraint::ConstraintAct::Edit));
                }
                l.context_menu(|ui| {
                    if let Some(x) = crate::asmconstraint::constraint_menu(ui, c) {
                        c_act = Some((c.clone(), x));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    crate::theme::panel::indent(ui, 1);
                    if crate::asmdrive::drivable_kind(&c.kind) {
                        ui.label(if c.kind == "gear" { "Ratio" } else { "Offset" });
                        let key =
                            format!("{}|{}", self.docs[a].id.clone().unwrap_or_default(), c.id);
                        let buf = self
                            .asm_buf
                            .entry(key.clone())
                            .or_insert_with(|| c.offset.clone());
                        let t = ui.add(egui::TextEdit::singleline(buf).desired_width(50.0));
                        t.widget_info(|| {
                            WidgetInfo::labeled(
                                WidgetType::TextEdit,
                                true,
                                format!("{} offset", c.name),
                            )
                        });
                        if t.lost_focus() {
                            if *buf != c.offset
                                && ui.input(|i| {
                                    i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Tab)
                                })
                            {
                                cmd = Some((
                                    "assembly.set_constraint",
                                    json!({"constraint": c.id, "offset": buf.trim()}),
                                ));
                            }
                            self.asm_buf.remove(&key);
                        } else if !t.has_focus() && *buf != c.offset {
                            self.asm_buf.remove(&key);
                        }
                    }
                    let mut flip = c.flip;
                    let f = crate::theme::paint::checkbox(ui, &mut flip, "Flip");
                    f.widget_info(|| {
                        WidgetInfo::selected(
                            WidgetType::Checkbox,
                            true,
                            c.flip,
                            format!("{} flipped", c.name),
                        )
                    });
                    if f.changed() {
                        cmd = Some((
                            "assembly.set_constraint",
                            json!({"constraint": c.id, "flip": flip}),
                        ));
                    }
                    let mut sup = c.suppressed;
                    let s = crate::theme::paint::checkbox(ui, &mut sup, "Left out");
                    s.widget_info(|| {
                        WidgetInfo::selected(
                            WidgetType::Checkbox,
                            true,
                            c.suppressed,
                            format!("{} left out", c.name),
                        )
                    });
                    if s.changed() {
                        cmd = Some((
                            "assembly.set_constraint",
                            json!({"constraint": c.id, "suppressed": sup}),
                        ));
                    }
                    if crate::asmdrive::drivable_kind(&c.kind) {
                        let d = ui.small_button("Drive");
                        d.widget_info(|| {
                            WidgetInfo::labeled(
                                WidgetType::Button,
                                true,
                                format!("Drive {}", c.name),
                            )
                        });
                        if crate::tips::on(d, "assembly:Drive constraint", "Drive", None).clicked()
                        {
                            drive = Some((
                                crate::asmdrive::Target::Constraint(c.name.clone()),
                                c.offset.trim().parse().unwrap_or(0.0),
                            ));
                        }
                    }
                    let name = format!("Remove {}", c.name);
                    if crate::dialogshell::remove_button_for(ui, &name, TIP_KEYS[1], None).clicked()
                    {
                        cmd = Some(("assembly.remove_constraint", json!({"constraint": c.id})));
                    }
                });
            });
        }
        self.conflicts_panel(ui);
        if let Some(name) = pick {
            self.pick_component(&name);
        }
        if let Some((name, act)) = row_act {
            self.component_row_run(&name, act);
        }
        if let Some((name, args)) = cmd {
            self.assembly_command(name, args);
        }
        if drive.is_some() {
            self.drive_open(drive);
        }
        if let Some((c, act)) = c_act {
            self.constraint_act(&c, act);
        }
        self.ops_panel(ui);
        self.explode_panel(ui);
    }

    /// Select a component by its name, from the list: its body in the view is the selection.
    pub fn pick_component(&mut self, name: &str) {
        let a = self.active;
        let body = self.docs[a]
            .bodies
            .iter()
            .find(|b| b.name == name)
            .map(|b| b.id);
        self.picked_component = Some(name.to_owned());
        match body {
            Some(b) => self.docs[a].select(Some((b, None))),
            None => self.docs[a].select(None),
        }
    }
}

/// What `assembly.interference` found: how many components were checked and the pairs that
/// overlap. The status line and the Interference window both read it from here.
pub fn overlaps_from(r: &Value) -> crate::shell::Overlaps {
    let pairs = r["overlaps"]
        .as_array()
        .map(|l| {
            l.iter()
                .map(|o| {
                    (
                        o["a"].as_str().unwrap_or("?").to_owned(),
                        o["b"].as_str().unwrap_or("?").to_owned(),
                        o["volume"].as_f64().unwrap_or(0.0),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    (r["checked"].as_u64().unwrap_or(0) as usize, pairs)
}

/// What `assembly.interference` says besides the collisions.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OverlapMore {
    /// The threads in their holes: the screw, the hole, the thread and the volume they share (when
    /// it could be worked out).
    pub threads: Vec<(String, String, String, Option<f64>)>,
    /// What is said of a collision, by its two components.
    pub notes: Vec<(String, String, String)>,
    /// The pairs nothing is known of.
    pub unread: Vec<String>,
}

pub fn overlap_more(r: &Value) -> OverlapMore {
    let text = |v: &Value| v.as_str().unwrap_or("?").to_owned();
    let list = |k: &str| r[k].as_array().cloned().unwrap_or_default();
    OverlapMore {
        threads: list("threads")
            .iter()
            .map(|t| {
                (
                    text(&t["screw"]),
                    text(&t["hole"]),
                    text(&t["thread"]),
                    t["volume"].as_f64(),
                )
            })
            .collect(),
        notes: list("overlaps")
            .iter()
            .filter(|o| o["note"].is_string())
            .map(|o| (text(&o["a"]), text(&o["b"]), text(&o["note"])))
            .collect(),
        unread: list("not_checked").iter().map(text).collect(),
    }
}

/// The sentence for the status line: the collisions, then the threads and what was not checked.
pub fn overlap_report(r: &Value) -> String {
    let more = overlap_more(r);
    let mut s = overlap_summary(&overlaps_from(r));
    if !more.threads.is_empty() {
        s.push_str(&format!(
            "; {} thread(s) in their holes",
            more.threads.len()
        ));
    }
    if !more.unread.is_empty() {
        s.push_str(&format!("; {} pair(s) not checked", more.unread.len()));
    }
    s
}

/// The one sentence about an overlap check, for the status line and the window alike.
pub fn overlap_summary(o: &crate::shell::Overlaps) -> String {
    if o.1.is_empty() {
        "No components overlap".into()
    } else {
        format!("{} pair(s) of components overlap", o.1.len())
    }
}

impl Shell {
    /// The bill of materials and the overlaps the session last found, in windows of their own.
    pub fn assembly_results_ui(&mut self, ctx: &egui::Context) {
        // the bill of materials has a window of its own (`bomui.rs`)
        self.bom_window_ui(ctx);
        self.bolt_ui(ctx);
        if let Some((checked, pairs)) = self.overlaps.clone() {
            let unit = self
                .docs
                .get(self.active)
                .map(|d| d.units)
                .unwrap_or_default();
            let head = crate::dialogshell::Head::new("Interference")
                .purpose(crate::dialogshell::purpose_of("Interference"))
                .closable();
            let mut pick: Option<String> = None;
            let more = self.overlap_more.clone();
            let shown = crate::dialogshell::show(
                ctx,
                egui::Id::new("Interference"),
                self.centred(egui::Window::new("Interference")),
                &head,
                |ui| {
                    ui.label(overlap_summary(&(checked, pairs.clone())));
                    if pairs.is_empty() {
                        ui.label(format!("{checked} component(s) checked."));
                    }
                    for (a, b, v) in &pairs {
                        let text = format!(
                            "{a} and {b} overlap by {}",
                            sf_core::units::volume(*v, unit, 1)
                        );
                        if crate::tips::button(ui, &text, None, TIP_KEYS[2], None).clicked() {
                            pick = Some(a.clone());
                        }
                        for n in more.notes.iter().filter(|n| n.0 == *a && n.1 == *b) {
                            ui.label(RichText::new(&n.2).weak());
                        }
                    }
                    if !more.threads.is_empty() {
                        ui.add_space(6.0);
                        ui.label(format!(
                            "{} thread(s) in their holes. These are not collisions.",
                            more.threads.len()
                        ));
                    }
                    for (screw, hole, thread, v) in &more.threads {
                        let much = v.map_or_else(String::new, |v| {
                            format!(" ({})", sf_core::units::volume(v, unit, 1))
                        });
                        let text = format!("{screw} in {hole}: {thread}{much}");
                        if crate::tips::button(ui, &text, None, TIP_KEYS[3], None).clicked() {
                            pick = Some(screw.clone());
                        }
                    }
                    for u in &more.unread {
                        let colour = crate::theme::tokens_of(ui).danger;
                        ui.label(RichText::new(format!("Not checked: {u}")).color(colour));
                    }
                },
            );
            if let Some(a) = pick {
                self.pick_component(&a);
            }
            if shown.closed {
                self.overlaps = None;
            }
        }
    }
}

/// A component being dragged with the pointer in the view.
pub struct AsmDrag {
    pub name: String,
    /// Where its origin was when the drag began.
    pub start: [f64; 3],
    /// The point of the component under the pointer then, and the way the camera looked: the
    /// component slides in the plane through that point square to the view.
    pub hold: [f64; 3],
    pub normal: [f64; 3],
    /// Where the pointer wants it now, and the last place that was free.
    pub target: [f64; 3],
    pub last_good: [f64; 3],
    /// What was last asked of the session, and whether it has answered.
    pub asked: Option<[f64; 3]>,
    pub inflight: bool,
    pub token: u64,
    /// What stops it at the target, if something does.
    pub blocked: Option<String>,
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Where a ray meets a plane (a point and the normal), in front of its start.
pub fn plane_hit(
    origin: [f64; 3],
    dir: [f64; 3],
    point: [f64; 3],
    normal: [f64; 3],
) -> Option<[f64; 3]> {
    let denom = dot3(dir, normal);
    if denom.abs() < 1e-9 {
        return None;
    }
    let d = [
        point[0] - origin[0],
        point[1] - origin[1],
        point[2] - origin[2],
    ];
    let t = dot3(d, normal) / denom;
    (t > 0.0).then(|| [0, 1, 2].map(|i| origin[i] + dir[i] * t))
}

impl Shell {
    /// Pick up the component under the pointer (pixels in the picture, y down). A component that
    /// is held cannot be dragged.
    pub fn drag_begin(&mut self, px: f64, py: f64, size: (f64, f64)) -> bool {
        let a = self.active;
        if !self.assembly_in_front() {
            return false;
        }
        let (o, d) = self.docs[a].camera.ray(px, py, size.0, size.1);
        let hit = {
            let doc = &self.docs[a];
            sf_viewport::ray_hit(
                doc.bodies.iter().filter(|b| !doc.hidden.contains(&b.id)),
                o,
                d,
            )
        };
        let Some(h) = hit else {
            self.status = "Drag: that is not a component".into();
            return false;
        };
        let name = self.docs[a]
            .body(h.body)
            .map(|b| b.name.clone())
            .unwrap_or_default();
        let Some(c) = self.docs[a]
            .assembly
            .as_ref()
            .and_then(|i| i.components.iter().find(|c| c.name == name))
        else {
            return false;
        };
        if c.grounded {
            self.status = format!("{name} is grounded: let it go first (Ground)");
            return false;
        }
        let start = c.position;
        self.preview_token += 1;
        self.drag = Some(AsmDrag {
            name: name.clone(),
            start,
            hold: h.point,
            normal: d,
            target: start,
            last_good: start,
            asked: None,
            inflight: false,
            token: self.preview_token,
            blocked: None,
        });
        self.picked_component = Some(name.clone());
        self.docs[a].select(Some((h.body, None)));
        self.status = format!("Dragging {name}");
        true
    }

    /// The pointer has moved: where the component should be now, and ask the session whether it
    /// can be there.
    pub fn drag_move(&mut self, px: f64, py: f64, size: (f64, f64)) {
        let a = self.active;
        let Some(dr) = &mut self.drag else {
            return;
        };
        let (o, d) = self.docs[a].camera.ray(px, py, size.0, size.1);
        if let Some(p) = plane_hit(o, d, dr.hold, dr.normal) {
            dr.target = [0, 1, 2].map(|i| dr.start[i] + p[i] - dr.hold[i]);
        }
        self.drag_ask();
    }

    /// Ask the session about the target if it is not busy with an earlier one.
    fn drag_ask(&mut self) {
        let a = self.active;
        let (Some(dr), Some(live), Some(doc)) = (
            self.drag.as_mut(),
            self.live.as_ref(),
            self.docs.get(a).and_then(|d| d.id.clone()),
        ) else {
            return;
        };
        if dr.inflight || dr.asked == Some(dr.target) {
            return;
        }
        dr.asked = Some(dr.target);
        dr.inflight = true;
        live.drag_probe(dr.token, &doc, &dr.name, dr.last_good, dr.target);
    }

    /// What the session said about a target: free, and shown; or in the way of another component.
    pub fn drag_answered(&mut self, p: crate::live::Previewed) -> Option<crate::live::Previewed> {
        let a = self.active;
        let Some(dr) = &mut self.drag else {
            return Some(p);
        };
        if p.token != dr.token {
            return Some(p);
        }
        dr.inflight = false;
        let mine = dr.name.clone();
        let (free, in_the_way) = match &p.check {
            Some(c) => (
                c["free"]
                    .as_array()
                    .map(|l| [0, 1, 2].map(|i| l[i].as_f64().unwrap_or(0.0))),
                c["blocked"].as_str().map(str::to_owned),
            ),
            None => (None, None),
        };
        if let (Some(scene), Some(free)) = (p.scene, free) {
            dr.last_good = free;
            if let Some(doc) = self.docs.get_mut(a) {
                doc.set_preview(scene.bodies);
            }
        }
        match in_the_way {
            Some(other) => {
                self.status = format!("{mine} cannot go further: it would run into {other}");
                dr.blocked = Some(other);
            }
            None => dr.blocked = None,
        }
        // the pointer may have moved on while the session was thinking
        self.drag_ask();
        None
    }

    /// The pointer is let go: the component goes to the last free place, as one step.
    pub fn drag_end(&mut self) {
        let a = self.active;
        let Some(dr) = self.drag.take() else {
            return;
        };
        if let Some(doc) = self.docs.get_mut(a) {
            doc.clear_preview();
        }
        self.preview_token += 1;
        if dr.last_good != dr.start {
            self.assembly_command(
                "assembly.move",
                json!({"occurrence": dr.name, "position": dr.last_good}),
            );
            self.drag_note = Some(match &dr.blocked {
                Some(o) => format!("Moved {} as far as it goes: {o} is in the way", dr.name),
                None => format!("Moved {}", dr.name),
            });
        } else if let Some(o) = &dr.blocked {
            self.status = format!("{} did not move: {o} is in the way", dr.name);
        } else {
            self.status = format!("{} stays where it was", dr.name);
        }
    }
}
