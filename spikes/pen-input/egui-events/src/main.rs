//! What does a pen reach egui with? A window that logs every input event eframe hands to egui.
//!
//! Every event of `RawInput::events` is printed to stderr (one line, with the frame time) and the
//! newest ones are listed in the right half of the window. The left half is a drawing area: a
//! stroke is drawn with a width taken from the touch force, when the platform sends one (on Linux
//! with winit 0.30 it does not; on Windows a pen arrives as a touch with a pressure; see
//! docs/TABLET-FEASIBILITY.md). The status line shows the pointer state egui derives from the
//! events: position, hover, the five pointer buttons, touches, the two-finger zoom.
//!
//! Run (by a person, on the machine with the tablet):
//!   cargo run -p egui-events 2> pen-log.txt
//! Then: hover the pen, touch down, drag, press each barrel button, turn the pen round (eraser),
//! press the pad's keys and ring, touch with a finger, pinch. The log shows what arrived.

use std::collections::VecDeque;

use eframe::egui;
use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};

const KEEP: usize = 200;

struct Spy {
    backend: String,
    lines: VecDeque<String>,
    strokes: Vec<Vec<(egui::Pos2, f32)>>,
    last_force: Option<f32>,
    count: u64,
}

impl Spy {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let backend = match cc.display_handle().map(|h| h.as_raw()) {
            Ok(RawDisplayHandle::Wayland(_)) => "Wayland".to_owned(),
            Ok(RawDisplayHandle::Xlib(_)) => "X11 (Xlib)".to_owned(),
            Ok(RawDisplayHandle::Xcb(_)) => "X11 (XCB)".to_owned(),
            Ok(RawDisplayHandle::Windows(_)) => "Windows".to_owned(),
            Ok(RawDisplayHandle::AppKit(_)) => "macOS".to_owned(),
            Ok(other) => format!("{other:?}"),
            Err(e) => format!("no display handle ({e})"),
        };
        eprintln!("backend: {backend}");
        Spy {
            backend,
            lines: VecDeque::new(),
            strokes: Vec::new(),
            last_force: None,
            count: 0,
        }
    }

    fn note(&mut self, line: String) {
        eprintln!("{line}");
        self.lines.push_front(line);
        self.lines.truncate(KEEP);
    }
}

impl eframe::App for Spy {
    /// Called with the input of each frame before egui sees it: the place where a future pen layer
    /// would add its own events. Here it only records them.
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        let t = raw.time.unwrap_or_default();
        for e in &raw.events {
            if let egui::Event::Touch { force, .. } = e {
                self.last_force = *force;
            }
            self.count += 1;
            let line = format!("{t:10.4} {e:?}");
            self.note(line);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let status = ui.input(|i| {
            let p = &i.pointer;
            let buttons: Vec<&str> = [
                (egui::PointerButton::Primary, "primary"),
                (egui::PointerButton::Secondary, "secondary"),
                (egui::PointerButton::Middle, "middle"),
                (egui::PointerButton::Extra1, "extra1"),
                (egui::PointerButton::Extra2, "extra2"),
            ]
            .into_iter()
            .filter(|(b, _)| p.button_down(*b))
            .map(|(_, n)| n)
            .collect();
            let touch = i.multi_touch().map_or_else(
                || "no multi-touch".to_owned(),
                |m| format!("{} touches, zoom {:.3}", m.num_touches, m.zoom_delta),
            );
            format!(
                "{} | pos {:?} | hover {} | buttons [{}] | any touch {} | {} | last force {:?} | {} events",
                self.backend,
                p.latest_pos(),
                p.has_pointer(),
                buttons.join(" "),
                i.any_touches(),
                touch,
                self.last_force,
                self.count
            )
        });
        ui.monospace(status);
        ui.separator();
        ui.columns(2, |cols| {
            let size = cols[0].available_size();
            let (response, painter) = cols[0].allocate_painter(size, egui::Sense::drag());
            painter.rect_filled(response.rect, 0.0, cols[0].visuals().extreme_bg_color);
            if response.drag_started() {
                self.strokes.push(Vec::new());
            }
            if response.dragged()
                && let (Some(pos), Some(stroke)) =
                    (response.interact_pointer_pos(), self.strokes.last_mut())
            {
                // Width from the force when there is one, else a fixed 2 points.
                let width = self.last_force.map_or(2.0, |f| 1.0 + 12.0 * f);
                stroke.push((pos, width));
            }
            let colour = cols[0].visuals().text_color();
            for stroke in &self.strokes {
                for w in stroke.windows(2) {
                    painter.line_segment([w[0].0, w[1].0], egui::Stroke::new(w[1].1, colour));
                }
            }
            egui::ScrollArea::vertical().show(&mut cols[1], |ui| {
                for line in &self.lines {
                    ui.monospace(line);
                }
            });
        });
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 800.0])
            .with_title("pen input spike"),
        ..Default::default()
    };
    eframe::run_native(
        "pen-input-spike",
        options,
        Box::new(|cc| Ok(Box::new(Spy::new(cc)))),
    )
}
