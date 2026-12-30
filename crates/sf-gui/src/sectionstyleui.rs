//! Section views with more than one plane and the visual styles of the 3D view (wave 5, agent
//! 5.3).
//!
//! The Section window (`tools3d.rs`) keeps its first plane in `Doc::section`; what this adds is
//! kept in `Doc::cut_more`: more planes (up to four in all), whether material goes where any
//! plane takes it or only where all of them do (two planes: a quarter cut), the caps (open,
//! filled, hatched) and the bodies or components left whole. The Visual Style window picks how
//! faces and edges are drawn (`sf_viewport::VisualStyle`), the outline over any style and how
//! faint x-ray is.
//!
//! Both are shared with the session through a [`ViewLookLink`], so `view.section` and
//! `view.style` from an agent change the window, and say what the window shows.

use eframe::egui::{self, WidgetInfo, WidgetType};
use sf_part::commands::{
    CutAxis, CutCaps, CutCombine, CutKeep, CutPlane, SectionSpec, ViewLookLink, install_view_look,
};
use sf_viewport::{Caps, ClipPlane, Combine, Section, SectionView, Viewport, VisualStyle};

use crate::docs::Doc;
use crate::shell::Shell;

/// The most planes in all (the first is `Doc::section`).
pub const MAX_PLANES: usize = sf_viewport::cutview::MAX_PLANES;

/// What the Section window adds to its first plane, per document.
#[derive(Debug, Clone, PartialEq)]
pub struct CutMore {
    /// The planes after the first.
    pub extra: Vec<Section>,
    pub combine: Combine,
    pub caps: Caps,
    pub hatch_mm: f64,
    /// Bodies (components) left whole, by name.
    pub uncut: Vec<String>,
}

impl Default for CutMore {
    fn default() -> Self {
        CutMore {
            extra: Vec::new(),
            combine: Combine::Any,
            caps: Caps::Colour,
            hatch_mm: 3.0,
            uncut: Vec::new(),
        }
    }
}

/// The Visual Style window and the link to the session.
pub struct ViewLook {
    pub style: VisualStyle,
    pub outline: bool,
    pub xray_opacity: f32,
    pub open: bool,
    pub link: ViewLookLink,
    linked: bool,
}

impl Default for ViewLook {
    fn default() -> Self {
        ViewLook {
            style: VisualStyle::ShadedEdges,
            outline: false,
            xray_opacity: 0.25,
            open: false,
            link: ViewLookLink::default(),
            linked: false,
        }
    }
}

/// The style the view is given and whether it draws the edges itself: the plain shaded styles
/// follow the window's *Show edges* switch, so that switch keeps working.
pub fn renderer_style(style: VisualStyle, show_edges: bool) -> (VisualStyle, bool) {
    match style {
        VisualStyle::Shaded | VisualStyle::ShadedEdges => (VisualStyle::Shaded, show_edges),
        other => (other, false),
    }
}

/// The style the window shows as chosen: shaded with or without edges as the switch says.
pub fn shown_style(style: VisualStyle, show_edges: bool) -> VisualStyle {
    match style {
        VisualStyle::Shaded | VisualStyle::ShadedEdges if show_edges => VisualStyle::ShadedEdges,
        VisualStyle::Shaded | VisualStyle::ShadedEdges => VisualStyle::Shaded,
        other => other,
    }
}

/// The section the view draws for a document: its planes, caps and the bodies left whole.
pub fn view_of(doc: &Doc) -> Option<SectionView> {
    let first = doc.section?;
    let more = &doc.cut_more;
    let planes = std::iter::once(first)
        .chain(more.extra.iter().copied())
        .take(MAX_PLANES)
        .map(|s| ClipPlane::axis(s.axis, s.position, s.keep_below))
        .collect();
    let uncut = doc
        .bodies
        .iter()
        .filter(|b| more.uncut.contains(&b.name))
        .map(|b| b.id)
        .collect();
    Some(SectionView {
        planes,
        combine: more.combine,
        caps: more.caps,
        cap_colour: None,
        hatch_mm: more.hatch_mm,
        uncut,
    })
}

