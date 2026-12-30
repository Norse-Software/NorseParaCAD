//! The Display window (wave 5, agent 5.5): the camera's lens (perspective with a field of view,
//! or parallel), a floor under the model, its shadow, the model's reflection in the floor and
//! the sky behind it. It opens from the menu under the view cube's third round button.
//!
//! The settings are a [`DisplayLink`] shared with the session, so the agent's `view.set_display`
//! and this window say the same thing, and `view.render` draws what the window shows. The 3D
//! view gets the floor, the shadow and the mirror image as extra bodies (numbered from
//! [`EXTRA_BASE`], never picked): the shadow is the model's triangles flattened onto the floor
//! by the light's direction, the mirror image is the model turned over about the floor with the
//! floor drawn see-through in front of it. The maths is in `sf_render::display`.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use sf_kernel::mesh::FaceMesh;
use sf_part::commands::{DisplayLink, install_display};
use sf_render::display::{DisplaySettings, MAX_FOV, MIN_ELEVATION, MIN_FOV, Sky, extras};
use sf_render::{Scene, Triangle};
use sf_viewport::{Body, Surface, Viewport};

use crate::shell::Shell;

/// The first number given to the bodies that dress the view; no body of a document is
/// numbered this high.
pub const EXTRA_BASE: u32 = 0xFFFF_0000;
const FLOOR_ID: u32 = EXTRA_BASE;
const SHADOW_ID: u32 = EXTRA_BASE + 1;
const MIRROR_ID: u32 = EXTRA_BASE + 2;

/// What the window and the dressing of the views keep.
#[derive(Default)]
pub struct DisplayState {
    pub link: DisplayLink,
    linked: bool,
    pub open: bool,
    /// The bodies put into each view, and what they were made from.
    placed: HashMap<usize, (u64, Vec<u32>)>,
    revision: u64,
}

fn mesh_of(triangles: &[Triangle]) -> FaceMesh {
    let mut positions = Vec::with_capacity(triangles.len() * 9);
    let mut normals = Vec::with_capacity(triangles.len() * 9);
    let mut indices = Vec::with_capacity(triangles.len() * 3);
    for t in triangles {
        for k in 0..3 {
            indices.push((positions.len() / 3) as u32);
            positions.extend_from_slice(&t.p[k]);
            normals.extend_from_slice(&t.n[k]);
        }
    }
    FaceMesh {
        deflection: 0.0,
        positions,
        normals,
        indices,
    }
}

fn plain_body(id: u32, name: &str, colour: [u8; 3], tris: &[Triangle], opacity: f32) -> Body {
    Body {
        id,
        name: name.to_owned(),
        colour,
        revision: 0,
        faces: vec![Some(mesh_of(tris))],
        edges: Vec::new(),
        surface: (opacity < 1.0).then(|| Surface {
            opacity,
            ..Surface::default()
        }),
        face_surfaces: Default::default(),
    }
}

/// `body` turned over about the plane z = `floor_z`: the faces mirrored (and wound the other
/// way, so their fronts stay fronts), no edges.
fn mirrored(body: &Body, id: u32, floor_z: f64) -> Body {
    let faces = body
        .faces
        .iter()
        .map(|f| {
            f.as_ref().map(|f| {
                let mut positions = f.positions.clone();
                for p in positions.as_chunks_mut::<3>().0 {
                    p[2] = 2.0 * floor_z - p[2];
                }
                let mut normals = f.normals.clone();
                for n in normals.as_chunks_mut::<3>().0 {
                    n[2] = -n[2];
                }
                let mut indices = f.indices.clone();
                for t in indices.as_chunks_mut::<3>().0 {
                    t.swap(1, 2);
                }
                FaceMesh {
                    deflection: f.deflection,
                    positions,
                    normals,
                    indices,
                }
            })
        })
        .collect();
    Body {
        id,
        name: format!("{} (reflection)", body.name),
        colour: body.colour,
        revision: 0,
        faces,
        edges: Vec::new(),
        surface: body.surface.clone(),
        face_surfaces: body.face_surfaces.clone(),
    }
}

/// The bodies that dress a view of `shown`: the floor, the shadow and the mirror images. None
/// when nothing is asked for, there is nothing to dress, or the eye is under the floor (it
/// would hide the model).
pub fn dressing(shown: &[&Body], s: &DisplaySettings, eye_z: f64) -> Vec<Body> {
    let want_floor = s.floor || s.reflection > 0.0;
    if !(want_floor || s.shadows) {
        return Vec::new();
    }
    let mut scene = Scene::default();
    for b in shown {
        b.add_to_scene(&mut scene, false);
    }
    let Some(bounds) = scene.bounds() else {
        return Vec::new();
    };
    if eye_z < bounds.0[2] {
        return Vec::new();
    }
    let plan = DisplaySettings {
        reflection: 0.0,
        floor: want_floor,
        ..*s
    };
    let e = extras(&scene.triangles, bounds, &plan);
    let mut out = Vec::new();
    if want_floor && !e.floor.is_empty() {
        let opacity = if s.reflection > 0.0 {
            ((1.0 - s.reflection) as f32).max(0.04)
        } else {
            1.0
        };
        out.push(plain_body(
            FLOOR_ID,
            "Floor",
            s.floor_colour,
            &e.floor,
            opacity,
        ));
    }
    if let Some(t) = e.shadow.first() {
        out.push(plain_body(SHADOW_ID, "Shadow", t.colour, &e.shadow, 1.0));
    }
    if s.reflection > 0.0 && scene.triangles.len() <= sf_render::display::MAX_TRIANGLES {
        for (n, b) in shown.iter().enumerate() {
            out.push(mirrored(b, MIRROR_ID + n as u32, e.floor_z));
        }
    }
    out
}

