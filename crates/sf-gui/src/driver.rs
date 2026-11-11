//! Moves the pointer, presses buttons and turns the wheel inside the app by putting events in
//! egui's input, so the real window can be exercised without a person: used for the picture and
//! the numbers of the probe. (Real window events from outside come in step 6.)

use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2};

use crate::shell::Shell;

pub struct Driver {
    frame: u64,
    pub script: Vec<Step>,
}

#[derive(Debug, Clone)]
pub enum Step {
    /// Move to a place in the active view: fractions of its width and height.
    Move(f32, f32),
    /// Move to the nearest body to the middle of the view.
    MoveToBody,
    /// Move to a place in points from the window's top left.
    MoveAbs(f32, f32),
    Press,
    Release,
    Wheel(f32),
    /// Do nothing for some frames.
    Wait(u32),
    Key(egui::Key),
    Log(&'static str),
    /// Give the comment field the keyboard focus.
    FocusComment,
    /// Open the properties panel, as the View tab's button does.
    OpenProperties,
    /// Show another document (by number).
    Activate(usize),
}

impl Driver {
    pub fn demo() -> Driver {
        use Step::*;
        let script = vec![
            Wait(15),
            MoveToBody,
            Wait(6),
            Log("hover"),
            Press,
            Release,
            Wait(4),
            Log("clicked"),
            Press,
            Move(0.55, 0.5),
            Move(0.6, 0.52),
            Move(0.65, 0.55),
            Release,
            Wait(4),
            Log("orbited"),
            Wheel(120.0),
            Wait(4),
            Log("zoomed"),
            Wait(30),
            Log("done"),
        ];
        Driver { frame: 0, script }
    }

    /// Only gives the comment field the keyboard focus, so that keys sent from outside the
    /// window (wtype) land in it.
    pub fn text() -> Driver {
        Driver {
            frame: 0,
            script: vec![
                Step::Wait(5),
                Step::OpenProperties,
                Step::Wait(10),
                Step::FocusComment,
                Step::Wait(5),
                Step::Log("focused"),
            ],
        }
    }

    /// Drags the Properties panel's tab into the middle of the documents' panel.
    pub fn drag_panel() -> Driver {
        use Step::*;
        Driver {
            frame: 0,
            script: vec![
                Wait(15),
                MoveAbs(1056.0, 156.0),
                Wait(3),
                Press,
                Wait(2),
                MoveAbs(1000.0, 200.0),
                Wait(2),
                MoveAbs(800.0, 300.0),
                Wait(2),
                MoveAbs(600.0, 380.0),
                Wait(3),
                Release,
                Wait(5),
                Log("dragged"),
            ],
        }
    }

    /// Rests the pointer on the Extrude button, to see what the highlight takes in.
    pub fn hover_ribbon() -> Driver {
        use Step::*;
        Driver {
            frame: 0,
            script: vec![Wait(10), MoveAbs(102.0, 76.0), Wait(5), Log("hovering")],
        }
    }

    pub fn feed(&mut self, ctx: &egui::Context, input: &mut egui::RawInput, shell: &mut Shell) {
        self.frame += 1;
        let rect = shell.viewport_rects.get(&shell.active).copied();
        let at = |fx: f32, fy: f32| {
            rect.map(|r| Pos2::new(r.min.x + r.width() * fx, r.min.y + r.height() * fy))
        };
        let Some(step) = self.script.first().cloned() else {
            return;
        };
        let mut done = true;
        match step {
            Step::Move(fx, fy) => {
                if let Some(p) = at(fx, fy) {
                    input.events.push(Event::PointerMoved(p));
                    shell.log.push(format!("moved {fx},{fy}"));
                } else {
                    done = false;
                }
            }
            Step::MoveToBody => {
                let a = shell.active;
                match shell.aim_at_a_body(a).and_then(|(fx, fy)| at(fx, fy)) {
                    Some(p) => {
                        input.events.push(Event::PointerMoved(p));
                        shell
                            .log
                            .push(format!("moved to a body at {:.0},{:.0}", p.x, p.y));
                    }
                    None => done = false,
                }
            }
            Step::MoveAbs(x, y) => {
                input.events.push(Event::PointerMoved(Pos2::new(x, y)));
            }
            Step::Press | Step::Release => {
                if let Some(p) = ctx.input(|i| i.pointer.latest_pos()) {
                    input.events.push(Event::PointerButton {
                        pos: p,
                        button: PointerButton::Primary,
                        pressed: matches!(step, Step::Press),
                        modifiers: Modifiers::NONE,
                    });
                }
            }
            Step::Wheel(dy) => {
                input.events.push(Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, dy),
                    phase: egui::TouchPhase::Move,
                    modifiers: Modifiers::NONE,
                });
            }
            Step::Wait(n) => {
                if n > 1 {
                    self.script[0] = Step::Wait(n - 1);
                    done = false;
                }
            }
            Step::Key(k) => input.events.push(Event::Key {
                key: k,
                physical_key: Some(k),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }),
            Step::OpenProperties => shell.want_panel = Some(crate::shell::Tab::Properties),
            Step::FocusComment => {
                ctx.memory_mut(|m| m.request_focus(egui::Id::new("comment")));
            }
            Step::Activate(i) => shell.active = i,
            Step::Log(s) => {
                let d = &shell.docs[shell.active];
                let line = format!(
                    "{s}: hovered {:?} selected {:?} yaw {:.3} pitch {:.3} distance {:.1}",
                    d.hovered,
                    d.selected,
                    d.camera.yaw(),
                    d.camera.pitch(),
                    d.camera.distance
                );
                println!("{line}");
                shell.log.push(line);
            }
        }
        if done {
            self.script.remove(0);
        }
        ctx.request_repaint();
    }
}