/// Give the view a document's section and the window's style.
pub fn apply(vp: &mut Viewport, doc: &Doc, look: (VisualStyle, bool, f32), show_edges: bool) {
    let (style, edges) = renderer_style(look.0, show_edges);
    vp.set_section_view(view_of(doc));
    vp.set_visual_style(style);
    vp.set_show_edges(edges);
    vp.set_outline(look.1);
    vp.set_xray_opacity(look.2);
    // the floor, the shadow and the reflection only dress the view
    vp.set_plain_from(Some(crate::displayui::EXTRA_BASE));
}

fn spec_of(doc: &Doc) -> Option<SectionSpec> {
    let first = doc.section?;
    let plane = |s: &Section| CutPlane {
        axis: CutAxis::of(s.axis),
        position: s.position,
        keep: if s.keep_below {
            CutKeep::Below
        } else {
            CutKeep::Above
        },
    };
    let more = &doc.cut_more;
    Some(SectionSpec {
        planes: std::iter::once(&first)
            .chain(&more.extra)
            .map(plane)
            .collect(),
        combine: match more.combine {
            Combine::Any => CutCombine::Any,
            Combine::All => CutCombine::All,
        },
        caps: match more.caps {
            Caps::Off => CutCaps::Off,
            Caps::Colour => CutCaps::Colour,
            Caps::Hatch => CutCaps::Hatch,
        },
        hatch_mm: more.hatch_mm,
        uncut: more.uncut.clone(),
    })
}

/// Put a section a command asked for on a document.
fn take_spec(doc: &mut Doc, spec: Option<&SectionSpec>) {
    let Some(spec) = spec else {
        doc.section = None;
        doc.dirty = true;
        return;
    };
    let mut planes = spec.planes.iter().map(|p| Section {
        axis: p.axis.index(),
        position: p.position,
        keep_below: p.keep == CutKeep::Below,
    });
    doc.section = planes.next();
    doc.cut_more = CutMore {
        extra: planes.take(MAX_PLANES - 1).collect(),
        combine: match spec.combine {
            CutCombine::Any => Combine::Any,
            CutCombine::All => Combine::All,
        },
        caps: match spec.caps {
            CutCaps::Off => Caps::Off,
            CutCaps::Colour => Caps::Colour,
            CutCaps::Hatch => Caps::Hatch,
        },
        hatch_mm: spec.hatch_mm,
        uncut: spec.uncut.clone(),
    };
    doc.dirty = true;
}

/// A selectable row with its name for the screen reader and its tip; true when clicked.
fn choice(ui: &mut egui::Ui, on: bool, label: &str, key: &str) -> bool {
    let r = crate::theme::paint::selectable_row(ui, on, label);
    r.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, on, label));
    crate::tips::on(r, key, label, None).clicked()
}

fn check(ui: &mut egui::Ui, value: &mut bool, label: &str, key: &str) -> bool {
    let r = crate::theme::paint::checkbox(ui, value, label);
    let on = *value;
    r.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, label));
    crate::tips::on(r, key, label, None).changed()
}

