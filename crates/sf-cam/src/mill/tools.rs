//! Cutting tools: the kinds (flat end mill, ball end mill, drill, chamfer mill), their sizes, the
//! holder they sit in, and the cutting data per material that gives the spindle speed and the
//! feed:
//!
//! * spindle speed n = 1000 vc / (pi D) revolutions per minute (vc the cutting speed in m/min, D
//!   the diameter in mm), no faster than the machine turns;
//! * feed F = n z fz mm/min (z flutes, fz the feed per tooth in mm);
//! * plunging feed a third of that.
//!
//! The figures in the starter library are indicative starting values, not a tool maker's table.
//!
//! The library is the starters plus the person's own file (`tools.json` in the settings folder, or
//! the file `NORSE_PARACAD_TOOL_LIBRARY` names); a tool of the same name in the file wins.

use std::f64::consts::PI;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const KINDS: [&str; 4] = ["flat", "ball", "drill", "chamfer"];

/// Cutting data for one material.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cutting {
    pub material: String,
    /// Cutting speed, m/min.
    pub surface_speed: f64,
    /// Feed per tooth, mm.
    pub chip_load: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tool {
    /// The pocket of the tool changer (T1, T2 ...).
    pub number: u32,
    pub name: String,
    /// flat, ball, drill or chamfer.
    pub kind: String,
    pub diameter: f64,
    pub flutes: u32,
    /// How long the cutting part is (mm).
    pub flute_length: f64,
    /// How far the tool stands out of the holder (mm).
    pub stickout: f64,
    pub holder_diameter: f64,
    /// Drill point or chamfer included angle (degrees).
    pub tip_angle: f64,
    pub cutting: Vec<Cutting>,
    /// Set by hand, these win over the cutting data.
    pub rpm: Option<f64>,
    pub feed: Option<f64>,
    pub plunge_feed: Option<f64>,
}

impl Default for Tool {
    fn default() -> Tool {
        Tool {
            number: 1,
            name: String::new(),
            kind: "flat".into(),
            diameter: 6.0,
            flutes: 2,
            flute_length: 20.0,
            stickout: 30.0,
            holder_diameter: 20.0,
            tip_angle: 118.0,
            cutting: default_cutting("flat"),
            rpm: None,
            feed: None,
            plunge_feed: None,
        }
    }
}

/// The spindle speed and feeds a tool runs at in a material.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Speeds {
    pub rpm: f64,
    pub feed: f64,
    pub plunge: f64,
}

fn c(material: &str, surface_speed: f64, chip_load: f64) -> Cutting {
    Cutting {
        material: material.into(),
        surface_speed,
        chip_load,
    }
}

/// Starting values per material for a kind of tool (indicative).
pub fn default_cutting(kind: &str) -> Vec<Cutting> {
    match kind {
        "drill" => vec![
            c("aluminium", 60.0, 0.05),
            c("steel", 20.0, 0.03),
            c("plastic", 50.0, 0.06),
            c("wood", 80.0, 0.1),
        ],
        _ => vec![
            c("aluminium", 150.0, 0.03),
            c("steel", 60.0, 0.02),
            c("plastic", 200.0, 0.05),
            c("wood", 400.0, 0.08),
        ],
    }
}

impl Tool {
    pub fn radius(&self) -> f64 {
        self.diameter * 0.5
    }

    /// What it is called to a person: its name, else what it is.
    pub fn label(&self) -> String {
        if !self.name.is_empty() {
            return self.name.clone();
        }
        let what = match self.kind.as_str() {
            "ball" => "ball end mill",
            "drill" => "drill",
            "chamfer" => "chamfer mill",
            _ => "flat end mill",
        };
        format!("{} mm {what}", crate::format::g3(self.diameter))
    }

    /// The speed and feeds in a material: by hand where given, else from the cutting data.
    pub fn speeds(&self, material: &str, max_rpm: f64) -> Speeds {
        let data = self
            .cutting
            .iter()
            .find(|x| x.material.eq_ignore_ascii_case(material))
            .or(self.cutting.first())
            .cloned()
            .unwrap_or_else(|| c(material, 100.0, 0.02));
        let rpm = self.rpm.unwrap_or_else(|| {
            (1000.0 * data.surface_speed / (PI * self.diameter.max(0.01))).min(max_rpm.max(1.0))
        });
        let feed = self
            .feed
            .unwrap_or_else(|| rpm * f64::from(self.flutes.max(1)) * data.chip_load);
        let plunge = self.plunge_feed.unwrap_or(feed / 3.0);
        Speeds { rpm, feed, plunge }
    }

