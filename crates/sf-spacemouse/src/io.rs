//! The machine's side: which HID interfaces are a SpaceMouse, reading them without blocking, and
//! the spacenavd socket.

use std::fs::File;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

use crate::FULL_SCALE;
use crate::parse::{SpnavEvent, SpnavParser, spnav_socket_paths};

pub const VENDOR_IDS: [u16; 2] = [0x256F, 0x046D];
pub const MULTI_AXIS_USAGE_PAGE: u32 = 0x01;
pub const MULTI_AXIS_USAGE: u32 = 0x08;

pub const KNOWN_3D_PIDS: [u16; 22] = [
    0xC603, 0xC605, 0xC606, 0xC621, 0xC623, 0xC625, 0xC626, 0xC627, 0xC628, 0xC629, 0xC62B, 0xC62E,
    0xC62F, 0xC631, 0xC632, 0xC633, 0xC635, 0xC636, 0xC640, 0xC651, 0xC652, 0xC658,
];

/// One HID interface as the system lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HidEntry {
    pub path: PathBuf,
    pub vendor_id: u16,
    pub product_id: u16,
    pub product: String,
    pub usage_page: u32,
    pub usage: u32,
    /// The USB interface number, if known (-1 or `None` when not).
    pub interface: Option<i32>,
}

/// Is this interface a 3Dconnexion or older Logitech multi-axis device? By its usage when the
/// system says it; on Linux with hidraw the usage is often 0, so by vendor, product and name.
pub fn is_multi_axis(e: &HidEntry) -> bool {
    if !VENDOR_IDS.contains(&e.vendor_id) {
        return false;
    }
    if e.usage_page == MULTI_AXIS_USAGE_PAGE && e.usage == MULTI_AXIS_USAGE {
        return true;
    }
    let name = e.product.to_lowercase();
    let known = KNOWN_3D_PIDS.contains(&e.product_id);
    if e.vendor_id == 0x256F {
        return known || !name.contains("cadmouse");
    }
    if known
        || (0xC620..=0xC655).contains(&e.product_id)
        || [
            "space",
            "navigator",
            "pilot",
            "ball",
            "traveler",
            "3d",
            "puck",
        ]
        .iter()
        .any(|k| name.contains(k))
    {
        return true;
    }
    e.usage_page == 0
        && e.usage == 0
        && matches!(e.interface, None | Some(-1) | Some(0) | Some(1))
        && (0xC620..=0xC65F).contains(&e.product_id)
}

/// A short label for one interface of one device.
pub fn describe(e: &HidEntry) -> String {
    let name = if e.product.is_empty() {
        match e.vendor_id {
            0x256F => format!("3Dconnexion SpaceMouse (0x{:04X})", e.product_id),
            0x046D => format!("Logitech 3D Device (0x{:04X})", e.product_id),
            _ => "SpaceMouse device".to_owned(),
        }
    } else {
        e.product.clone()
    };
    match e.interface {
        None | Some(-1) => name,
        Some(n) => format!("{name} #{n}"),
    }
}