impl Shell {
    /// Keep the session's link and the window in step: given to the session once; what a
    /// command asked for is taken; otherwise the link is told what the window shows.
    pub fn view_look_tick(&mut self) {
        let Some(live) = &self.live else {
            return;
        };
        if !self.view_look.linked {
            self.view_look.linked = true;
            let link = self.view_look.link.clone();
            live.background(move |host| {
                let _ = host.run(move |s, _| install_view_look(s, link));
            });
        }
        // what a command asked for, taken and cleared in one go
        let mut taken = None;
        self.view_look.link.update(|s| {
            if s.asked_section || s.asked_style {
                taken = Some(s.clone());
                s.asked_section = false;
                s.asked_style = false;
            }
        });
        let i = self.active.min(self.docs.len().saturating_sub(1));
        if let Some(st) = taken {
            if st.asked_section
                && let Some(d) = self.docs.get_mut(i)
            {
                take_spec(d, st.section.as_ref());
                if d.section.is_some() {
                    self.section_open = true;
                }
            }
            if st.asked_style {
                if let Some(s) = VisualStyle::from_key(&st.style) {
                    self.pick_style(s);
                }
                self.view_look.outline = st.outline;
                self.view_look.xray_opacity = st.xray_opacity as f32;
                for d in &mut self.docs {
                    d.dirty = true;
                }
            }
        }
        let section = self.docs.get(i).and_then(spec_of);
        let style = shown_style(self.view_look.style, self.show_edges)
            .key()
            .to_owned();
        let (outline, xray) = (
            self.view_look.outline,
            f64::from(self.view_look.xray_opacity),
        );
        self.view_look.link.update(|s| {
            s.window = true;
            // (a command that came in since is taken at the next frame)
            if s.asked_section || s.asked_style {
                return;
            }
            s.section = section;
            s.style = style;
            s.outline = outline;
            s.xray_opacity = xray;
        });
    }

    /// Choose a style: the plain shaded ones set the *Show edges* switch.
    pub fn pick_style(&mut self, s: VisualStyle) {
        self.view_look.style = s;
        match s {
            VisualStyle::Shaded => self.show_edges = false,
            VisualStyle::ShadedEdges => self.show_edges = true,
            _ => {}
        }
        for d in &mut self.docs {
            d.dirty = true;
        }
    }

    /// What the view's style is now: (style, outline, x-ray opacity).
    pub fn view_look_now(&self) -> (VisualStyle, bool, f32) {
        (
            self.view_look.style,
            self.view_look.outline,
            self.view_look.xray_opacity,
        )
    }

