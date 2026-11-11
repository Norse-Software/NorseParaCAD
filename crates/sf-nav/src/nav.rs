//! What the pointer does with the cube and the buttons round it, the way the old program does
//! it: a press on a button works at once; a press on the cube is a click on a facet if it stays
//! put and a turn of the whole view if it is dragged; and every move of the camera is eased.

use sf_viewport::{OrbitCamera, Step, smoothstep};

use crate::V3;
use crate::cube::{Facet, Seen, facets};
use crate::overlay::{Button, CUBE_DRAG_GAIN, MOVE_MS, STEP_DEG, STEP_MS, button_at};

/// How far, along either axis, a press must travel to be a drag and not a click: the platform's
/// own drag distance, which is 10.
pub const DRAG_DISTANCE: f64 = 10.0;

/// What the pointer is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hover {
    /// The index into `Nav::facets`.
    pub facet: Option<usize>,
    pub button: Option<Button>,
}

/// What a press or a click on the nav asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    /// Look from this side of the cube.
    Look([i8; 3]),
    Button(Button),
}

#[derive(Debug, Clone, Copy)]
enum Press {
    /// A button took it; the release is not ours.
    Button,
    /// On the cube, not decided: a click if it stays put.
    Cube { at: [f64; 2], facet: usize },
    /// Dragging the cube: the view turns from the camera the press found.
    Orbit { at: [f64; 2], start: OrbitCamera },
}

/// The cube and its buttons, with what the pointer is doing to them.
pub struct Nav {
    pub facets: Vec<Facet>,
    press: Option<Press>,
}

impl Default for Nav {
    fn default() -> Self {
        Nav {
            facets: facets(),
            press: None,
        }
    }
}

impl Nav {
    pub fn seen(&self, cam: &OrbitCamera, width: f64) -> Seen {
        Seen::in_corner(cam.towards, cam.up, width)
    }

    /// What is under a point of a picture `width` wide.
    pub fn hover(&self, cam: &OrbitCamera, width: f64, x: f64, y: f64) -> Hover {
        Hover {
            facet: self.seen(cam, width).pick(&self.facets, x, y),
            button: button_at(width, x, y),
        }
    }

    pub fn over(&self, cam: &OrbitCamera, width: f64, x: f64, y: f64) -> bool {
        let h = self.hover(cam, width, x, y);
        h.facet.is_some() || h.button.is_some()
    }

    /// A left press. A button's action comes back at once; a press on the cube comes back as
    /// `None` and is held until it is dragged or let go. `taken` says whether the nav has it.
    pub fn press(
        &mut self,
        cam: &OrbitCamera,
        width: f64,
        x: f64,
        y: f64,
    ) -> (bool, Option<Action>) {
        self.press = None;
        let h = self.hover(cam, width, x, y);
        if let Some(b) = h.button {
            self.press = Some(Press::Button);
            return (true, Some(Action::Button(b)));
        }
        if let Some(f) = h.facet {
            self.press = Some(Press::Cube {
                at: [x, y],
                facet: f,
            });
            return (true, None);
        }
        (false, None)
    }

    /// The pointer moved with the button down. Once a press on the cube has gone far enough it
    /// is a drag, and the camera it asks for comes back: the trackball turn from where the press
    /// began, `CUBE_DRAG_GAIN` times as far, about `about`. `size` is the picture's.
    pub fn drag(
        &mut self,
        cam: &OrbitCamera,
        x: f64,
        y: f64,
        size: [f64; 2],
        about: V3,
    ) -> Option<OrbitCamera> {
        match self.press? {
            Press::Cube { at, .. } => {
                if (x - at[0]).abs() <= DRAG_DISTANCE && (y - at[1]).abs() <= DRAG_DISTANCE {
                    return None;
                }
                self.press = Some(Press::Orbit { at, start: *cam });
                self.drag(cam, x, y, size, about)
            }
            Press::Orbit { at, start } => {
                let to = [
                    at[0] + CUBE_DRAG_GAIN * (x - at[0]),
                    at[1] + CUBE_DRAG_GAIN * (y - at[1]),
                ];
                Some(start.trackball(at, to, size, about))
            }
            Press::Button => None,
        }
    }

    /// The button let go: a click on the cube if it never became a drag.
    pub fn release(&mut self) -> Option<Action> {
        match self.press.take()? {
            Press::Cube { facet, .. } => Some(Action::Look(self.facets[facet].dir)),
            _ => None,
        }
    }

    pub fn dragging(&self) -> bool {
        matches!(self.press, Some(Press::Orbit { .. }))
    }

    pub fn pressing(&self) -> bool {
        self.press.is_some()
    }
}

/// A move of the camera under way.
#[derive(Debug, Clone, Copy)]
pub enum Move {
    /// The eye, target and up each go in a line from one camera to the other.
    Ease {
        from: OrbitCamera,
        to: OrbitCamera,
        ms: f64,
    },
    /// An arrow's turn: the camera is turned a part of the whole step about a point.
    Turn {
        from: OrbitCamera,
        step: Step,
        deg: f64,
        about: V3,
        ms: f64,
    },
}

impl Move {
    /// Where the camera is `elapsed_ms` into the move, and whether it has got there.
    pub fn at(&self, elapsed_ms: f64) -> (OrbitCamera, bool) {
        match *self {
            Move::Ease { from, to, ms } => {
                if elapsed_ms >= ms {
                    return (to, true);
                }
                (from.lerp(&to, smoothstep(elapsed_ms / ms)), false)
            }
            Move::Turn {
                from,
                step,
                deg,
                about,
                ms,
            } => {
                if elapsed_ms >= ms {
                    return (from.stepped(step, deg, about), true);
                }
                (
                    from.stepped(step, deg * smoothstep(elapsed_ms / ms), about),
                    false,
                )
            }
        }
    }

    pub fn end(&self) -> OrbitCamera {
        self.at(f64::INFINITY).0
    }
}

/// The move a click or a button asks for, from the camera as it is. `fit` frames the model
/// from a camera (as the front end's own fit does); `about` is the point turns go round.
/// `None` for a button that is not a move (the menu).
pub fn plan(
    action: Action,
    cam: &OrbitCamera,
    about: V3,
    fit: impl Fn(&mut OrbitCamera),
) -> Option<Move> {
    let ease = |dir: V3| {
        let mut to = cam.looked_toward(dir);
        fit(&mut to);
        Move::Ease {
            from: *cam,
            to,
            ms: MOVE_MS,
        }
    };
    let turn = |step, deg| Move::Turn {
        from: *cam,
        step,
        deg,
        about,
        ms: STEP_MS,
    };
    Some(match action {
        Action::Look(dir) => ease(dir.map(f64::from)),
        Action::Button(b) => match b {
            Button::Home => {
                // the home view's up is the default one, whatever the camera had
                let mut to = cam.looking_along([1.0, -1.0, 1.0]);
                fit(&mut to);
                Move::Ease {
                    from: *cam,
                    to,
                    ms: MOVE_MS,
                }
            }
            Button::Reverse => turn(Step::YawLeft, 180.0),
            Button::PitchUp => turn(Step::PitchUp, STEP_DEG),
            Button::PitchDown => turn(Step::PitchDown, STEP_DEG),
            Button::YawLeft => turn(Step::YawLeft, STEP_DEG),
            Button::YawRight => turn(Step::YawRight, STEP_DEG),
            Button::RollCcw => turn(Step::RollCcw, STEP_DEG),
            Button::RollCw => turn(Step::RollCw, STEP_DEG),
            Button::Menu => return None,
        },
    })
}