/// Every HID interface the system lists (from `/sys/class/hidraw`).
pub fn enumerate(sys: &Path) -> Vec<HidEntry> {
    let Ok(dir) = std::fs::read_dir(sys) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for d in dir.flatten() {
        let name = d.file_name().to_string_lossy().into_owned();
        if !name.starts_with("hidraw") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(d.path().join("device/uevent")) else {
            continue;
        };
        let (mut vid, mut pid, mut product) = (None, None, String::new());
        for line in text.lines() {
            if let Some(id) = line.strip_prefix("HID_ID=") {
                let parts: Vec<&str> = id.split(':').collect();
                if parts.len() == 3 {
                    vid = u32::from_str_radix(parts[1], 16).ok().map(|v| v as u16);
                    pid = u32::from_str_radix(parts[2], 16).ok().map(|v| v as u16);
                }
            } else if let Some(n) = line.strip_prefix("HID_NAME=") {
                product = n.to_owned();
            }
        }
        let (Some(vendor_id), Some(product_id)) = (vid, pid) else {
            continue;
        };
        let interface = std::fs::read_to_string(d.path().join("device/../bInterfaceNumber"))
            .ok()
            .and_then(|t| i32::from_str_radix(t.trim(), 16).ok());
        out.push(HidEntry {
            path: PathBuf::from("/dev").join(&name),
            vendor_id,
            product_id,
            product,
            usage_page: 0,
            usage: 0,
            interface,
        });
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// Every SpaceMouse interface attached now.
pub fn find_devices() -> Vec<HidEntry> {
    enumerate(Path::new("/sys/class/hidraw"))
        .into_iter()
        .filter(is_multi_axis)
        .collect()
}

/// An open HID interface, read without blocking.
pub struct HidDevice {
    file: File,
}

impl HidDevice {
    pub fn open(path: &Path) -> std::io::Result<HidDevice> {
        // O_NONBLOCK on Linux
        const O_NONBLOCK: i32 = 0o4000;
        let file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(O_NONBLOCK)
            .open(path)?;
        Ok(HidDevice { file })
    }

    /// The next report, `Ok(None)` when there is none, an error when the device is gone.
    pub fn read(&mut self) -> std::io::Result<Option<Vec<u8>>> {
        let mut buf = [0u8; 64];
        match self.file.read(&mut buf) {
            Ok(0) => Ok(None),
            Ok(n) => Ok(Some(buf[..n].to_vec())),
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::Interrupted =>
            {
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }
}

/// The spacenavd daemon's socket.
pub struct SpnavSocket {
    sock: Option<UnixStream>,
    parser: SpnavParser,
    pub path: String,
    pub peak: f64,
    /// Where to look instead of where libspnav looks (for tests).
    pub paths: Option<Vec<String>>,
}

impl Default for SpnavSocket {
    fn default() -> Self {
        SpnavSocket {
            sock: None,
            parser: SpnavParser::default(),
            path: String::new(),
            peak: 0.0,
            paths: None,
        }
    }
}

impl SpnavSocket {
    pub fn is_open(&self) -> bool {
        self.sock.is_some()
    }

    pub fn open(&mut self) -> bool {
        if self.sock.is_some() {
            return true;
        }
        let paths = self.paths.clone().unwrap_or_else(|| {
            let rc = std::fs::read_to_string("/etc/spnavrc").ok();
            let env = |k: &str| std::env::var(k).ok();
            spnav_socket_paths(&env, rc.as_deref())
        });
        for path in paths {
            if !Path::new(&path).exists() {
                continue;
            }
            let Ok(s) = UnixStream::connect(&path) else {
                continue;
            };
            if s.set_nonblocking(true).is_err() {
                continue;
            }
            self.sock = Some(s);
            self.path = path;
            self.parser.reset();
            return true;
        }
        false
    }

    pub fn close(&mut self) {
        self.sock = None;
        self.parser.reset();
    }

    /// The latest six axes (scaled to about -1..1, in the daemon's own order and signs) and the
    /// buttons pressed since the last read.
    pub fn read(&mut self) -> (Option<[f64; 6]>, Vec<u32>) {
        let mut events = Vec::new();
        let mut gone = false;
        if let Some(s) = self.sock.as_mut() {
            let mut buf = [0u8; 4096];
            loop {
                match s.read(&mut buf) {
                    Ok(0) => {
                        gone = true; // the daemon went away
                        break;
                    }
                    Ok(n) => events.extend(self.parser.feed(&buf[..n])),
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            || e.kind() == std::io::ErrorKind::Interrupted =>
                    {
                        break;
                    }
                    Err(_) => {
                        gone = true;
                        break;
                    }
                }
            }
        }
        if gone {
            self.close();
        }
        let mut latest = None;
        let mut buttons = Vec::new();
        for e in events {
            match e {
                SpnavEvent::Motion(m) => latest = Some(m),
                SpnavEvent::Button {
                    pressed: true,
                    number,
                } if number >= 0 => buttons.push(number as u32),
                SpnavEvent::Button { .. } => {}
            }
        }
        let raw = latest.map(|m| m.map(|v| v / FULL_SCALE));
        if let Some(r) = raw {
            self.peak = r.iter().fold(self.peak, |p, v| p.max(v.abs()));
        }
        (raw, buttons)
    }
}