    /// What is wrong with it, in plain words, or nothing.
    pub fn problem(&self) -> Option<String> {
        if !KINDS.contains(&self.kind.as_str()) {
            return Some(format!(
                "`{}` is not a kind of tool: use flat, ball, drill or chamfer",
                self.kind
            ));
        }
        if !(self.diameter.is_finite() && self.diameter > 0.0) {
            return Some("the diameter must be more than 0 mm".into());
        }
        if self.flutes == 0 {
            return Some("a tool has at least one flute".into());
        }
        for (what, v) in [
            ("flute length", self.flute_length),
            ("stickout", self.stickout),
            ("holder diameter", self.holder_diameter),
        ] {
            if !(v.is_finite() && v >= 0.0) {
                return Some(format!("the {what} must be 0 mm or more"));
            }
        }
        if matches!(self.kind.as_str(), "drill" | "chamfer")
            && !(self.tip_angle > 0.0 && self.tip_angle < 180.0)
        {
            return Some("the tip angle must be between 0 and 180 degrees".into());
        }
        for v in [self.rpm, self.feed, self.plunge_feed]
            .into_iter()
            .flatten()
        {
            if !(v.is_finite() && v > 0.0) {
                return Some("a speed or feed set by hand must be more than 0".into());
            }
        }
        None
    }

    /// How far above the tip the tool's shape is at a distance from its axis (mm): 0 for a flat
    /// end mill, the sphere for a ball, the cone for a drill or a chamfer mill. `None` beyond its
    /// radius.
    pub fn profile(&self, at: f64) -> Option<f64> {
        let r = self.radius();
        if at > r + 1e-12 {
            return None;
        }
        Some(match self.kind.as_str() {
            "ball" => r - (r * r - at * at).max(0.0).sqrt(),
            "drill" | "chamfer" => at / (0.5 * self.tip_angle.to_radians()).tan(),
            _ => 0.0,
        })
    }
}

/// The starter library.
pub fn starters() -> Vec<Tool> {
    let t = |number: u32, name: &str, kind: &str, d: f64, flutes: u32, flute: f64| Tool {
        number,
        name: name.into(),
        kind: kind.into(),
        diameter: d,
        flutes,
        flute_length: flute,
        stickout: flute + 10.0,
        holder_diameter: 20.0,
        tip_angle: if kind == "chamfer" { 90.0 } else { 118.0 },
        cutting: default_cutting(kind),
        ..Tool::default()
    };
    vec![
        t(1, "6 mm flat end mill", "flat", 6.0, 2, 20.0),
        t(2, "3 mm flat end mill", "flat", 3.0, 2, 12.0),
        t(3, "10 mm flat end mill", "flat", 10.0, 3, 25.0),
        t(4, "6 mm ball end mill", "ball", 6.0, 2, 20.0),
        t(5, "5 mm drill", "drill", 5.0, 2, 40.0),
        t(6, "6 mm chamfer mill 90 degrees", "chamfer", 6.0, 2, 6.0),
    ]
}

/// Where the person's own tools are kept.
pub fn library_path() -> PathBuf {
    if let Some(p) = sf_core::names::env_var_os("TOOL_LIBRARY").filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    sf_core::names::config_dir().join("tools.json")
}

#[derive(Serialize, Deserialize, Default)]
struct LibraryFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    tools: Vec<Tool>,
}

/// The person's own tools in a file (none when it is not there).
pub fn read_library(path: &Path) -> Result<Vec<Tool>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str::<LibraryFile>(&text)
            .map(|f| f.tools)
            .map_err(|e| format!("the tool library {} cannot be read: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(format!(
            "the tool library {} cannot be read: {e}",
            path.display()
        )),
    }
}

/// The starters and the person's own tools; a tool of the same name in the file wins.
pub fn library(path: &Path) -> Result<Vec<Tool>, String> {
    let own = read_library(path)?;
    let mut all: Vec<Tool> = starters()
        .into_iter()
        .filter(|s| !own.iter().any(|o| o.name == s.name))
        .collect();
    all.extend(own);
    Ok(all)
}

/// Put a tool in the person's file (replacing one of the same name).
pub fn save_to_library(path: &Path, tool: &Tool) -> Result<usize, String> {
    let mut own = read_library(path)?;
    match own.iter_mut().find(|t| t.name == tool.name) {
        Some(slot) => *slot = tool.clone(),
        None => own.push(tool.clone()),
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("cannot make the folder {}: {e}", dir.display()))?;
    }
    let text = serde_json::to_string_pretty(&LibraryFile {
        version: 1,
        tools: own.clone(),
    })
    .map_err(|e| e.to_string())?;
    let part = path.with_extension("json.part");
    std::fs::write(&part, text).map_err(|e| format!("cannot write {}: {e}", part.display()))?;
    std::fs::rename(&part, path).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(own.len())
}
