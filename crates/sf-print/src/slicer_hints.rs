//! Slicer-specific extras in the 3MF package, kept apart from the core writer on purpose.
//!
//! The core file ([`crate::threemf`]) already says, by the 3MF Core Specification, which base
//! material (filament slot, with its display colour) each object is in. Slicers do not read
//! that as "print this object with filament N". What one slicer family (the one installed here,
//! checked with its command line and its window; see `docs/PRINT.md`) needs is:
//!
//! * `Application` in the model metadata of the form `BambuStudio-<version>`
//!   ([`PROJECT_APPLICATION`]). With anything else (also "Norse ParaCAD ... compatible") it says "The
//!   3mf file has invalid config, load geometry data only" and drops the filaments. The file
//!   still says who wrote it in `paracad:writer`;
//! * `Metadata/project_settings.config`: a small JSON with the printer, process and filament
//!   presets by name ([`SlicerProfile`], presets the slicer has itself; no settings are copied)
//!   and `filament_colour`, one entry per slot. Without it: the same warning;
//! * `Metadata/model_settings.config`: per object `extruder` = the filament slot, and one
//!   `normal_part` per object.
//!
//! `Metadata/Slic3r_PE_model.config` (per object and volume `extruder`) is written too, for the
//! other slicer family that is said to read it; that is **not** checked (no such slicer here).
//!
//! None of this is part of the 3MF standard. Writer `norse_paracad` (`print.set_options`, or `writer`
//! on `print.export`) leaves all
//! of it out and writes a plain core file.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;

use crate::model::Role;
use crate::threemf::ExtraPart;
use crate::xml::escape;

/// The `Application` the slicer wants before it reads the project settings (the version it was
/// checked with).
pub const PROJECT_APPLICATION: &str = "BambuStudio-02.08.02.61";

/// The version written in the project settings (the same).
pub const PROJECT_VERSION: &str = "02.08.02.61";

/// The presets of the slicer the project names: the slicer's own (system) presets, by name.
/// The default is the set that was checked; another printer needs its own names, as the slicer
/// lists them.
#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SlicerProfile {
    /// The printer model, e.g. "Bambu Lab A1".
    pub printer_model: String,
    /// The printer preset, e.g. "Bambu Lab A1 0.4 nozzle".
    pub printer_preset: String,
    /// The process preset, e.g. "0.20mm Standard @BBL A1".
    pub process_preset: String,
    /// The filament preset every slot starts from, e.g. "Bambu PLA Basic @BBL A1".
    pub filament_preset: String,
}

impl Default for SlicerProfile {
    fn default() -> Self {
        SlicerProfile {
            printer_model: "Bambu Lab A1".to_owned(),
            printer_preset: "Bambu Lab A1 0.4 nozzle".to_owned(),
            process_preset: "0.20mm Standard @BBL A1".to_owned(),
            filament_preset: "Bambu PLA Basic @BBL A1".to_owned(),
        }
    }
}

impl SlicerProfile {
    pub fn validate(&self) -> Result<(), String> {
        for (what, v) in [
            ("printer_model", &self.printer_model),
            ("printer_preset", &self.printer_preset),
            ("process_preset", &self.process_preset),
            ("filament_preset", &self.filament_preset),
        ] {
            if v.trim().is_empty() {
                return Err(format!("`{what}` must not be empty"));
            }
        }
        Ok(())
    }
}

/// What the hints need to know about one object of the file.
#[derive(Debug, Clone, PartialEq)]
pub struct HintObject {
    /// The object's id in the 3MF model.
    pub id: u32,
    pub name: String,
    /// Filament slot, from 1 (the "extruder" of these files).
    pub slot: u32,
    /// A support body is printed as an ordinary part (it is real geometry); the role is not
    /// written in these files, only in Norse ParaCAD's own object metadata.
    pub role: Role,
    pub triangles: usize,
}

/// `Metadata/model_settings.config`.
pub fn model_settings(objects: &[HintObject]) -> String {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<config>\n");
    for o in objects {
        let name = escape(&o.name);
        s.push_str(&format!("  <object id=\"{}\">\n", o.id));
        s.push_str(&format!(
            "    <metadata key=\"name\" value=\"{name}\"/>\n    <metadata key=\"extruder\" value=\"{}\"/>\n",
            o.slot
        ));
        s.push_str(&format!(
            "    <part id=\"{}\" subtype=\"normal_part\">\n      <metadata key=\"name\" value=\"{name}\"/>\n      <metadata key=\"extruder\" value=\"{}\"/>\n    </part>\n",
            o.id, o.slot
        ));
        s.push_str("  </object>\n");
    }
    s.push_str("</config>\n");
    s
}

