//! The device service: opens what there is, polls it at 60 Hz on a thread of its own and sends
//! what it finds to whoever listens.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::axes::{self, AxisMap};
use crate::io::{HidDevice, SpnavSocket, describe, find_devices};
use crate::poll::{Backend, Event, PollInput, Poller};
use crate::settings::Settings;
use crate::{POLL_MS, RESCAN_MS};

/// What the service tells the program.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// Shaped motion: slide x, push, slide z, tilt forward, tilt right, twist.
    Moved([f64; 6]),
    /// A button of the puck went down.
    Button(u32),
    Connected(String),
    Disconnected,
    /// What has actually arrived, for a settings page (about twice a second).
    Status(String),
    /// A frame before any mapping, for the calibration.
    Raw(Backend, [f64; 6]),
}

struct Interface {
    label: String,
    path: PathBuf,
    device: HidDevice,
    frames: u64,
}

/// The device side, driven by `poll` and `rescan`.
pub struct SpaceMouse {
    interfaces: Vec<Interface>,
    spnav: SpnavSocket,
    pub poller: Poller,
    profile_path: Option<PathBuf>,
    live_label: String,
}

impl SpaceMouse {
    pub fn new(profile_path: Option<PathBuf>) -> SpaceMouse {
        let mut m = SpaceMouse {
            interfaces: Vec::new(),
            spnav: SpnavSocket::default(),
            poller: Poller::new(),
            profile_path,
            live_label: String::new(),
        };
        m.reload_profiles();
        m
    }

    /// Look for the daemon's socket only at these places.
    pub fn set_spnav_paths(&mut self, paths: Vec<String>) {
        self.spnav.paths = Some(paths);
    }

    pub fn reload_profiles(&mut self) {
        self.poller.profiles = self
            .profile_path
            .as_deref()
            .map(axes::load_profiles)
            .unwrap_or_default();
    }

    /// Use a measured map from now on, and keep it for next time.
    pub fn set_profile(&mut self, backend: Backend, map: AxisMap) -> bool {
        let product = match backend {
            Backend::Hid => self.poller.hid_product.clone(),
            Backend::Spnav => self.poller.spnav_product.clone(),
            Backend::Tdx => self.poller.tdx_product.clone(),
        };
        let key = axes::profile_key(backend.key(), &product);
        self.poller.profiles.insert(key.clone(), map);
        self.profile_path
            .as_deref()
            .is_some_and(|p| axes::save_profile(p, &key, &map))
    }

    pub fn is_connected(&self) -> bool {
        !self.interfaces.is_empty() || self.spnav.is_open()
    }

    /// Open the daemon's socket and every matching interface that is not open already. The
    /// rescan goes on after the first success on purpose: a wireless puck switched on later, or
    /// paired into another slot of the receiver, appears as a new interface.
    pub fn rescan(&mut self) -> bool {
        let was = self.is_connected();
        self.spnav.open();
        let known: Vec<PathBuf> = self.interfaces.iter().map(|i| i.path.clone()).collect();
        for e in find_devices() {
            if known.contains(&e.path) {
                continue;
            }
            // another program may hold this one; the rest still work
            let Ok(device) = HidDevice::open(&e.path) else {
                continue;
            };
            if self.poller.hid_product.is_empty() {
                self.poller.hid_product = if e.product.is_empty() {
                    "3Dconnexion device".into()
                } else {
                    e.product.clone()
                };
            }
            self.interfaces.push(Interface {
                label: describe(&e),
                path: e.path,
                device,
                frames: 0,
            });
        }
        !was && self.is_connected()
    }