fn signature(s: &DisplaySettings, shown: &[&Body], eye_z: f64, floor_below: bool) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for v in [
        s.shadow_strength,
        s.light_azimuth_deg,
        s.light_elevation_deg,
        s.reflection,
    ] {
        v.to_bits().hash(&mut h);
    }
    (s.shadows, s.floor, s.floor_colour, s.sky as u8).hash(&mut h);
    for b in shown {
        (b.id, b.revision, b.faces.len()).hash(&mut h);
    }
    // the eye's side of the floor matters, not where exactly it is
    (floor_below, eye_z.is_finite()).hash(&mut h);
    h.finish()
}

impl DisplayState {
    /// Dress the view numbered `view`: called when the view is drawn, after its bodies are
    /// synced. `eye_z` is the height of the eye.
    pub fn apply(&mut self, view: usize, vp: &mut Viewport, shown: &[&Body], eye_z: f64) {
        let s = self.link.get();
        if let Some(ground) = s.sky.backdrop() {
            vp.set_ground(Some(ground));
        }
        let on = s.shadows || s.floor || s.reflection > 0.0;
        let lowest = shown
            .iter()
            .filter_map(|b| b.bounds())
            .map(|(lo, _)| lo[2])
            .fold(f64::INFINITY, f64::min);
        let sig = signature(&s, shown, eye_z, eye_z < lowest);
        let have = vp.body_ids();
        if let Some((old, ids)) = self.placed.get(&view) {
            if on && *old == sig && ids.iter().all(|i| have.contains(i)) {
                return;
            }
            for id in ids.clone() {
                vp.remove(id);
            }
            self.placed.remove(&view);
        }
        if !on {
            return;
        }
        let mut ids = Vec::new();
        for mut b in dressing(shown, &s, eye_z) {
            self.revision += 1;
            b.revision = self.revision;
            ids.push(b.id);
            vp.upsert(&b);
        }
        self.placed.insert(view, (sig, ids));
    }
}

/// Floor colour from the look's own ground, so the floor belongs to the window.
fn floor_from(t: &crate::theme::Tokens) -> [u8; 3] {
    let c = t.view_bottom;
    [c.r(), c.g(), c.b()]
}

/// A slider with a name for the screen reader and a tip. `true` when the person moved it.
fn slider(
    ui: &mut egui::Ui,
    label: &str,
    key: &str,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    shown: impl Fn(f64) -> String,
) -> bool {
    ui.label(label);
    let before = *value;
    ui.horizontal(|ui| {
        let r = crate::theme::paint::slider(
            ui,
            egui::Slider::new(value, range)
                .show_value(false)
                .step_by(1.0 / 100.0),
        );
        let v = *value;
        r.widget_info(|| WidgetInfo::slider(true, v, label));
        crate::tips::on(r, key, label, None);
        ui.label(shown(*value));
    });
    ui.end_row();
    (*value - before).abs() > 1e-9
}

impl Shell {
    /// Keep the link between the session and the window: given to the session once, and the
    /// floor's colour follows the look.
    pub fn display_tick(&mut self) {
        let Some(live) = &self.live else {
            return;
        };
        if !self.display.linked {
            self.display.linked = true;
            let link = self.display.link.clone();
            live.background(move |host| {
                let _ = host.run(move |s, _| install_display(s, link));
            });
        }
        let floor = floor_from(&crate::theme::Tokens::of_dark(self.look, self.dark));
        let mut s = self.display.link.get();
        if s.floor_colour != floor {
            s.floor_colour = floor;
            self.display.link.set(s);
        }
    }

