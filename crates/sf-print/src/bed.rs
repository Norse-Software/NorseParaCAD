//! Bed profiles (F20): a printer's bed as a name, a size (width along X, depth along Y, height
//! along Z), a shape and the edge that faces the person at the printer. They are kept with the
//! person's settings (`print-beds.json` next to `gui.json`), not in the document: the list of
//! the beds used last (at most [`MAX_LAST_USED`], the newest first) and the profiles the person
//! saved under a name. A short built-in list of common printers is always offered; the figures
//! in it are approximate for the makers other than the first, see docs/PRINT.md.
//!
//! Commands: `print.bed_list`, `print.bed_save`, `print.bed_delete`, `print.bed_use` (the last
//! one sets the plate of the document, as `print.set_plate` does, with the shape and the front).

use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;

use crate::model::{BedShape, FrontEdge, Plate};
use crate::store::{self, invalid};

/// How many beds the last-used list keeps.
pub const MAX_LAST_USED: usize = 8;

/// The longest name of a saved profile.
pub const MAX_NAME: usize = 60;

/// The name the drop-down uses for a bed typed in by hand. Not a profile; it cannot be saved
/// under this name.
pub const CUSTOM: &str = "Custom";

/// The file of the beds, next to `gui.json`.
pub const FILE: &str = "print-beds.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub width: f64,
    pub depth: f64,
    pub height: f64,
    #[serde(default)]
    pub shape: BedShape,
    #[serde(default)]
    pub front: FrontEdge,
}

impl Profile {
    pub fn plate(&self) -> Plate {
        Plate {
            width: self.width,
            depth: self.depth,
            height: self.height,
            shape: self.shape,
            front: self.front,
        }
    }

    pub fn json(&self) -> Value {
        json!({
            "name": self.name, "width": self.width, "depth": self.depth, "height": self.height,
            "shape": self.shape.as_str(), "front": self.front.as_str(),
        })
    }

    /// The same bed (size, shape and front), whatever it is called.
    fn same_bed(&self, o: &Profile) -> bool {
        self.width == o.width
            && self.depth == o.depth
            && self.height == o.height
            && self.shape == o.shape
            && self.front == o.front
    }
}

const fn rect(name: &'static str, w: f64, d: f64, h: f64) -> (&'static str, f64, f64, f64) {
    (name, w, d, h)
}

/// The built-in starter list: name, width, depth, height (mm), all rectangular, front south.
/// The Bambu Lab figures are the printable areas of the slicer's own printer profiles (0.4 mm
/// nozzle); the others are approximate (check against the maker's figures).
pub const STARTERS: [(&str, f64, f64, f64); 13] = [
    rect("Bambu Lab A1", 256.0, 256.0, 256.0),
    rect("Bambu Lab A1 mini", 180.0, 180.0, 180.0),
    rect("Bambu Lab A2L", 330.0, 320.0, 325.0),
    rect("Bambu Lab P1S", 256.0, 256.0, 250.0),
    rect("Bambu Lab X1 Carbon", 256.0, 256.0, 250.0),
    rect("Bambu Lab P2S", 256.0, 256.0, 256.0),
    rect("Bambu Lab X2D", 256.0, 256.0, 261.0),
    rect("Bambu Lab H2D", 350.0, 320.0, 325.0),
    rect("Bambu Lab H2S", 340.0, 320.0, 340.0),
    rect("Bambu Lab H2C", 330.0, 320.0, 325.0),
    rect("Prusa MK4", 250.0, 210.0, 220.0),
    rect("Prusa MINI", 180.0, 180.0, 180.0),
    rect("Creality Ender-3", 220.0, 220.0, 250.0),
];

/// The starter profiles.
pub fn starters() -> Vec<Profile> {
    STARTERS
        .iter()
        .map(|&(name, width, depth, height)| Profile {
            name: name.to_owned(),
            width,
            depth,
            height,
            shape: BedShape::Rectangle,
            front: FrontEdge::South,
        })
        .collect()
}

