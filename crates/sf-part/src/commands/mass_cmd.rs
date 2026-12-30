//! `part.mass_properties`: mass, centre of mass, inertia and radii of gyration of a part, and the
//! report that the assembly's command shares (numbers in g and mm, and the same as a person reads
//! them in the document's units, with a plain text to copy).

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_core::units::{LengthUnit, UnitSystem};
use sf_kernel::massprops::{MassProps, Tensor};

use super::state::rebuilt;

const MODULE: &str = "part";

/// The density a body without a material is weighed at, g/cm3.
pub const STAND_IN_DENSITY: f64 = 1.0;

/// One thing that was weighed: a body of a part, or a part of an assembly.
pub struct MassItem {
    pub name: String,
    /// The material's name, when it has one.
    pub material: Option<String>,
    /// g/cm3, and whether it is the item's own (false: the stand-in).
    pub density: f64,
    pub own_density: bool,
    pub props: MassProps,
}

/// What a report is made of.
pub struct MassInput<'a> {
    pub doc: &'a str,
    pub name: &'a str,
    /// The document's `units` text.
    pub units: &'a str,
    pub items: Vec<MassItem>,
    /// Surface area, mm2.
    pub area: f64,
}

/// Whether a file says what it is made of. A new part starts as `Generic` at 1 g/cm3, which is
/// a stand-in and no material: its mass is not that of anything.
pub fn has_material(model: &Map<String, Value>) -> bool {
    let Some(density) = model.get("density").and_then(Value::as_f64) else {
        return false;
    };
    let named = model
        .get("material")
        .and_then(Value::as_str)
        .is_some_and(|m| !m.is_empty() && m != "Generic");
    named || (density - STAND_IN_DENSITY).abs() > 1e-12
}

