//! The material library: the built-in materials (`sf_core::materials`) and the person's own, kept
//! in `materials.json` in the settings folder. A material has what it *is* (density, stiffness,
//! strength, thermal data) and how it *looks* (colour, roughness, metal, and a procedural
//! pattern such as brushed, wood grain or checker, drawn in code: no image files).
//!
//! Values of the built-in materials are the typical round textbook values of the library; a
//! material of the person's own says what the person says. Nothing here is a certified figure.
//!
//! A part keeps only the material's name and density; the look is read from the library by name
//! (`look_of`) when the part is drawn, so changing a user material changes every part made of it.

use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sf_core::appearances::{DEFAULT_PATTERN_MM, Pattern};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;

use super::state::rebuilt;

const MODULE: &str = "material";

/// The biggest density a material may have, kg/m3 (osmium, 22 590, is the densest element).
pub const MAX_DENSITY_KG_M3: f64 = 25000.0;

/// A material the person made. Strengths in MPa, moduli in GPa, density in kg/m3.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UserMaterial {
    pub name: String,
    #[serde(default)]
    pub category: String,
    /// kg per cubic metre (steel is about 7850).
    pub density_kg_m3: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub youngs_modulus_gpa: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poisson_ratio: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub yield_strength_mpa: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tensile_strength_mpa: Option<f64>,
    /// Linear expansion, 1e-6 per kelvin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thermal_expansion: Option<f64>,
    /// W/(m K).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thermal_conductivity: Option<f64>,
    /// J/(kg K).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub specific_heat: Option<f64>,
    /// `#rrggbb`.
    #[serde(default = "default_colour")]
    pub colour: String,
    /// 0 is a mirror, 1 dead matte.
    #[serde(default = "default_roughness")]
    pub roughness: f64,
    #[serde(default)]
    pub metallic: bool,
    /// `none`, `brushed`, `wood_grain`, `checker` or `noise`.
    #[serde(default = "default_pattern")]
    pub pattern: String,
    /// One repeat of the pattern, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern_scale_mm: Option<f64>,
    #[serde(default)]
    pub notes: String,
}

fn default_colour() -> String {
    "#9aa7b6".to_owned()
}
fn default_roughness() -> f64 {
    0.45
}
fn default_pattern() -> String {
    "none".to_owned()
}

impl UserMaterial {
    /// Density in g/cm3, the unit a part keeps.
    pub fn density_g_cm3(&self) -> f64 {
        self.density_kg_m3 / 1000.0
    }

    /// Why it cannot be kept, as a sentence.
    pub fn problem(&self) -> Option<String> {
        let finite_pos = |v: f64| v.is_finite() && v > 0.0;
        if self.name.trim().is_empty() {
            return Some("A material needs a name.".to_owned());
        }
        if sf_core::materials::material(self.name.trim()).is_some() {
            return Some(format!(
                "`{}` is a material of the library already; give yours another name.",
                self.name.trim()
            ));
        }
        if !finite_pos(self.density_kg_m3) || self.density_kg_m3 > MAX_DENSITY_KG_M3 {
            return Some(format!(
                "The density must be a number above 0 and at most {MAX_DENSITY_KG_M3} kg/m3."
            ));
        }
        for (what, v) in [
            ("Young's modulus", self.youngs_modulus_gpa),
            ("yield strength", self.yield_strength_mpa),
            ("tensile strength", self.tensile_strength_mpa),
            ("thermal conductivity", self.thermal_conductivity),
            ("specific heat", self.specific_heat),
        ] {
            if let Some(v) = v
                && !finite_pos(v)
            {
                return Some(format!("The {what} must be a number above 0."));
            }
        }
        if let Some(v) = self.poisson_ratio
            && !(v.is_finite() && (0.0..0.5).contains(&v))
        {
            return Some("Poisson's ratio must be from 0 up to (not including) 0.5.".to_owned());
        }
        if let Some(v) = self.thermal_expansion
            && !(v.is_finite() && (-50.0..=500.0).contains(&v))
        {
            return Some(
                "The thermal expansion must be between -50 and 500 (1e-6 per K).".to_owned(),
            );
        }
        if sf_core::materials::plain_colour(&self.colour).is_none() {
            return Some("The colour must be like #9aa7b6.".to_owned());
        }
        if !(0.0..=1.0).contains(&self.roughness) {
            return Some("The roughness must be between 0 and 1.".to_owned());
        }
        if Pattern::from_id(&self.pattern).is_none() {
            return Some(format!(
                "`{}` is not a pattern (none, brushed, wood_grain, checker or noise).",
                self.pattern
            ));
        }
        if let Some(v) = self.pattern_scale_mm
            && !finite_pos(v)
        {
            return Some("The pattern size must be a number above 0 mm.".to_owned());
        }
        None
    }

