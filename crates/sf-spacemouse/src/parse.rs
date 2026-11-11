//! The bytes a puck or its daemon sends: spacenavd's socket stream, the raw HID reports, and
//! where the daemon's socket may be.

use std::collections::BTreeMap;

use crate::FULL_SCALE;

/// An event of the spacenavd stream.
#[derive(Debug, Clone, PartialEq)]
pub enum SpnavEvent {
    /// x, y, z, rx, ry, rz in the daemon's raw counts.
    Motion([f64; 6]),
    Button {
        pressed: bool,
        number: i32,
    },
}

/// Turns the spacenavd socket's byte stream into events. The socket is a stream: a read can
/// return half a record, or several. Each record is eight native 32-bit ints
/// `[type, a, b, c, d, e, f, period]`, with type 0 motion (a..f are x y z rx ry rz), 1 button
/// press and 2 button release (a is the button number); other types (device, config and
/// raw-axis notices) are skipped. This is libspnav's own wire format.
#[derive(Debug, Default)]
pub struct SpnavParser {
    buffer: Vec<u8>,
}

impl SpnavParser {
    pub const RECORD: usize = 32;
    /// A stalled reader never grows the buffer past this.
    pub const MAX_BACKLOG: usize = Self::RECORD * 256;

    pub fn reset(&mut self) {
        self.buffer.clear();
    }

    /// The complete events in order.
    pub fn feed(&mut self, data: &[u8]) -> Vec<SpnavEvent> {
        self.buffer.extend_from_slice(data);
        if self.buffer.len() > Self::MAX_BACKLOG {
            // keep the newest bytes, and stay on a record boundary
            let cut = self.buffer.len() - Self::MAX_BACKLOG;
            self.buffer.drain(..cut);
            let skip = self.buffer.len() % Self::RECORD;
            self.buffer.drain(..skip);
        }
        let mut events = Vec::new();
        let mut at = 0;
        while self.buffer.len() - at >= Self::RECORD {
            let mut r = [0i32; 8];
            for (i, v) in r.iter_mut().enumerate() {
                let b = &self.buffer[at + i * 4..at + i * 4 + 4];
                *v = i32::from_ne_bytes([b[0], b[1], b[2], b[3]]);
            }
            at += Self::RECORD;
            match r[0] {
                0 => events.push(SpnavEvent::Motion(
                    [1, 2, 3, 4, 5, 6].map(|k| f64::from(r[k])),
                )),
                1 | 2 => events.push(SpnavEvent::Button {
                    pressed: r[0] == 1,
                    number: r[1],
                }),
                _ => {}
            }
        }
        self.buffer.drain(..at);
        events
    }
}

/// Where spacenavd's socket may be, in the order libspnav tries them: `SPNAV_SOCKET`, then
/// `socket =` in `/etc/spnavrc`, then a per-user socket in `XDG_RUNTIME_DIR`, then
/// `/var/run/spnav.sock`. `rc` is the text of the rc file, if there is one.
pub fn spnav_socket_paths(env: &dyn Fn(&str) -> Option<String>, rc: Option<&str>) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    if let Some(p) = env("SPNAV_SOCKET").filter(|p| !p.is_empty()) {
        paths.push(p);
    }
    if let Some(text) = rc {
        for line in text.lines() {
            let t = line.trim();
            if t.starts_with("socket") && t.contains('=') {
                let value = t.split_once('=').map_or("", |x| x.1).trim();
                if !value.is_empty() {
                    paths.push(value.to_owned());
                    break;
                }
            }
        }
    }
    if let Some(r) = env("XDG_RUNTIME_DIR").filter(|r| !r.is_empty()) {
        paths.push(if r.ends_with('/') {
            format!("{r}spnav.sock")
        } else {
            format!("{r}/spnav.sock")
        });
    }
    paths.push("/var/run/spnav.sock".to_owned());
    let mut seen = Vec::new();
    paths.retain(|p| {
        if seen.contains(p) {
            false
        } else {
            seen.push(p.clone());
            true
        }
    });
    paths
}

/// What the raw HID reports have said so far: report 1 is translation (or all six axes on newer
/// firmware), 2 rotation, 3 the button bits; three signed 16-bit little-endian numbers each way.
#[derive(Debug, Default, Clone)]
pub struct HidState {
    pub raw: [f64; 6],
    pub buttons: u32,
    pub unknown: BTreeMap<u8, u32>,
    pub last_frame: Option<(u8, Vec<u8>)>,
}

/// What one report did.
#[derive(Debug, Default, PartialEq)]
pub struct Decoded {
    /// The axes changed.
    pub touched: bool,
    /// Buttons that went down with this report, lowest first.
    pub pressed: Vec<u32>,
}

fn i16s(b: &[u8], n: usize) -> impl Iterator<Item = f64> + '_ {
    (0..n).map(move |k| f64::from(i16::from_le_bytes([b[2 * k], b[2 * k + 1]])) / FULL_SCALE)
}

impl HidState {
    /// Take one report (its first byte is the report number).
    pub fn consume(&mut self, data: &[u8]) -> Decoded {
        let mut out = Decoded::default();
        let Some((&report, payload)) = data.split_first() else {
            return out;
        };
        self.last_frame = Some((report, payload[..payload.len().min(16)].to_vec()));
        if report == 1 {
            if payload.len() >= 12 {
                for (k, v) in i16s(payload, 6).enumerate() {
                    self.raw[k] = v;
                }
                out.touched = true;
            } else if payload.len() >= 6 {
                for (k, v) in i16s(payload, 3).enumerate() {
                    self.raw[k] = v;
                }
                out.touched = true;
            }
        } else if report == 2 && payload.len() >= 6 {
            for (k, v) in i16s(payload, 3).enumerate() {
                self.raw[3 + k] = v;
            }
            out.touched = true;
        } else if report == 3 && !payload.is_empty() {
            let mut mask = 0u32;
            for (k, b) in payload.iter().take(4).enumerate() {
                mask |= u32::from(*b) << (8 * k);
            }
            let newly = mask & !self.buttons;
            self.buttons = mask;
            out.pressed = (0..32).filter(|bit| newly & (1 << bit) != 0).collect();
        } else {
            *self.unknown.entry(report).or_insert(0) += 1;
        }
        out
    }
}