/// A number with six significant digits, without trailing zeros.
fn sig(x: f64) -> String {
    if x == 0.0 || !x.is_finite() {
        return "0".into();
    }
    let exponent = x.abs().log10().floor() as i32;
    if !(-6..12).contains(&exponent) {
        return format!("{x:.5e}");
    }
    let decimals = usize::try_from(5 - exponent).unwrap_or(0);
    let s = format!("{x:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    }
}

/// The mass unit that goes with a length unit: its name and how many grams one of it is.
fn mass_unit(length: LengthUnit) -> (&'static str, f64) {
    match length {
        LengthUnit::Mm | LengthUnit::Cm => ("g", 1.0),
        LengthUnit::M => ("kg", 1000.0),
        LengthUnit::Inch | LengthUnit::Foot => ("lb", 453.592_37),
    }
}

/// Zero for the noise of the arithmetic.
fn clean(x: f64, size: f64) -> f64 {
    if x.abs() <= size * 1e-9 { 0.0 } else { x }
}

fn tensor_json(t: &Tensor, size: f64) -> Value {
    let [xy, xz, yz] = MassProps::products(t).map(|v| clean(v, size));
    json!({"xx": t[0][0], "yy": t[1][1], "zz": t[2][2], "xy": xy, "xz": xz, "yz": yz})
}

/// The answer of a mass properties command.
pub fn mass_report(input: MassInput<'_>) -> Result<Output, CommandError> {
    let all: Vec<MassProps> = input.items.iter().map(|i| i.props).collect();
    let total = MassProps::combine(&all);
    if total.volume <= 0.0 {
        return Err(
            CommandError::new("nothing_to_measure", "There is no solid to weigh.").with_hint(
                "Mass properties are those of solid bodies: faces and surfaces have no mass.",
            ),
        );
    }
    if total.mass <= 0.0 {
        return Err(CommandError::new(
            "nothing_to_measure",
            "Everything here has a density of 0, so there is no mass to work with.",
        )
        .with_hint("Give the part a material with part.set_material."));
    }
    let system = UnitSystem::of(input.units);
    let length = system.length;
    let (unit, per) = mass_unit(length);
    let mm = length.mm_per();
    let symbol = length.symbol();
    let origin = total.inertia_about([0.0; 3]);
    let size = (0..3).fold(0.0_f64, |m, i| m.max(origin[i][i].abs()));
    let span = (size / total.mass).sqrt();
    let centre = total.centre.map(|v| clean(v, span));
    let principal = total.principal();
    let radii = |m: [f64; 3]| m.map(|x| total.radius(x));
    let at_centre = radii([0, 1, 2].map(|i| total.inertia[i][i]));
    let at_origin = radii([0, 1, 2].map(|i| origin[i][i]));
    let along = radii(principal.moments);
    let density = total.mass / total.volume * 1000.0;

    let missing: Vec<&str> = input
        .items
        .iter()
        .filter(|i| !i.own_density)
        .map(|i| i.name.as_str())
        .collect();
    let mut materials: Vec<String> = input
        .items
        .iter()
        .map(|i| match (&i.material, i.own_density) {
            (Some(m), true) => m.clone(),
            (None, true) => "unnamed".into(),
            (_, false) => "none".into(),
        })
        .collect();
    materials.sort();
    materials.dedup();
    let material = materials.join(", ");
    // the density in the unit that goes with the lengths
    let density_shown = match length {
        LengthUnit::Inch | LengthUnit::Foot => format!("{} lb/in³", sig(density * 0.036_127_292)),
        _ => format!("{} g/cm³", sig(density)),
    };

    let mass_text = |g: f64| format!("{} {unit}", sig(g / per));
    let inertia_text = |v: f64| sig(clean(v, size) / (per * mm * mm));
    let len = |v: f64| sig(v / mm);
    let triple = |v: [f64; 3], f: &dyn Fn(f64) -> String| {
        format!("X {}   Y {}   Z {}", f(v[0]), f(v[1]), f(v[2]))
    };
    let tensor_rows = |title: &str, t: &Tensor| {
        let p = MassProps::products(t);
        vec![
            json!([
                format!("{title}, moments ({unit}·{symbol}²)"),
                format!(
                    "Ixx {}   Iyy {}   Izz {}",
                    inertia_text(t[0][0]),
                    inertia_text(t[1][1]),
                    inertia_text(t[2][2])
                )
            ]),
            json!([
                format!("{title}, products ({unit}·{symbol}²)"),
                format!(
                    "Ixy {}   Ixz {}   Iyz {}",
                    inertia_text(p[0]),
                    inertia_text(p[1]),
                    inertia_text(p[2])
                )
            ]),
        ]
    };
    let mut rows = vec![
        json!(["Material", material]),
        json!([
            "Density",
            if missing.is_empty() {
                density_shown
            } else {
                format!("{density_shown} (not all from a material)")
            }
        ]),
        json!(["Mass", mass_text(total.mass)]),
        json!(["Volume", system.volume(total.volume, 3)]),
        json!(["Area", system.area(input.area)]),
        json!([
            format!("Centre of mass ({symbol})"),
            triple(centre, &|v| len(v))
        ]),
    ];
    rows.extend(tensor_rows("About the centre of mass", &total.inertia));
    rows.extend(tensor_rows("About the origin", &origin));
    for (n, (m, a)) in principal.moments.iter().zip(principal.axes).enumerate() {
        rows.push(json!([
            format!("Principal moment {} ({unit}·{symbol}²)", n + 1),
            format!(
                "{}   along ({}, {}, {})",
                inertia_text(*m),
                sig(a[0]),
                sig(a[1]),
                sig(a[2])
            )
        ]));
    }
    rows.push(json!([
        format!("Radius of gyration about the centre ({symbol})"),
        triple(at_centre, &|v| len(v))
    ]));
    rows.push(json!([
        format!("Radius of gyration about the origin ({symbol})"),
        triple(at_origin, &|v| len(v))
    ]));
    rows.push(json!([
        format!("Principal radii of gyration ({symbol})"),
        format!("{}   {}   {}", len(along[0]), len(along[1]), len(along[2]))
    ]));

    let mut warnings = Vec::new();
    if !missing.is_empty() {
        let who = if missing.len() > 5 {
            format!("{} and {} more", missing[..5].join(", "), missing.len() - 5)
        } else {
            missing.join(", ")
        };
        warnings.push(format!(
            "No material of its own: {who}. Weighed at {STAND_IN_DENSITY} g/cm³, which is not steel (7.85). Set a material to get the real mass."
        ));
    }

    let mut text = format!("Mass properties of {}\n", input.name);
    for r in &rows {
        text.push_str(&format!(
            "{}: {}\n",
            r[0].as_str().unwrap_or_default(),
            r[1].as_str().unwrap_or_default()
        ));
    }
    for w in &warnings {
        text.push_str(&format!("Note: {w}\n"));
    }

    let parts: Vec<Value> = input
        .items
        .iter()
        .map(|i| {
            json!({
                "name": i.name, "material": i.material, "density_g_cm3": i.density,
                "own_density": i.own_density, "mass_g": i.props.mass,
                "volume_mm3": i.props.volume, "centre_of_mass": i.props.centre,
            })
        })
        .collect();
    let mut out = Output::new(json!({
        "doc": input.doc, "name": input.name, "units": input.units, "material": material,
        "all_materials_set": missing.is_empty(), "density_g_cm3": density,
        "mass_g": total.mass, "volume_mm3": total.volume, "area_mm2": input.area,
        "centre_of_mass": centre,
        "inertia_at_centre": tensor_json(&total.inertia, size),
        "inertia_at_origin": tensor_json(&origin, size),
        "principal": {"moments": principal.moments, "axes": principal.axes},
        "radius_of_gyration": {"centre": at_centre, "origin": at_origin, "principal": along},
        "parts": parts,
        "display": {"mass_unit": unit, "length_unit": length.key(), "rows": rows},
        "text": text,
    }));
    for w in warnings {
        out = out.with_warning(w);
    }
    Ok(out)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PartMassInput {
    /// The part. The active document when left out.
    doc: Option<String>,
    /// Only these bodies, by name. All the solid bodies when left out.
    bodies: Option<Vec<String>>,
}

/// A part with reference meshes and no solid has no mass; what is known of the meshes is said.
fn only_meshes(meshes: &[crate::meshref::MeshBody], units: &str) -> CommandError {
    let system = UnitSystem::of(units);
    let said: Vec<String> = meshes
        .iter()
        .map(|m| {
            let v = m.summary();
            let name = &m.name;
            match (v["volume"].as_f64(), v["area"].as_f64()) {
                (Some(volume), Some(area)) => format!(
                    "{name} (reference mesh): volume {}, area {}",
                    system.volume(volume, 1),
                    system.area(area)
                ),
                (None, Some(area)) => format!(
                    "{name} (reference mesh): area {}, no volume: it is not closed",
                    system.area(area)
                ),
                _ => format!("{name} (reference mesh)"),
            }
        })
        .collect();
    CommandError::new(
        "nothing_to_measure",
        format!("There is no solid to weigh. {}", said.join(". ")),
    )
    .with_hint("A reference mesh is not material. part.measure gives its volume and area.")
}

fn part_mass_properties(s: &mut Session, i: PartMassInput) -> CommandResult {
    let (id, r) = rebuilt(s, i.doc.as_deref())?;
    let (_, entry) = s.entry(Some(&id))?;
    let model = &entry.doc.model;
    let density = model.get("density").and_then(Value::as_f64);
    let material = model
        .get("material")
        .and_then(Value::as_str)
        .filter(|m| !m.is_empty())
        .map(str::to_owned);
    let units = entry.doc.units.clone();
    let name = entry
        .path
        .as_deref()
        .and_then(std::path::Path::file_stem)
        .map(|n| n.to_string_lossy().into_owned())
        .or_else(|| {
            model
                .get("title")
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "Part".to_owned());
    let sculpted = entry.doc.extra.contains_key("sculpt.json");
    let own = has_material(model);
    let used = density.unwrap_or(STAND_IN_DENSITY).max(0.0);

    if let Some(wanted) = &i.bodies
        && let Some(unknown) = wanted
            .iter()
            .find(|w| !r.bodies.iter().any(|b| b.valid() && &b.name == *w))
    {
        return Err(CommandError::new(
            "unknown_body",
            format!("The part has no body called `{unknown}`."),
        )
        .with_hint("The names of the bodies are in the answer of part.measure."));
    }
    let mut items = Vec::new();
    let mut area = 0.0;
    let mut hollow = Vec::new();
    for b in r.bodies.iter().filter(|b| b.valid()) {
        if i.bodies.as_ref().is_some_and(|w| !w.contains(&b.name)) {
            continue;
        }
        let failed = |e: sf_kernel::KernelError| {
            CommandError::new("render_failed", format!("{}: {e}", b.name))
        };
        let props = MassProps::of(&b.shape, used).map_err(failed)?;
        if props.volume <= 0.0 {
            hollow.push(b.name.clone());
            continue;
        }
        area += b.shape.properties().map_err(failed)?.area;
        items.push(MassItem {
            name: b.name.clone(),
            material: material.clone(),
            density: used,
            own_density: own,
            props,
        });
    }
    if items.is_empty() && i.bodies.is_none() && !r.meshes.is_empty() {
        return Err(only_meshes(&r.meshes, &units));
    }
    let mut out = mass_report(MassInput {
        doc: &id,
        name: &name,
        units: &units,
        items,
        area,
    })?;
    if !hollow.is_empty() {
        out = out.with_warning(format!(
            "Not counted, as they enclose no volume: {}.",
            hollow.join(", ")
        ));
    }
    if !r.errors.is_empty() {
        out = out.with_warning(format!(
            "{} feature(s) did not build: these are the figures of what did.",
            r.errors.len()
        ));
    }
    if sculpted {
        out = out.with_warning(
            "The sculpted skin is not counted: the figures are those of the solid bodies.",
        );
    }
    if !r.meshes.is_empty() {
        out = out.with_warning("Reference meshes are not material and are not counted.");
    }
    Ok(out)
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "part.mass_properties", CommandKind::Read,
        "Mass properties of a part's solid bodies: mass, volume, area, centre of mass, moments and products of inertia about the centre of mass and about the origin, principal moments and axes and radii of gyration. Raw numbers are in g, mm and g mm2; `display` and `text` give them in the document's units. A part with no material is weighed at 1 g/cm3 and a warning says so. `bodies` picks bodies by name. Sculpt skins and reference meshes are not counted.",
        part_mass_properties);
}