    fn to_json(&self) -> Value {
        let mut v = serde_json::to_value(self).expect("a material is JSON");
        v["source"] = json!("user");
        v["density_g_per_cm3"] = json!(self.density_g_cm3());
        v
    }
}

/// How a material is drawn: the colour, gloss (1 is a mirror), metal and pattern with its size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub colour: [u8; 3],
    pub gloss: f64,
    pub metallic: f64,
    pub pattern: Option<(Pattern, f64)>,
}

#[derive(Serialize, Deserialize, Default)]
struct LibraryFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    materials: Vec<UserMaterial>,
}

static OVERRIDE: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Keep the person's materials in this file instead of the settings folder, for the rest of the
/// process (a test cannot set an environment variable, and must not touch real settings).
pub fn use_library_file(path: Option<PathBuf>) {
    if let Ok(mut o) = OVERRIDE.lock() {
        *o = path;
    }
}

/// Where the person's own materials are kept.
pub fn library_path() -> PathBuf {
    if let Some(p) = OVERRIDE.lock().ok().and_then(|o| o.clone()) {
        return p;
    }
    if let Some(p) = sf_core::names::env_var_os("MATERIAL_LIBRARY").filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    sf_core::names::config_dir().join("materials.json")
}

/// The person's materials in a file (none when it is not there).
pub fn read_library(path: &Path) -> Result<Vec<UserMaterial>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str::<LibraryFile>(&text)
            .map(|f| f.materials)
            .map_err(|e| {
                format!(
                    "the material library {} cannot be read: {e}",
                    path.display()
                )
            }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(format!(
            "the material library {} cannot be read: {e}",
            path.display()
        )),
    }
}

fn write_library(path: &Path, list: &[UserMaterial]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    }
    let file = LibraryFile {
        version: 1,
        materials: list.to_vec(),
    };
    let text = serde_json::to_string_pretty(&file).expect("materials are JSON");
    // write beside, then move into place: a crash leaves the old file whole
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// The person's own materials (an unreadable file counts as none here; `material.list` says why).
pub fn user_materials() -> Vec<UserMaterial> {
    read_library(&library_path()).unwrap_or_default()
}

/// The pattern the library gives a built-in material: wood grain on wood, brushing on a brushed
/// finish.
fn builtin_pattern(
    material: &sf_core::materials::Material,
    appearance: &str,
) -> Option<(Pattern, f64)> {
    if material.category == "Wood" {
        Some((Pattern::WoodGrain, 40.0))
    } else if appearance.contains("Brushed") {
        Some((Pattern::Brushed, 2.0))
    } else {
        None
    }
}

fn rgb(hex: &str) -> [u8; 3] {
    let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0x9aa7b6);
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// The look of a material by name, the person's first. `None` for a name nobody knows.
pub fn look_of(name: &str) -> Option<Look> {
    if let Some(u) = user_materials().into_iter().find(|u| u.name == name) {
        let pattern = Pattern::from_id(&u.pattern)
            .filter(|p| *p != Pattern::None)
            .map(|p| (p, u.pattern_scale_mm.unwrap_or(DEFAULT_PATTERN_MM)));
        return Some(Look {
            colour: rgb(&u.colour),
            gloss: 1.0 - u.roughness,
            metallic: f64::from(u8::from(u.metallic)),
            pattern,
        });
    }
    let m = sf_core::materials::material(name)?;
    let a = sf_core::materials::appearance(m.appearance)?;
    Some(Look {
        colour: rgb(a.colour),
        gloss: 1.0 - a.roughness,
        metallic: f64::from(u8::from(a.metallic)),
        pattern: builtin_pattern(m, a.name),
    })
}

