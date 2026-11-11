//! What the window remembers between runs: the size of the interface, the theme, the edition, and whether edges are drawn. Kept as a small JSON file in the settings folder; a
//! missing or damaged file means the defaults.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::ribbon::Edition;

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub ui_scale: f32,
    pub dark: bool,
    pub edition: Edition,
    pub show_edges: bool,
    /// Shaded, shaded with wire, or wire only.
    pub wire: sf_viewport::WireMode,
    /// How the navigation cube looks.
    pub cube_style: crate::viewcube::CubeStyle,
    /// Whether the agent panel on the right is open.
    pub agent_panel: bool,
    /// The files opened or saved last, newest first.
    pub recent: Vec<String>,
    /// The keys the person changed.
    pub keys: crate::shortcuts::Keys,
    /// Show the Print tab (F16, a preview: off unless the person turns it on).
    pub show_print: bool,
    /// A right drag on a figure opens the radial quick menu (off: it moves the view).
    pub radial_menu: bool,
    /// Sketch view choices kept between sketches and runs: Snap to Grid (off at first), Show Grid
    /// (on at first) and Free Colour (on at first).
    pub sketch_snap: bool,
    pub sketch_show_grid: bool,
    pub sketch_free_colour: bool,
    /// Which sections of the Settings window are open (Keys is closed at first).
    pub sections: Sections,
}

/// The sections of the Settings window, in the order they are shown: the common things on top,
/// the long list of keys last.
pub const SECTIONS: [&str; 6] = [
    "How it looks",
    "Agent and menus",
    "Preview features",
    "3D mouse",
    "Saving",
    "Keys",
];

/// Which sections of the Settings window are open; kept in the settings file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sections {
    open: [bool; SECTIONS.len()],
    /// The sections of the Print sidebar that are open (printsidebar.rs).
    print_open: [bool; PRINT_SECTIONS.len()],
    /// The tab of the Print sidebar's Settings section that is in front (an index into
    /// [`PRINT_TABS`]).
    print_tab: usize,
}

/// The sections of the Print sidebar, in the order they are shown.
pub const PRINT_SECTIONS: [&str; 6] = [
    "Printer",
    "Filaments",
    "Objects",
    "Settings",
    "Plates",
    "Layers",
];

/// The tabs of the sidebar's Settings section.
pub const PRINT_TABS: [&str; 4] = ["Placement", "Support", "Colour", "Check"];

impl Default for Sections {
    fn default() -> Self {
        Sections {
            open: SECTIONS.map(|s| s != "Keys"),
            // the two that wait for other changes (Plates, Layers) are shut at first
            print_open: PRINT_SECTIONS.map(|s| s != "Plates" && s != "Layers"),
            print_tab: 0,
        }
    }
}

impl Sections {
    fn index(name: &str) -> Option<usize> {
        SECTIONS.iter().position(|s| *s == name)
    }

    /// Whether the section `name` is open (a name that is no section: false).
    pub fn is_open(&self, name: &str) -> bool {
        Self::index(name).is_some_and(|i| self.open[i])
    }

    pub fn set_open(&mut self, name: &str, open: bool) {
        if let Some(i) = Self::index(name) {
            self.open[i] = open;
        }
    }

    /// Whether the Print sidebar's section `name` is open (a name that is no section: false).
    pub fn print_is_open(&self, name: &str) -> bool {
        PRINT_SECTIONS
            .iter()
            .position(|s| *s == name)
            .is_some_and(|i| self.print_open[i])
    }

    pub fn print_set_open(&mut self, name: &str, open: bool) {
        if let Some(i) = PRINT_SECTIONS.iter().position(|s| *s == name) {
            self.print_open[i] = open;
        }
    }

    /// The name of the Settings tab in front.
    pub fn print_tab(&self) -> &'static str {
        PRINT_TABS[self.print_tab.min(PRINT_TABS.len() - 1)]
    }

    pub fn print_set_tab(&mut self, name: &str) {
        if let Some(i) = PRINT_TABS.iter().position(|s| *s == name) {
            self.print_tab = i;
        }
    }

    /// The Print sidebar's state as the settings file keeps it.
    pub fn print_to_json(&self) -> Value {
        json!({
            "sections": Value::Object(
                PRINT_SECTIONS
                    .iter()
                    .zip(self.print_open)
                    .map(|(s, o)| ((*s).to_owned(), Value::Bool(o)))
                    .collect(),
            ),
            "tab": self.print_tab(),
        })
    }

    /// What the data says about the Print sidebar; unknown names and wrong kinds are left out.
    pub fn print_load_from(&mut self, v: &Value) {
        if let Some(map) = v.get("sections").and_then(Value::as_object) {
            for (k, x) in map {
                if let Some(b) = x.as_bool() {
                    self.print_set_open(k, b);
                }
            }
        }
        if let Some(t) = v.get("tab").and_then(Value::as_str) {
            self.print_set_tab(t);
        }
    }

    pub fn to_json(&self) -> Value {
        Value::Object(
            SECTIONS
                .iter()
                .zip(self.open)
                .map(|(s, o)| ((*s).to_owned(), Value::Bool(o)))
                .collect(),
        )
    }

    /// What the data says; unknown names and values that are no yes/no are left out.
    pub fn load_from(&mut self, v: &Value) {
        if let Some(map) = v.as_object() {
            for (k, x) in map {
                if let Some(b) = x.as_bool() {
                    self.set_open(k, b);
                }
            }
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            ui_scale: 1.0,
            dark: true,
            edition: Edition::Full,
            show_edges: true,
            wire: sf_viewport::WireMode::default(),
            cube_style: crate::viewcube::CubeStyle::default(),
            agent_panel: true,
            recent: Vec::new(),
            keys: crate::shortcuts::Keys::default(),
            show_print: false,
            radial_menu: true,
            sketch_snap: false,
            sketch_show_grid: true,
            sketch_free_colour: true,
            sections: Sections::default(),
        }
    }
}