    /// The Display window.
    pub fn display_ui(&mut self, ctx: &egui::Context) {
        self.display_tick();
        if !self.display.open {
            return;
        }
        let mut s = self.display.link.get();
        let before = s;
        let mut close = false;
        let active = self.active.min(self.docs.len().saturating_sub(1));
        let (mut perspective, mut fov) = self
            .docs
            .get(active)
            .map_or((s.perspective, s.fov_deg), |d| {
                (d.camera.perspective, d.camera.fov_deg)
            });
        let (p0, f0) = (perspective, fov);
        let height = ctx.content_rect().height();
        egui::Window::new("Display")
            .id(egui::Id::new("display_window"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, 150.0))
            .show(ctx, |ui| {
                ui.set_min_width(320.0);
                egui::ScrollArea::vertical()
                    .max_height((height * 0.6).max(200.0))
                    .auto_shrink([true, true])
                    .show(ui, |ui| {
                        ui.label(RichText::new("Camera").strong());
                        ui.horizontal(|ui| {
                            let r =
                                crate::theme::paint::selectable_row(ui, perspective, "Perspective");
                            r.widget_info(|| {
                                WidgetInfo::selected(
                                    WidgetType::RadioButton,
                                    true,
                                    perspective,
                                    "Perspective",
                                )
                            });
                            if crate::tips::on(r, "display:Perspective", "Perspective", None)
                                .clicked()
                            {
                                perspective = true;
                            }
                            let r = crate::theme::paint::selectable_row(
                                ui,
                                !perspective,
                                "Orthographic",
                            );
                            let ortho = !perspective;
                            r.widget_info(|| {
                                WidgetInfo::selected(
                                    WidgetType::RadioButton,
                                    true,
                                    ortho,
                                    "Orthographic",
                                )
                            });
                            if crate::tips::on(r, "display:Orthographic", "Orthographic", None)
                                .clicked()
                            {
                                perspective = false;
                            }
                        });
                        egui::Grid::new("display_camera")
                            .num_columns(2)
                            .show(ui, |ui| {
                                slider(
                                    ui,
                                    "Field of view",
                                    "display:Field of view",
                                    &mut fov,
                                    MIN_FOV..=MAX_FOV,
                                    |v| format!("{v:.0}°"),
                                );
                            });
                        ui.separator();
                        ui.label(RichText::new("Floor and shadow").strong());
                        for (flag, label, key) in [
                            (&mut s.floor, "Floor", "display:Floor"),
                            (&mut s.shadows, "Shadow", "display:Shadow"),
                        ] {
                            let r = crate::theme::paint::checkbox(ui, flag, label);
                            let on = *flag;
                            r.widget_info(|| {
                                WidgetInfo::selected(WidgetType::Checkbox, true, on, label)
                            });
                            crate::tips::on(r, key, label, None);
                        }
                        egui::Grid::new("display_floor")
                            .num_columns(2)
                            .show(ui, |ui| {
                                slider(
                                    ui,
                                    "Shadow strength",
                                    "display:Shadow strength",
                                    &mut s.shadow_strength,
                                    0.0..=1.0,
                                    |v| format!("{:.0}%", v * 100.0),
                                );
                                slider(
                                    ui,
                                    "Light direction",
                                    "display:Light direction",
                                    &mut s.light_azimuth_deg,
                                    0.0..=360.0,
                                    |v| format!("{v:.0}°"),
                                );
                                slider(
                                    ui,
                                    "Light height",
                                    "display:Light height",
                                    &mut s.light_elevation_deg,
                                    MIN_ELEVATION..=90.0,
                                    |v| format!("{v:.0}°"),
                                );
                                slider(
                                    ui,
                                    "Reflection",
                                    "display:Reflection",
                                    &mut s.reflection,
                                    0.0..=1.0,
                                    |v| format!("{:.0}%", v * 100.0),
                                );
                            });
                        ui.separator();
                        ui.label(RichText::new("Sky").strong());
                        egui::Grid::new("display_sky")
                            .num_columns(2)
                            .show(ui, |ui| {
                                ui.label("Sky");
                                let r = egui::ComboBox::from_id_salt("display_sky_choice")
                                    .selected_text(s.sky.label())
                                    .show_ui(ui, |ui| {
                                        for sky in Sky::ALL {
                                            ui.selectable_value(&mut s.sky, sky, sky.label());
                                        }
                                    });
                                r.response.widget_info(|| {
                                    WidgetInfo::labeled(WidgetType::ComboBox, true, "Sky")
                                });
                                crate::tips::on(r.response, "display:Sky", "Sky", None);
                                ui.end_row();
                                slider(
                                    ui,
                                    "Sky light",
                                    "display:Sky light",
                                    &mut s.sky_strength,
                                    0.0..=4.0,
                                    |v| format!("{v:.2}"),
                                );
                            });
                    });
                ui.separator();
                if crate::tips::button(ui, "Close", None, "display:Close", None).clicked() {
                    close = true;
                }
            });
        if close {
            self.display.open = false;
        }
        if perspective != p0 || (fov - f0).abs() > 1e-9 {
            s.perspective = perspective;
            s.fov_deg = fov;
            if let Some(d) = self.docs.get_mut(active) {
                d.camera.perspective = perspective;
                d.camera.fov_deg = fov;
                d.dirty = true;
            }
        }
        if s != before {
            self.display.link.set(s);
            for d in &mut self.docs {
                d.dirty = true;
            }
            ctx.request_repaint();
        }
    }
}