/// Density in g/cm3 of a material by name, the person's first.
pub fn density_of(name: &str) -> Option<f64> {
    user_materials()
        .into_iter()
        .find(|u| u.name == name)
        .map(|u| u.density_g_cm3())
        .or_else(|| sf_core::materials::material(name).map(|m| m.density))
}

/// Mass in kilograms of `volume_mm3` cubic millimetres of a material of `density_kg_m3`.
/// (1 mm3 is 1e-9 m3.) For the property model: ask for the part's mass with [`part_mass_kg`].
pub fn mass_kg(volume_mm3: f64, density_kg_m3: f64) -> f64 {
    volume_mm3 * 1e-9 * density_kg_m3
}

/// The mass of a whole part in kilograms (all valid bodies) from its volume and its material's
/// density, with the density that was used in kg/m3. `None` when the part has no density.
pub fn part_mass_kg(
    s: &mut Session,
    doc: Option<&str>,
) -> Result<Option<(f64, f64)>, CommandError> {
    let (id, built) = rebuilt(s, doc)?;
    let density = s
        .entry(Some(&id))?
        .1
        .doc
        .model
        .get("density")
        .and_then(Value::as_f64);
    let Some(d) = density.map(|g| g * 1000.0) else {
        return Ok(None);
    };
    let volume: f64 = built
        .bodies
        .iter()
        .filter(|b| b.valid())
        .map(|b| {
            super::state::body_summary(b)["volume"]
                .as_f64()
                .unwrap_or(0.0)
        })
        .sum();
    Ok(Some((mass_kg(volume, d), d)))
}

// ------------------------------------------------------------------ commands

fn library_error(e: String) -> CommandError {
    CommandError::new("material_library", e)
}