/// What the file holds.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Beds {
    /// The beds used last, the newest first (at most [`MAX_LAST_USED`]).
    #[serde(default)]
    pub last_used: Vec<Profile>,
    /// The profiles the person saved, in the order they were first saved.
    #[serde(default)]
    pub saved: Vec<Profile>,
}

/// Held while a command reads, changes and writes the file: commands may be given at the same
/// time (the window starts each on its own thread), and one must not lose the other's change.
static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn locked() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

static FILE_OVERRIDE: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Use this file instead of the one in the settings folder (for tests that run the commands in
/// this process; give `None` to go back). A program started with `SF_CONFIG_DIR` set needs no
/// call.
pub fn set_file(path: Option<PathBuf>) {
    if let Ok(mut f) = FILE_OVERRIDE.lock() {
        *f = path;
    }
}

/// Where the file is: [`FILE`] in the settings folder.
pub fn file() -> PathBuf {
    if let Ok(f) = FILE_OVERRIDE.lock()
        && let Some(p) = f.as_ref()
    {
        return p.clone();
    }
    sf_spacemouse::config::config_dir().join(FILE)
}

fn bad_file(path: &Path, why: impl std::fmt::Display) -> CommandError {
    CommandError::new(
        "bad_bed_file",
        format!(
            "The bed profiles in {} cannot be used: {why}",
            path.display()
        ),
    )
    .with_hint("Fix or delete the file; it only holds the saved beds and the last used.")
}

impl Beds {
    /// Read the file; a file that is not there is an empty list.
    pub fn load(path: &Path) -> Result<Beds, CommandError> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let mut b: Beds = serde_json::from_str(&text).map_err(|e| bad_file(path, e))?;
                b.last_used.truncate(MAX_LAST_USED);
                for p in b.last_used.iter().chain(&b.saved) {
                    check_numbers(p.width, p.depth, p.height)
                        .map_err(|e| bad_file(path, &e.message))?;
                }
                Ok(b)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Beds::default()),
            Err(e) => Err(bad_file(path, e)),
        }
    }

    /// Write the file (through a temporary file, so a crash leaves the old one).
    pub fn store(&self, path: &Path) -> Result<(), CommandError> {
        let text = serde_json::to_string_pretty(self).map_err(|e| bad_file(path, e))?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| bad_file(path, e))?;
        }
        let tmp = path.with_extension("json.part");
        std::fs::write(&tmp, text).map_err(|e| bad_file(path, e))?;
        std::fs::rename(&tmp, path).map_err(|e| bad_file(path, e))
    }

    /// A profile by name: the saved ones first, then the starters.
    pub fn find(&self, name: &str) -> Option<Profile> {
        self.saved
            .iter()
            .find(|p| p.name == name)
            .cloned()
            .or_else(|| starters().into_iter().find(|p| p.name == name))
    }

    /// Put a bed first in the last-used list (the same bed is not listed twice).
    pub fn note_used(&mut self, p: &Profile) {
        self.last_used
            .retain(|o| !(o.same_bed(p) && o.name == p.name));
        self.last_used.insert(0, p.clone());
        self.last_used.truncate(MAX_LAST_USED);
    }

    /// Save a profile under its name (an older one of that name is replaced in place).
    pub fn save(&mut self, p: Profile) -> Result<(), CommandError> {
        check_name(&p.name)?;
        check_numbers(p.width, p.depth, p.height)?;
        if starters().iter().any(|s| s.name == p.name) {
            return Err(invalid(format!(
                "`{}` is one of the built-in starter beds; save the profile under another name.",
                p.name
            )));
        }
        match self.saved.iter_mut().find(|o| o.name == p.name) {
            Some(o) => *o = p,
            None => self.saved.push(p),
        }
        Ok(())
    }

    /// Delete a saved profile.
    pub fn delete(&mut self, name: &str) -> Result<(), CommandError> {
        if starters().iter().any(|s| s.name == name) {
            return Err(invalid(format!(
                "`{name}` is a built-in starter bed and cannot be deleted."
            )));
        }
        let before = self.saved.len();
        self.saved.retain(|p| p.name != name);
        if self.saved.len() == before {
            return Err(CommandError::new(
                "unknown_bed",
                format!("There is no saved bed called `{name}`."),
            )
            .with_hint(format!(
                "Saved: {}.",
                self.saved
                    .iter()
                    .map(|p| p.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        }
        Ok(())
    }

    pub fn json(&self, path: &Path) -> Value {
        json!({
            "last_used": self.last_used.iter().map(Profile::json).collect::<Vec<_>>(),
            "saved": self.saved.iter().map(Profile::json).collect::<Vec<_>>(),
            "starters": starters().iter().map(Profile::json).collect::<Vec<_>>(),
            "max_last_used": MAX_LAST_USED,
            "file": path.display().to_string(),
        })
    }
}

fn check_name(name: &str) -> Result<(), CommandError> {
    let n = name.trim();
    if n.is_empty() || n != name || name.chars().count() > MAX_NAME {
        return Err(invalid(format!(
            "A bed name is 1 to {MAX_NAME} characters with no space at either end."
        )));
    }
    if name.eq_ignore_ascii_case(CUSTOM) {
        return Err(invalid(format!(
            "`{CUSTOM}` is what a bed typed in by hand is called; save it under a name of its own."
        )));
    }
    Ok(())
}

/// A size must be above 0 and at most 10000 mm.
pub fn check_numbers(width: f64, depth: f64, height: f64) -> Result<(), CommandError> {
    for (what, v) in [("width", width), ("depth", depth), ("height", height)] {
        if !(v.is_finite() && v > 0.0 && v <= 10_000.0) {
            return Err(invalid(format!(
                "`{what}` must be above 0 and at most 10000 mm, not {v}."
            )));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------- the commands

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EmptyInput {
    /// Ignored: the beds are the user's settings, not part of a document (the Print window
    /// sends its document with every command).
    #[allow(dead_code)]
    doc: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveInput {
    /// Ignored, see print.bed_list.
    #[allow(dead_code)]
    doc: Option<String>,
    /// The name to save the bed under (1 to 60 characters; not a starter's name, not `Custom`).
    name: String,
    /// Along X, mm.
    width: f64,
    /// Along Y, mm.
    depth: f64,
    /// The tallest print, along Z, mm.
    height: f64,
    /// `rectangle` (default) or `round` (a disc as wide as the narrower side).
    shape: Option<BedShape>,
    /// The edge facing the person at the printer: `south` (default, the edge at y = 0),
    /// `north`, `east` or `west`.
    front: Option<FrontEdge>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteInput {
    /// Ignored, see print.bed_list.
    #[allow(dead_code)]
    doc: Option<String>,
    /// The saved bed to delete.
    name: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UseInput {
    doc: Option<String>,
    /// A saved or starter bed by name. Or leave it out and give the size below.
    name: Option<String>,
    width: Option<f64>,
    depth: Option<f64>,
    height: Option<f64>,
    shape: Option<BedShape>,
    front: Option<FrontEdge>,
}

fn list(_s: &mut Session, _i: EmptyInput) -> CommandResult {
    let _held = locked();
    let path = file();
    let beds = Beds::load(&path)?;
    Ok(Output::new(beds.json(&path)))
}

fn save(_s: &mut Session, i: SaveInput) -> CommandResult {
    let _held = locked();
    let path = file();
    let mut beds = Beds::load(&path)?;
    let p = Profile {
        name: i.name,
        width: i.width,
        depth: i.depth,
        height: i.height,
        shape: i.shape.unwrap_or_default(),
        front: i.front.unwrap_or_default(),
    };
    beds.save(p)?;
    beds.store(&path)?;
    Ok(Output::new(beds.json(&path)))
}

fn delete(_s: &mut Session, i: DeleteInput) -> CommandResult {
    let _held = locked();
    let path = file();
    let mut beds = Beds::load(&path)?;
    beds.delete(&i.name)?;
    beds.store(&path)?;
    Ok(Output::new(beds.json(&path)))
}

fn use_bed(s: &mut Session, i: UseInput) -> CommandResult {
    let _held = locked();
    let path = file();
    let mut beds = Beds::load(&path)?;
    let p = match &i.name {
        Some(n) if i.width.is_none() && i.depth.is_none() && i.height.is_none() => {
            let mut p = beds.find(n).ok_or_else(|| {
                CommandError::new("unknown_bed", format!("There is no bed called `{n}`."))
                    .with_hint("print.bed_list shows the saved beds and the starters.")
            })?;
            // a front or shape said besides the name wins
            if let Some(f) = i.front {
                p.front = f;
            }
            if let Some(sh) = i.shape {
                p.shape = sh;
            }
            p
        }
        _ => {
            let (Some(w), Some(d), Some(h)) = (i.width, i.depth, i.height) else {
                return Err(invalid(
                    "Say a bed `name`, or all of `width`, `depth` and `height` (mm).",
                ));
            };
            Profile {
                name: i.name.clone().unwrap_or_else(|| CUSTOM.to_owned()),
                width: w,
                depth: d,
                height: h,
                shape: i.shape.unwrap_or_default(),
                front: i.front.unwrap_or_default(),
            }
        }
    };
    check_numbers(p.width, p.depth, p.height)?;
    let (id, ()) = store::edit(s, i.doc.as_deref(), |r| {
        r.plate = p.plate();
        Ok(())
    })?;
    // the bed is in the document now; the list is a convenience and may fail without undoing it
    beds.note_used(&p);
    let mut out = crate::commands::answer(s, Some(&id))?;
    if let Err(e) = beds.store(&path) {
        out.warnings
            .push(format!("The last-used list was not saved: {}", e.message));
    }
    out.value["bed"] = p.json();
    Ok(out)
}

pub fn register(r: &mut CommandRegistry) {
    r.add(
        "print",
        "print.bed_list",
        CommandKind::Read,
        "The bed profiles: `last_used` (the beds used last, newest first, at most 8), `saved` (the profiles saved under a name) and `starters` (built-in common printers, approximate figures). Kept with the user settings (print-beds.json), not in the document. Example: {}.",
        list,
    );
    r.add(
        "print",
        "print.bed_save",
        CommandKind::Session,
        "Save a bed under a name in the user settings (an older one of that name is replaced): `name`, `width` (X), `depth` (Y), `height` (Z) in mm, `shape` (`rectangle` or `round`), `front` (`south`, `north`, `east`, `west`: the edge facing the person at the printer). A starter's name and `Custom` cannot be used. Example: {\"name\": \"Workshop printer\", \"width\": 300, \"depth\": 300, \"height\": 400}.",
        save,
    );
    r.mark_writes_files("print.bed_save");
    r.add(
        "print",
        "print.bed_delete",
        CommandKind::Session,
        "Delete a saved bed profile from the user settings (the starters stay). Example: {\"name\": \"Workshop printer\"}.",
        delete,
    );
    r.mark_writes_files("print.bed_delete");
    r.add(
        "print",
        "print.bed_use",
        CommandKind::Write,
        "Use a bed for the print plate of the part: by `name` (a saved or starter bed) or by `width`, `depth`, `height` (and `shape`, `front`). Sets the plate as print.set_plate does, with the shape and the front edge, and puts the bed first in the last-used list. Bodies outside a round bed are reported by print.check. Example: {\"name\": \"Bambu Lab A1 mini\"}.",
        use_bed,
    );
}