/// Objects printed as one ([`crate::threemf::Group`]): the group's object id, name and slot, and
/// per part its object id, name and slot.
#[derive(Debug, Clone, PartialEq)]
pub struct HintGroup {
    pub id: u32,
    pub name: String,
    pub slot: u32,
    pub parts: Vec<(u32, String, u32)>,
}

/// `Metadata/model_settings.config` with groups: an object with one `normal_part` per piece,
/// each with its own `extruder` (filament slot).
pub fn model_settings_grouped(objects: &[HintObject], groups: &[HintGroup]) -> String {
    let mut s = model_settings(objects);
    s.truncate(s.len() - "</config>\n".len());
    for g in groups {
        s.push_str(&format!(
            "  <object id=\"{}\">\n    <metadata key=\"name\" value=\"{}\"/>\n    <metadata key=\"extruder\" value=\"{}\"/>\n",
            g.id,
            escape(&g.name),
            g.slot
        ));
        for (id, name, slot) in &g.parts {
            s.push_str(&format!(
                "    <part id=\"{id}\" subtype=\"normal_part\">\n      <metadata key=\"name\" value=\"{}\"/>\n      <metadata key=\"extruder\" value=\"{slot}\"/>\n    </part>\n",
                escape(name)
            ));
        }
        s.push_str("  </object>\n");
    }
    s.push_str("</config>\n");
    s
}

/// `Metadata/project_settings.config`: the presets by name and one colour per slot.
pub fn project_settings(profile: &SlicerProfile, colours: &[String]) -> String {
    let v = json!({
        "from": "project",
        "name": "project_settings",
        "version": PROJECT_VERSION,
        "printer_model": profile.printer_model,
        "printer_settings_id": profile.printer_preset,
        "print_settings_id": profile.process_preset,
        "filament_settings_id": vec![profile.filament_preset.clone(); colours.len()],
        "filament_colour": colours,
    });
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

/// `Metadata/Slic3r_PE_model.config` (not checked against a slicer).
pub fn pe_model(objects: &[HintObject]) -> String {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<config>\n");
    for o in objects {
        s.push_str(&format!(
            "  <object id=\"{}\" instances_count=\"1\">\n    <metadata type=\"object\" key=\"name\" value=\"{}\"/>\n    <metadata type=\"object\" key=\"extruder\" value=\"{}\"/>\n",
            o.id,
            escape(&o.name),
            o.slot
        ));
        s.push_str(&format!(
            "    <volume firstid=\"0\" lastid=\"{}\">\n      <metadata type=\"volume\" key=\"name\" value=\"{}\"/>\n      <metadata type=\"volume\" key=\"extruder\" value=\"{}\"/>\n    </volume>\n  </object>\n",
            o.triangles.saturating_sub(1),
            escape(&o.name),
            o.slot
        ));
    }
    s.push_str("</config>\n");
    s
}

/// The extra parts of the package. `colours`: the display colour of every slot, `#RRGGBB`.
pub fn parts(
    objects: &[HintObject],
    profile: &SlicerProfile,
    colours: &[String],
) -> Vec<ExtraPart> {
    parts_grouped(objects, &[], profile, colours)
}

/// [`parts`] with groups (`objects`: the objects that are not in a group). The groups are left
/// out of `Slic3r_PE_model.config`, which wants one mesh per object.
pub fn parts_grouped(
    objects: &[HintObject],
    groups: &[HintGroup],
    profile: &SlicerProfile,
    colours: &[String],
) -> Vec<ExtraPart> {
    vec![
        ExtraPart {
            path: "Metadata/model_settings.config".to_owned(),
            bytes: model_settings_grouped(objects, groups).into_bytes(),
        },
        ExtraPart {
            path: "Metadata/project_settings.config".to_owned(),
            bytes: project_settings(profile, colours).into_bytes(),
        },
        ExtraPart {
            path: "Metadata/Slic3r_PE_model.config".to_owned(),
            bytes: pe_model(objects).into_bytes(),
        },
    ]
}