fn builtin_json(m: &sf_core::materials::Material) -> Value {
    let a = sf_core::materials::appearance(m.appearance);
    let pattern = builtin_pattern(m, m.appearance);
    json!({
        "name": m.name, "category": m.category, "source": "library",
        "density_kg_m3": m.density * 1000.0, "density_g_per_cm3": m.density,
        "youngs_modulus_gpa": m.youngs_modulus, "poisson_ratio": m.poisson_ratio,
        "yield_strength_mpa": m.yield_strength, "tensile_strength_mpa": m.tensile_strength,
        "thermal_expansion": m.thermal_expansion,
        "appearance": m.appearance,
        "colour": a.map(|a| a.colour), "roughness": a.map(|a| a.roughness),
        "metallic": a.map(|a| a.metallic),
        "pattern": pattern.map_or("none", |p| p.0.id()),
        "pattern_scale_mm": pattern.map(|p| p.1),
        "notes": m.notes,
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Empty {}

fn user_list(_: &mut Session, _: Empty) -> CommandResult {
    let path = library_path();
    let own = read_library(&path).map_err(library_error)?;
    Ok(Output::new(json!({
        "path": path.display().to_string(),
        "materials": own.iter().map(UserMaterial::to_json).collect::<Vec<_>>(),
        "patterns": Pattern::ALL.iter().map(|p| p.id()).collect::<Vec<_>>(),
    })))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NameInput {
    /// A material of the library or one of the person's own.
    name: String,
}

fn get(_: &mut Session, i: NameInput) -> CommandResult {
    let own = read_library(&library_path()).map_err(library_error)?;
    if let Some(u) = own.iter().find(|u| u.name == i.name) {
        return Ok(Output::new(u.to_json()));
    }
    match sf_core::materials::material(&i.name) {
        Some(m) => Ok(Output::new(builtin_json(m))),
        None => Err(CommandError::new(
            "unknown_material",
            format!("`{}` is not a material.", i.name),
        )
        .with_hint("See material.list.")),
    }
}

/// Keep a material of the person's own in the library file (replacing one of the same name):
/// whether it replaced one, the file, and how many there are now. What `material.save` does,
/// and what the Materials window calls.
pub fn save_user(m: UserMaterial) -> Result<(bool, PathBuf, usize), CommandError> {
    let mut m = m;
    m.name = m.name.trim().to_owned();
    m.colour = sf_core::materials::plain_colour(&m.colour).unwrap_or(m.colour);
    if let Some(p) = m.problem() {
        return Err(CommandError::new("invalid_input", p));
    }
    let path = library_path();
    let mut list = read_library(&path).map_err(library_error)?;
    let replaced = if let Some(slot) = list.iter_mut().find(|u| u.name == m.name) {
        *slot = m;
        true
    } else {
        list.push(m);
        false
    };
    write_library(&path, &list).map_err(library_error)?;
    Ok((replaced, path, list.len()))
}

/// Remove a material of the person's own from the library file; how many are left.
pub fn delete_user(name: &str) -> Result<usize, CommandError> {
    let path = library_path();
    let mut list = read_library(&path).map_err(library_error)?;
    let before = list.len();
    list.retain(|u| u.name != name);
    if list.len() == before {
        let hint = if sf_core::materials::material(name).is_some() {
            "A material of the library cannot be deleted; only your own can."
        } else {
            "See material.user_list."
        };
        return Err(CommandError::new(
            "unknown_material",
            format!("`{name}` is not one of your own materials."),
        )
        .with_hint(hint));
    }
    write_library(&path, &list).map_err(library_error)?;
    Ok(list.len())
}

fn save(_: &mut Session, i: UserMaterial) -> CommandResult {
    let name = i.name.trim().to_owned();
    let (replaced, path, count) = save_user(i)?;
    Ok(Output::new(json!({
        "name": name, "replaced": replaced, "path": path.display().to_string(), "count": count,
    })))
}

fn delete(_: &mut Session, i: NameInput) -> CommandResult {
    let count = delete_user(&i.name)?;
    Ok(Output::new(json!({"name": i.name, "count": count})))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MassInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
}

fn mass(s: &mut Session, i: MassInput) -> CommandResult {
    let (id, built) = rebuilt(s, i.doc.as_deref())?;
    let model = &s.entry(Some(&id))?.1.doc.model;
    let name = model
        .get("material")
        .and_then(Value::as_str)
        .unwrap_or("Generic")
        .to_owned();
    let density = model.get("density").and_then(Value::as_f64).unwrap_or(1.0) * 1000.0;
    let bodies: Vec<Value> = built
        .bodies
        .iter()
        .filter(|b| b.valid())
        .map(|b| {
            let v = super::state::body_summary(b)["volume"]
                .as_f64()
                .unwrap_or(0.0);
            json!({"name": b.name, "volume_mm3": v, "mass_kg": mass_kg(v, density)})
        })
        .collect();
    let total: f64 = bodies.iter().filter_map(|b| b["mass_kg"].as_f64()).sum();
    Ok(Output::new(json!({
        "doc": id, "material": name, "density_kg_m3": density,
        "bodies": bodies, "total_mass_kg": total,
    })))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "material.user_list", CommandKind::Read,
        "List the materials the person made themselves (kept in materials.json in the settings folder), with the file's path and the pattern names a material may use. Example: {}.",
        user_list);
    r.add(MODULE, "material.get", CommandKind::Read,
        "One material, from the library or the person's own, with every property: density in kg/m3, Young's modulus, Poisson's ratio, yield and tensile strength, thermal data, colour, roughness, metal and pattern. Example: {\"name\": \"Oak\"}.",
        get);
    r.add(MODULE, "material.save", CommandKind::Write,
        "Keep a material of your own in the library file, replacing one of the same name: name, density_kg_m3, and optionally youngs_modulus_gpa, poisson_ratio, yield_strength_mpa, tensile_strength_mpa, thermal_expansion, thermal_conductivity, specific_heat, colour (#rrggbb), roughness 0 to 1, metallic, pattern (none, brushed, wood_grain, checker, noise) and pattern_scale_mm. Give it to a part with part.set_material. The name of a library material is refused.",
        save);
    r.mark_writes_files("material.save");
    r.add(MODULE, "material.delete", CommandKind::Write,
        "Remove a material of your own from the library file. Parts made of it keep the name and density but are drawn in the default look. The library's own materials cannot be removed. Example: {\"name\": \"My alloy\"}.",
        delete);
    r.mark_writes_files("material.delete");
    r.add(MODULE, "material.mass", CommandKind::Read,
        "The mass of a part in kilograms from its volume and its material's density (kg/m3), per body and in total. Example: {}.",
        mass);
}