/// Where the settings file is: `gui.json` in the settings folder.
pub fn default_path() -> PathBuf {
    sf_spacemouse::config::config_dir().join("gui.json")
}

impl Settings {
    pub fn to_json(&self) -> Value {
        json!({
            "ui_scale": self.ui_scale,
            "dark": self.dark,
            "edition": if self.edition == Edition::Basic { "basic" } else { "full" },
            "show_edges": self.show_edges,
            "wire_mode": self.wire.key(),
            "cube_style": self.cube_style.key(),
            "agent_panel": self.agent_panel,
            "recent": self.recent,
            "shortcuts": self.keys.to_json(),
            "show_print": self.show_print,
            "radial_menu": self.radial_menu,
            "sketch_snap": self.sketch_snap,
            "sketch_show_grid": self.sketch_show_grid,
            "sketch_free_colour": self.sketch_free_colour,
            "settings_sections": self.sections.to_json(),
            "print_sidebar": self.sections.print_to_json(),
        })
    }

    /// What the data says; what is missing or of the wrong kind stays as it is here. The size of
    /// the interface is kept between 100 % and 200 %.
    pub fn load_from(&mut self, v: &Value) {
        if let Some(x) = v.get("ui_scale").and_then(Value::as_f64) {
            self.ui_scale = (x as f32).clamp(1.0, 2.0);
        }
        if let Some(x) = v.get("dark").and_then(Value::as_bool) {
            self.dark = x;
        }
        match v.get("edition").and_then(Value::as_str) {
            Some("basic") => self.edition = Edition::Basic,
            Some("full") => self.edition = Edition::Full,
            _ => {}
        }
        if let Some(x) = v.get("show_edges").and_then(Value::as_bool) {
            self.show_edges = x;
        }
        if let Some(x) = v
            .get("wire_mode")
            .and_then(Value::as_str)
            .and_then(sf_viewport::WireMode::from_key)
        {
            self.wire = x;
        }
        if let Some(x) = v
            .get("cube_style")
            .and_then(Value::as_str)
            .and_then(crate::viewcube::CubeStyle::from_key)
        {
            self.cube_style = x;
        }
        if let Some(x) = v.get("agent_panel").and_then(Value::as_bool) {
            self.agent_panel = x;
        }
        if let Some(x) = v.get("show_print").and_then(Value::as_bool) {
            self.show_print = x;
        }
        if let Some(x) = v.get("radial_menu").and_then(Value::as_bool) {
            self.radial_menu = x;
        }
        if let Some(x) = v.get("sketch_snap").and_then(Value::as_bool) {
            self.sketch_snap = x;
        }
        if let Some(x) = v.get("sketch_show_grid").and_then(Value::as_bool) {
            self.sketch_show_grid = x;
        }
        if let Some(x) = v.get("sketch_free_colour").and_then(Value::as_bool) {
            self.sketch_free_colour = x;
        }
        if let Some(x) = v.get("settings_sections") {
            self.sections.load_from(x);
        }
        if let Some(x) = v.get("print_sidebar") {
            self.sections.print_load_from(x);
        }
        if let Some(k) = v.get("shortcuts") {
            self.keys.load_from(k);
        }
        if let Some(list) = v.get("recent").and_then(Value::as_array) {
            self.recent = list
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .take(10)
                .collect();
        }
    }

    pub fn load(path: &Path) -> Settings {
        let mut s = Settings::default();
        if let Ok(text) = std::fs::read_to_string(path)
            && let Ok(v) = serde_json::from_str::<Value>(&text)
        {
            s.load_from(&v);
        }
        s
    }

    pub fn save(&self, path: &Path) -> bool {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = path.with_extension("json.tmp");
        serde_json::to_string_pretty(&self.to_json())
            .ok()
            .is_some_and(|t| std::fs::write(&tmp, t).is_ok() && std::fs::rename(&tmp, path).is_ok())
    }
}