    /// What is open, in one line.
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if !self.interfaces.is_empty() {
            parts.push(format!(
                "{}, {} HID interface(s)",
                self.poller.hid_product,
                self.interfaces.len()
            ));
        }
        if self.spnav.is_open() {
            parts.push(format!("spacenavd ({})", self.poller.spnav_product));
        }
        if parts.is_empty() {
            "No 3Dconnexion device found".into()
        } else {
            parts.join(" + ")
        }
    }

    /// What has actually arrived: "connected" and "sending" are different problems, and a wireless
    /// receiver can sit in the first state for ever.
    pub fn traffic(&self) -> String {
        let p = &self.poller;
        if !self.is_connected() {
            return "Nothing open.".into();
        }
        if p.frames == 0 && p.spnav_frames == 0 {
            return "Open, but no data yet - move the puck.".into();
        }
        let mut parts = Vec::new();
        if p.spnav_frames > 0 {
            parts.push(format!(
                "{} via spacenavd (peak {:.2})",
                p.spnav_frames, self.spnav.peak
            ));
        }
        if p.frames > 0 {
            parts.push(format!("{} raw from {}", p.frames, self.live_label));
        }
        let mut line = parts.join("  |  ");
        if !p.hid.unknown.is_empty() {
            let u: Vec<String> = p
                .hid
                .unknown
                .iter()
                .map(|(k, n)| format!("{k} x{n}"))
                .collect();
            line.push_str(&format!("  |  unrecognised report(s): {}", u.join(", ")));
        }
        line
    }

    /// One poll: drain every raw interface (up to 64 reports each, so nothing is left to queue
    /// up), ask the daemon, and let the machine decide.
    ///
    /// While the support is switched off the queues are still emptied (and thrown away), so that
    /// switching it on does not replay what was done meanwhile; the old program left them to fill.
    pub fn poll(&mut self, settings: &Settings) -> crate::poll::PollOutput {
        let mut input = PollInput {
            hid_open: !self.interfaces.is_empty(),
            spnav_open: self.spnav.is_open(),
            ..PollInput::default()
        };
        if input.spnav_open {
            let (frame, buttons) = self.spnav.read();
            input.spnav = frame;
            input.spnav_buttons = buttons;
            input.spnav_open = self.spnav.is_open(); // the daemon may have gone just now
        }
        let mut gone = Vec::new();
        for (k, i) in self.interfaces.iter_mut().enumerate() {
            for _ in 0..64 {
                match i.device.read() {
                    Ok(Some(r)) => {
                        i.frames += 1;
                        self.live_label.clone_from(&i.label);
                        input.hid_reports.push(r);
                    }
                    Ok(None) => break,
                    Err(_) => {
                        gone.push(k);
                        break;
                    }
                }
            }
        }
        for k in gone.into_iter().rev() {
            self.interfaces.remove(k);
        }
        self.poller.poll(settings, &input)
    }
}

/// A running service: stop it by dropping it or calling `stop`.
pub struct Running {
    stop: Arc<AtomicBool>,
    pub messages: Receiver<Message>,
}

impl Running {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Start looking for a puck and polling it, on a thread of its own. `settings` is read at every
/// poll, so the person's changes act at once. `wake` is called after anything was sent (to ask the
/// window to redraw). `SF_NO_SPACEMOUSE=1` starts nothing.
pub fn spawn(
    settings: Arc<Mutex<Settings>>,
    profile_path: Option<PathBuf>,
    wake: impl Fn() + Send + 'static,
) -> Running {
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = channel();
    let flag = stop.clone();
    if std::env::var("SF_NO_SPACEMOUSE").is_ok_and(|v| v == "1") {
        return Running { stop, messages: rx };
    }
    std::thread::Builder::new()
        .name("spacemouse".into())
        .spawn(move || run(&settings, profile_path, &flag, &tx, &wake))
        .ok();
    Running { stop, messages: rx }
}

fn run(
    settings: &Mutex<Settings>,
    profile_path: Option<PathBuf>,
    stop: &AtomicBool,
    tx: &Sender<Message>,
    wake: &dyn Fn(),
) {
    let mut m = SpaceMouse::new(profile_path);
    let mut next_scan = Instant::now();
    let mut next_status = Instant::now();
    let mut connected = false;
    while !stop.load(Ordering::Relaxed) {
        let now = Instant::now();
        if now >= next_scan {
            m.rescan();
            next_scan = now + Duration::from_millis(RESCAN_MS);
        }
        let s = settings.lock().map(|g| g.clone()).unwrap_or_default();
        let out = m.poll(&s);
        let mut sent = false;
        if m.is_connected() != connected {
            connected = m.is_connected();
            let _ = tx.send(if connected {
                Message::Connected(m.summary())
            } else {
                Message::Disconnected
            });
            sent = true;
        }
        for e in out.events {
            sent |= tx
                .send(match e {
                    Event::Button(b) => Message::Button(b),
                    Event::Raw(be, r) => Message::Raw(be, r),
                })
                .is_ok();
        }
        if let Some(v) = out.moved {
            sent |= tx.send(Message::Moved(v)).is_ok();
        }
        if now >= next_status {
            let _ = tx.send(Message::Status(m.traffic()));
            next_status = now + Duration::from_millis(500);
        }
        if sent {
            wake();
        }
        std::thread::sleep(Duration::from_millis(POLL_MS));
    }
}
