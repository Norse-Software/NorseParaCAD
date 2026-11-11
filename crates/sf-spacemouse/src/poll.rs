//! The polling machine: what to make of each poll's worth of news from the three ways in, with
//! the experience of the old program behind it.
//!
//! * The raw HID queues are drained on **every** poll, even when what is in them is thrown away:
//!   packets nobody reads do not evaporate, they queue in the OS, and the instant a driver went
//!   quiet (the instant the puck is released) the lot arrived at once and replayed the gesture.
//! * A spacenavd socket that is open owns the puck, because the daemon and the raw interface both
//!   see every movement and describe it in different conventions; the one exception is a daemon
//!   that is running but has no device, which never says anything while the raw interface is busy:
//!   after `DAEMON_DEAF_POLLS` of that, the raw one takes over.
//! * The puck stops sending once it is centred, so motion decays to zero rather than staying
//!   latched; a raw interface gets two frames of grace (silence there can be a dropped packet),
//!   a driver's silence is an answer.

use std::collections::BTreeMap;

use crate::axes::{self, AxisMap};
use crate::parse::HidState;
use crate::settings::Settings;

/// Polls where only the raw interface had anything to say, while the socket was open and silent,
/// before the daemon is judged deaf.
pub const DAEMON_DEAF_POLLS: u32 = 45;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Hid,
    Spnav,
    /// The vendor driver (Windows only; nothing here supplies it).
    Tdx,
}

impl Backend {
    pub fn key(self) -> &'static str {
        match self {
            Backend::Hid => "hid",
            Backend::Spnav => "spnav",
            Backend::Tdx => "tdx",
        }
    }
}

/// What one poll found.
#[derive(Debug, Default, Clone)]
pub struct PollInput {
    /// A raw interface is open.
    pub hid_open: bool,
    pub spnav_open: bool,
    pub tdx_open: bool,
    /// Six axes from the vendor driver, if it had any.
    pub tdx: Option<[f64; 6]>,
    /// Six axes from the daemon, scaled to about -1..1, if it had any, and its button presses.
    pub spnav: Option<[f64; 6]>,
    pub spnav_buttons: Vec<u32>,
    /// Every report the raw interfaces had, drained.
    pub hid_reports: Vec<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Button(u32),
    /// A frame as it arrived, before any axis mapping (for the calibration).
    Raw(Backend, [f64; 6]),
}

#[derive(Debug, Default, Clone)]
pub struct PollOutput {
    /// The shaped motion, if there is any.
    pub moved: Option<[f64; 6]>,
    pub events: Vec<Event>,
}

#[derive(Debug, Default)]
pub struct Poller {
    pub hid: HidState,
    pub profiles: BTreeMap<String, AxisMap>,
    pub hid_product: String,
    pub spnav_product: String,
    pub tdx_product: String,
    /// The motion in the canonical frame, before shaping.
    pub state: [f64; 6],
    pub frames: u64,
    pub tdx_frames: u64,
    pub spnav_frames: u64,
    pub idle_frames: u32,
    pub hid_only_polls: u32,
    pub daemon_deaf: bool,
}

impl Poller {
    pub fn new() -> Poller {
        Poller {
            spnav_product: "spacenavd (Linux)".into(),
            ..Poller::default()
        }
    }

    fn product_for(&self, backend: Backend) -> &str {
        match backend {
            Backend::Hid => &self.hid_product,
            Backend::Spnav => &self.spnav_product,
            Backend::Tdx => &self.tdx_product,
        }
    }

    pub fn map_for(&self, backend: Backend) -> AxisMap {
        axes::resolve(backend.key(), self.product_for(backend), &self.profiles)
    }

    fn mapped(&self, backend: Backend, raw: &[f64; 6], events: &mut Vec<Event>) -> [f64; 6] {
        events.push(Event::Raw(backend, *raw));
        self.map_for(backend).apply(raw)
    }

    /// One poll.
    pub fn poll(&mut self, settings: &Settings, input: &PollInput) -> PollOutput {
        let mut out = PollOutput::default();
        let connected = input.hid_open || input.tdx_open || input.spnav_open;
        if !settings.enabled || !connected {
            return out;
        }
        let tdx = input.tdx;
        // the daemon is only asked when the driver said nothing
        let spnav = if tdx.is_none() && input.spnav_open {
            for b in &input.spnav_buttons {
                out.events.push(Event::Button(*b));
            }
            input.spnav
        } else {
            None
        };
        let driver_sensor = tdx.is_some() || spnav.is_some();
        let daemon_owns = input.spnav_open && !self.daemon_deaf;
        let consume =
            !driver_sensor && self.tdx_frames == 0 && self.spnav_frames == 0 && !daemon_owns;
        let got_data = !input.hid_reports.is_empty();
        if consume {
            for r in &input.hid_reports {
                self.frames += 1;
                let d = self.hid.consume(r);
                for b in d.pressed {
                    out.events.push(Event::Button(b));
                }
                if d.touched {
                    let raw = self.hid.raw;
                    self.state = self.mapped(Backend::Hid, &raw, &mut out.events);
                }
            }
        }
        if input.spnav_open
            && spnav.is_none()
            && tdx.is_none()
            && got_data
            && self.spnav_frames == 0
        {
            self.hid_only_polls += 1;
            if self.hid_only_polls >= DAEMON_DEAF_POLLS {
                self.daemon_deaf = true;
            }
        } else if spnav.is_some() {
            self.hid_only_polls = 0;
        }
        if let Some(t) = tdx {
            self.tdx_frames += 1;
            self.idle_frames = 0;
            self.state = self.mapped(Backend::Tdx, &t, &mut out.events);
        } else if let Some(s) = spnav {
            self.spnav_frames += 1;
            self.idle_frames = 0;
            self.state = self.mapped(Backend::Spnav, &s, &mut out.events);
        } else if got_data && consume {
            self.idle_frames = 0;
        } else {
            self.idle_frames += 1;
            let grace = if self.tdx_frames > 0 || self.spnav_frames > 0 {
                0
            } else {
                2
            };
            if self.idle_frames > grace && self.state.iter().any(|v| *v != 0.0) {
                self.state = [0.0; 6];
            }
        }
        let values = settings.shaped(&self.state);
        if values.iter().any(|v| v.abs() > 1e-9) {
            out.moved = Some(values);
        }
        out
    }
}
