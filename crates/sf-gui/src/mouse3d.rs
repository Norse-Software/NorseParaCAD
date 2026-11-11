//! The SpaceMouse in the window: what the service sends moves the camera of the document in front,
//! and a small window tunes it (speeds, dead zone, reversed axes), as the old program's did.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText};
use sf_spacemouse::axes::CANON;
use sf_spacemouse::service::{Message, Running};
use sf_spacemouse::settings::Settings;

use crate::shell::Shell;

/// The puck buttons that mean "fit all" in the old program.
pub const FIT_BUTTONS: [u32; 4] = [0, 1, 2, 31];

/// The old labels of the six axes, in the order the old window lists them.
pub const AXIS_LABELS: [(usize, &str); 6] = [
    (0, "Slide left / right (Pan X)"),
    (2, "Slide up / down (Pan Y)"),
    (1, "Push / pull (Zoom)"),
    (3, "Tilt forward / back (Pitch)"),
    (4, "Tilt left / right (Roll)"),
    (5, "Twist (Yaw)"),
];

pub struct Panel {
    pub settings: Arc<Mutex<Settings>>,
    pub running: Option<Running>,
    /// What is open, when something is.
    pub connected: Option<String>,
    /// What has arrived, for the window.
    pub status: String,
    /// The last shaped values, for the live line.
    pub live: [f64; 6],
    pub open: bool,
    /// Saved settings are written when they change (off in tests).
    pub persist: bool,
}

impl Default for Panel {
    fn default() -> Self {
        Panel {
            settings: Arc::new(Mutex::new(Settings::default())),
            running: None,
            connected: None,
            status: "Not looking for a device.".into(),
            live: [0.0; 6],
            open: false,
            persist: false,
        }
    }
}

impl Panel {
    /// Read the saved settings and start looking for a puck.
    pub fn start(&mut self, ctx: &egui::Context) {
        if let Ok(mut s) = self.settings.lock() {
            *s = sf_spacemouse::config::load_settings();
        }
        self.persist = true;
        let c = ctx.clone();
        self.running = Some(sf_spacemouse::service::spawn(
            self.settings.clone(),
            Some(sf_spacemouse::config::profile_file()),
            move || c.request_repaint(),
        ));
        self.status = "Looking for a device...".into();
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

impl Shell {
    /// Take what the service has said and act on it.
    pub fn pump_spacemouse(&mut self) {
        let mut msgs = Vec::new();
        if let Some(r) = &self.sm.running {
            while let Ok(m) = r.messages.try_recv() {
                msgs.push(m);
            }
        }
        for m in msgs {
            self.handle_spacemouse(m);
        }
    }

    /// One message of the service.
    pub fn handle_spacemouse(&mut self, m: Message) {
        match m {
            Message::Moved(v) => {
                self.sm.live = v;
                let s = self.sm.settings();
                let i = self.active;
                if i >= self.docs.len() || self.home {
                    return;
                }
                // a move of the puck takes the camera over from any move under way
                self.finish_move_of(i);
                let aspect = self.viewport_rects.get(&i).map_or(1.5, |r| {
                    f64::from(r.width()) / f64::from(r.height().max(1.0))
                });
                let doc = &mut self.docs[i];
                let about = doc.bounds.map_or(doc.camera.target, |(lo, hi)| {
                    [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0)
                });
                if doc.camera.apply_puck(
                    v,
                    [s.pan_speed, s.zoom_speed, s.rotate_speed],
                    aspect,
                    Some(about),
                ) {
                    doc.dirty = true;
                }
            }
            Message::Button(b) => {
                if FIT_BUTTONS.contains(&b) {
                    self.run_command("Fit");
                }
            }
            Message::Connected(name) => {
                self.status = format!("{name} connected.");
                self.sm.connected = Some(name);
            }
            Message::Disconnected => self.sm.connected = None,
            Message::Status(s) => self.sm.status = s,
            Message::Raw(..) => {}
        }
    }

    /// The tuning window.
    pub fn spacemouse_window(&mut self, ctx: &egui::Context) {
        if !self.sm.open {
            return;
        }
        let mut open = true;
        let mut s = self.sm.settings();
        let before = s.clone();
        self.centred(egui::Window::new("SpaceMouse"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                let line = match &self.sm.connected {
                    Some(n) => format!("{n}\\n{}", self.sm.status),
                    None => {
                        "No 3Dconnexion device found. Plug one in, or start spacenavd.".to_owned()
                    }
                };
                ui.label(line.replace("\\n", "\n"));
                ui.checkbox(&mut s.enabled, "Use the SpaceMouse to navigate");
                egui::Grid::new("sm_speeds").num_columns(2).show(ui, |ui| {
                    for (label, v, hi) in [
                        ("Overall speed", &mut s.sensitivity, 3.0),
                        ("Pan", &mut s.pan_speed, 3.0),
                        ("Zoom", &mut s.zoom_speed, 3.0),
                        ("Orbit", &mut s.rotate_speed, 3.0),
                        ("Dead zone", &mut s.deadzone, 0.4),
                    ] {
                        let lo = if label == "Dead zone" { 0.0 } else { 0.1 };
                        ui.label(label);
                        let r = ui.add(
                            egui::Slider::new(v, lo..=hi)
                                .step_by(0.01)
                                .fixed_decimals(2),
                        );
                        r.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Slider, true, label)
                        });
                        ui.end_row();
                    }
                });
                ui.checkbox(
                    &mut s.dominant_axis,
                    "Dominant axis only (one motion at a time)",
                );
                ui.group(|ui| {
                    ui.label("Reverse an axis");
                    for (axis, label) in AXIS_LABELS {
                        ui.checkbox(&mut s.invert[axis], label);
                    }
                });
                let live: Vec<String> = CANON
                    .iter()
                    .zip(self.sm.live)
                    .map(|(n, v)| format!("{n} {v:+.2}"))
                    .collect();
                ui.label(RichText::new(live.join("  ")).monospace().weak());
                ui.horizontal(|ui| {
                    if ui.button("Reset").clicked() {
                        s = Settings::default();
                    }
                    if ui.button("Done").clicked() {
                        self.sm.open = false;
                    }
                });
            });
        if !open {
            self.sm.open = false;
        }
        if s != before {
            if let Ok(mut g) = self.sm.settings.lock() {
                *g = s.clone();
            }
            if self.sm.persist {
                sf_spacemouse::config::save_settings(&s);
            }
        }
    }
}