    /// The part of the Section window past its first plane: more planes, the quarter cut, the
    /// caps and the bodies left whole. Shown while the model is cut.
    pub fn section_more_ui(&mut self, ui: &mut egui::Ui) {
        let i = self.active;
        let Some(doc) = self.docs.get(i) else {
            return;
        };
        let (Some(first), Some((lo, hi))) = (doc.section, doc.bounds) else {
            return;
        };
        let mut more = doc.cut_more.clone();
        let before = more.clone();
        let selected = doc
            .selected
            .and_then(|(b, _)| doc.body(b))
            .map(|b| b.name.clone());
        ui.separator();
        let mut remove = None;
        // (the planes scroll when there is no room for all of them: the window stays whole on a
        // small screen at a large interface size)
        let room = ui.ctx().content_rect().height() * 0.16;
        egui::ScrollArea::vertical()
            .id_salt("section_more_planes")
            .max_height(room)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for (k, s) in more.extra.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(format!("Plane {}", k + 2));
                        let was = s.axis;
                        for (axis, name) in ["X", "Y", "Z"].iter().enumerate() {
                            if choice(ui, s.axis == axis, name, "section:Plane axis") {
                                s.axis = axis;
                            }
                        }
                        if s.axis != was {
                            s.position = (lo[s.axis] + hi[s.axis]) / 2.0;
                        }
                        if crate::tips::button(ui, "Remove", None, "section:Remove plane", None)
                            .clicked()
                        {
                            remove = Some(k);
                        }
                    });
                    ui.horizontal(|ui| {
                        let r = crate::theme::paint::slider(
                            ui,
                            egui::Slider::new(&mut s.position, lo[s.axis]..=hi[s.axis])
                                .fixed_decimals(1),
                        );
                        r.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::Slider, true, "Plane position")
                        });
                        crate::tips::on(r, "section:Plane position", "Plane position", None);
                        check(
                            ui,
                            &mut s.keep_below,
                            "Keep its smaller side",
                            "section:Keep its smaller side",
                        );
                    });
                }
            });
        if let Some(k) = remove {
            more.extra.remove(k);
        }
        ui.horizontal(|ui| {
            if 1 + more.extra.len() < MAX_PLANES
                && crate::tips::button(ui, "Add plane", None, "section:Add plane", None).clicked()
            {
                // square to the next axis, through the middle
                let axis = (first.axis + 1 + more.extra.len()) % 3;
                more.extra.push(Section {
                    axis,
                    position: (lo[axis] + hi[axis]) / 2.0,
                    keep_below: true,
                });
            }
            if !more.extra.is_empty() {
                let mut quarter = more.combine == Combine::All;
                if check(
                    ui,
                    &mut quarter,
                    "Cut only where all planes cut",
                    "section:Cut only where all planes cut",
                ) {
                    more.combine = if quarter { Combine::All } else { Combine::Any };
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Cut faces");
            for c in Caps::ALL {
                if choice(ui, more.caps == c, c.label(), "section:Cut faces") {
                    more.caps = c;
                }
            }
        });
        if let Some(name) = selected {
            let whole = more.uncut.contains(&name);
            let label = if whole {
                "Cut the selected one again"
            } else {
                "Leave the selected one whole"
            };
            if crate::tips::button(ui, label, None, "section:Leave whole", None).clicked() {
                if whole {
                    more.uncut.retain(|n| *n != name);
                } else {
                    more.uncut.push(name);
                }
            }
        }
        if !more.uncut.is_empty() {
            ui.label(format!("Left whole: {}", more.uncut.join(", ")));
        }
        if more != before {
            self.docs[i].cut_more = more;
            self.docs[i].dirty = true;
        }
    }

    /// The Visual Style window.
    pub fn view_style_ui(&mut self, ctx: &egui::Context) {
        self.view_look_tick();
        if !self.view_look.open {
            return;
        }
        let shown = shown_style(self.view_look.style, self.show_edges);
        let mut picked = None;
        let mut outline = self.view_look.outline;
        let mut xray = self.view_look.xray_opacity;
        let win = self
            .centred_tall(egui::Window::new("Visual Style"))
            .resizable(false);
        let head = crate::dialogshell::Head::new("Visual Style")
            .purpose(crate::dialogshell::purpose_of("Visual Style"))
            .closable();
        let out = crate::dialogshell::show(ctx, egui::Id::new("Visual Style"), win, &head, |ui| {
            // two columns: the shaded styles, then the line styles
            egui::Grid::new("visual_style_choices")
                .num_columns(2)
                .show(ui, |ui| {
                    for pair in VisualStyle::ALL.chunks(2) {
                        for s in pair {
                            let key = format!("style:{}", s.label());
                            if choice(ui, shown == *s, s.label(), &key) {
                                picked = Some(*s);
                            }
                        }
                        ui.end_row();
                    }
                });
            ui.separator();
            check(ui, &mut outline, "Outline", "style:Outline over any style");
            let mut x = f64::from(xray);
            let r = crate::theme::paint::slider(
                ui,
                egui::Slider::new(&mut x, 0.05..=1.0)
                    .text("X-ray faces")
                    .fixed_decimals(2),
            );
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Slider, true, "X-ray faces"));
            crate::tips::on(r, "style:X-ray faces", "X-ray faces", None);
            xray = x as f32;
        });
        if let Some(s) = picked {
            self.pick_style(s);
        }
        if outline != self.view_look.outline || (xray - self.view_look.xray_opacity).abs() > 1e-6 {
            self.view_look.outline = outline;
            self.view_look.xray_opacity = xray;
            for d in &mut self.docs {
                d.dirty = true;
            }
        }
        if out.closed {
            self.view_look.open = false;
        }
    }
}

/// The keys of the tips of the controls here (the Section window's own are in `tools3d.rs`).
pub fn tip_keys() -> Vec<String> {
    let mut keys: Vec<String> = [
        "Visual Style",
        "section:Plane axis",
        "section:Remove plane",
        "section:Plane position",
        "section:Keep its smaller side",
        "section:Add plane",
        "section:Cut only where all planes cut",
        "section:Cut faces",
        "section:Leave whole",
        "style:Outline over any style",
        "style:X-ray faces",
    ]
    .map(str::to_owned)
    .to_vec();
    keys.extend(VisualStyle::ALL.map(|s| format!("style:{}", s.label())));
    keys
}
