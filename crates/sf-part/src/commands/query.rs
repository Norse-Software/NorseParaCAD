//! Making a part, rebuilding it, measuring it, listing a sketch's regions.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::model::{DocKind, Document};
use sf_core::session::Session;

use super::state::{
    bodies_summary, body_summary, feature_id, feature_name, feature_type, features, meshes_summary,
    part_id, rebuilt,
};

const MODULE: &str = "part";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetMaterialInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// What it is made of: a name from `material.list`, or any name you give with a `density`.
    material: String,
    /// Grams per cubic centimetre. A material in the library has its own, used when this is left out.
    density: Option<f64>,
}

fn set_material(s: &mut Session, i: SetMaterialInput) -> CommandResult {
    let known = sf_core::materials::material(&i.material);
    let own = super::materials::density_of(&i.material);
    let density = match (i.density, own.or(known.map(|m| m.density))) {
        (Some(d), _) => d,
        (None, Some(d)) => d,
        (None, None) => {
            return Err(CommandError::new(
                "unknown_material",
                format!(
                    "`{}` is not in the material library, and no density was given.",
                    i.material
                ),
            )
            .with_hint("Choose one from material.list, or give a density in g/cm3."));
        }
    };
    if !density.is_finite() || density < 0.0 {
        return Err(CommandError::new(
            "invalid_input",
            "The density must be a number of 0 or more.",
        ));
    }
    let doc = part_id(s, i.doc.as_deref())?;
    let model = &mut s.document_mut(Some(&doc))?.model;
    model.insert("material".into(), json!(i.material));
    model.insert("density".into(), json!(density));
    Ok(Output::new(
        json!({"doc": doc, "material": i.material, "density_g_per_cm3": density}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetAppearanceInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// How it looks: a colour like `#9aa7b6`, a name from the `appearances` of `material.list`, or an
    /// empty text for the one its material comes in. Mass does not change. A name from
    /// `appearance.list` belongs to `part.set_surface` instead.
    appearance: String,
}

fn set_appearance(s: &mut Session, i: SetAppearanceInput) -> CommandResult {
    let text = i.appearance.trim();
    let stored = if text.is_empty() {
        String::new()
    } else if let Some(c) = sf_core::materials::plain_colour(text) {
        c
    } else if let Some(a) = sf_core::materials::appearance(text) {
        a.name.to_owned()
    } else if let Some(surface) = sf_core::appearances::SURFACE_APPEARANCES
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(text))
    {
        // a name from appearance.list belongs to part.set_surface, which paints a body or a face
        return Err(CommandError::new(
            "unknown_appearance",
            format!(
                "`{}` is a surface appearance (from appearance.list), not one of the looks of a whole part (from material.list).",
                surface.name
            ),
        )
        .with_hint(format!(
            "Give it to a body or a face with part.set_surface (for example {{\"body\": \"*\", \"appearance\": \"{}\"}} for every body), or give part.set_appearance a colour like #9aa7b6 or a name from material.list.",
            surface.name
        )));
    } else {
        return Err(CommandError::new(
            "unknown_appearance",
            format!("`{text}` is neither a colour like #9aa7b6 nor an appearance in the library."),
        )
        .with_hint("Choose one from material.list (the looks of a whole part), give a colour as #rrggbb, or use part.set_surface with a name from appearance.list to paint a body or a face."));
    };
    let doc = part_id(s, i.doc.as_deref())?;
    let model = &mut s.document_mut(Some(&doc))?.model;
    model.insert("appearance".into(), json!(stored));
    Ok(Output::new(json!({"doc": doc, "appearance": stored})))
}

fn material_list(_: &mut Session, _: Empty) -> CommandResult {
    let materials: Vec<Value> = sf_core::materials::MATERIALS
        .iter()
        .map(|m| {
            json!({"name": m.name, "category": m.category, "density_g_per_cm3": m.density,
                   "appearance": m.appearance, "youngs_modulus_gpa": m.youngs_modulus,
                   "yield_strength_mpa": m.yield_strength, "tensile_strength_mpa": m.tensile_strength,
                   "notes": m.notes})
        })
        .collect();
    let appearances: Vec<Value> = sf_core::materials::APPEARANCES
        .iter()
        .map(|a| {
            json!({"name": a.name, "category": a.category, "colour": a.colour, "roughness": a.roughness,
                   "metallic": a.metallic, "opacity": a.opacity})
        })
        .collect();
    let mut materials = materials;
    // the person's own, after the library's (an unreadable file is left out, not an error here)
    for u in super::materials::user_materials() {
        materials.push(json!({"name": u.name, "category": if u.category.is_empty() { "Own" } else { &u.category },
            "density_g_per_cm3": u.density_g_cm3(), "density_kg_m3": u.density_kg_m3, "source": "user",
            "youngs_modulus_gpa": u.youngs_modulus_gpa, "yield_strength_mpa": u.yield_strength_mpa,
            "tensile_strength_mpa": u.tensile_strength_mpa, "colour": u.colour, "pattern": u.pattern,
            "notes": u.notes}));
    }
    Ok(Output::new(
        json!({"materials": materials, "appearances": appearances}),
    ))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExportStepInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// Only this body, by name. All the bodies, as one STEP file, when left out.
    body: Option<String>,
    /// Where to write it. `.step` is added if the name has no `.step` or `.stp`.
    path: String,
    /// `mm` or `inch`. The document's own unit when left out.
    units: Option<String>,
    /// Replace the file if it exists.
    #[serde(default)]
    overwrite: bool,
}

/// What the part is called in a file for another program: its file's name, else its title,
/// else its id.
fn part_name(s: &Session, id: &str) -> String {
    let Ok((_, entry)) = s.entry(Some(id)) else {
        return id.to_owned();
    };
    if let Some(p) = &entry.path {
        let stem = sf_kernel::products::stem(&p.display().to_string());
        if !stem.is_empty() {
            return stem;
        }
    }
    entry
        .doc
        .model
        .get("title")
        .and_then(Value::as_str)
        .filter(|t| !t.trim().is_empty())
        .map_or_else(|| id.to_owned(), str::to_owned)
}

/// Write the part's bodies as a STEP file, with names and colours: one body is one product
/// named after the part; several are an assembly named after the part, a product per body
/// (named after the body, in its colour), each placed where it is.
fn export_step(s: &mut Session, i: ExportStepInput) -> CommandResult {
    use sf_kernel::products::{StepUnit, StepWriter, Transform};
    let target = {
        let mut p = s.resolve_path(&i.path, true)?;
        let ok = p
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("step") || e.eq_ignore_ascii_case("stp"));
        if !ok {
            let mut t = p.into_os_string();
            t.push(".step");
            p = t.into();
        }
        p
    };
    if target.exists() && !i.overwrite {
        return Err(CommandError::new(
            "file_exists",
            format!("{} already exists.", target.display()),
        )
        .with_hint("Choose another name, or set overwrite: true."));
    }
    sf_io::exportfmt::check_destination("STEP", &target)?;
    let (id, r) = rebuilt(s, i.doc.as_deref())?;
    let bodies: Vec<&crate::Body> = r
        .bodies
        .iter()
        .filter(|b| b.valid() && i.body.as_deref().is_none_or(|n| n == b.name))
        .collect();
    if bodies.is_empty() {
        if let Some(m) = r
            .meshes
            .iter()
            .find(|m| i.body.as_deref().is_none_or(|n| n == m.name))
        {
            return Err(sf_io::exportfmt::nothing_to_write(
                "STEP",
                &format!("{}.", crate::meshref::not_a_solid(&m.name)),
                "Write a mesh with part.export_mesh, as STL or 3MF.",
            ));
        }
        return Err(sf_io::exportfmt::nothing_to_write(
            "STEP",
            &match i.body.as_deref() {
                Some(n) => format!("the part has no body named `{n}` with a solid."),
                None => "the part has no body with a solid.".to_owned(),
            },
            "Add a feature that makes a solid first, or name a body that exists.",
        ));
    }
    let unit = {
        let doc_units = s.entry(Some(&id))?.1.doc.units.clone();
        let u = match i.units.as_deref() {
            Some(t) => sf_core::units::LengthUnit::parse(t).ok_or_else(|| {
                CommandError::new("invalid_input", format!("`{t}` is not a unit."))
                    .with_hint("Use mm, cm, m, inch or ft.")
            })?,
            None => sf_core::units::LengthUnit::of(&doc_units),
        };
        // a STEP file is written in millimetres or inches (a foot document gets inches)
        if u.export_inch() {
            StepUnit::Inch
        } else {
            StepUnit::Millimetre
        }
    };
    let colours = super::surfaces::body_colours(s, Some(&id))?;
    let colour_of = |name: &str| {
        colours
            .iter()
            .find(|(n, _)| n == name)
            .and_then(|(_, c)| *c)
            .map_or_else(String::new, |[r, g, b]| format!("#{r:02x}{g:02x}{b:02x}"))
    };
    let name = part_name(s, &id);
    let kernel = |e: sf_kernel::KernelError| {
        CommandError::new(
            "export_failed",
            format!("Could not make the STEP file {}: {e}", target.display()),
        )
        .with_hint("Check the part with Inspect > Check Geometry.")
    };
    let mut w = StepWriter::new().map_err(kernel)?;
    if let [only] = bodies.as_slice() {
        w.part(&only.shape, &name, &colour_of(&only.name))
            .map_err(kernel)?;
    } else {
        let top = w.assembly(&name).map_err(kernel)?;
        for b in &bodies {
            let p = w
                .part(&b.shape, &b.name, &colour_of(&b.name))
                .map_err(kernel)?;
            w.component(top, p, &Transform::IDENTITY, &b.name)
                .map_err(kernel)?;
        }
    }
    w.write(&target, unit).map_err(|e| {
        sf_io::exportfmt::write_failure("STEP", &target, &std::io::Error::other(e.to_string()))
    })?;
    let painted = bodies
        .iter()
        .filter(|b| !colour_of(&b.name).is_empty())
        .count();
    let out = Output::new(json!({
        "doc": id, "path": target.display().to_string(), "bodies": bodies.len(),
        "name": name, "coloured_bodies": painted,
        "units": match unit { StepUnit::Inch => "inch", StepUnit::Millimetre => "mm" },
    }));
    Ok(if i.body.is_none() && !r.meshes.is_empty() {
        let names: Vec<&str> = r.meshes.iter().map(|m| m.name.as_str()).collect();
        out.with_warning(format!(
            "The reference mesh(es) are not in the file, as STEP holds solids: {}.",
            names.join(", ")
        ))
    } else {
        out
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NewInput {
    /// A title for the part, kept in its properties.
    title: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DocInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MeasureInput {
    doc: Option<String>,
    /// Only this body, by name.
    body: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RegionsInput {
    doc: Option<String>,
    /// Id of the sketch feature.
    sketch: i64,
}

/// The model of an empty part, with the keys and defaults the old program wrote.
pub fn new_part_model(title: Option<&str>) -> Map<String, Value> {
    let mut properties = Map::new();
    if let Some(t) = title {
        properties.insert("Title".into(), json!(t));
    }
    let Value::Object(m) = json!({
        "units": "mm",
        "properties": properties,
        "rules": [],
        "material": "Generic",
        "appearance": "",
        "density": 1.0,
        "next_id": 1,
        "rollback": null,
        "hidden_planes": [],
        "origin_autohidden": false,
        "parameters": [],
        "features": [],
    }) else {
        unreachable!("a JSON object literal")
    };
    m
}

/// Gives a new part the default material of the open project, with its density. Returns the
/// material given, or why the project's one could not be.
fn start_material(
    s: &mut Session,
    model: &mut Map<String, Value>,
) -> (Option<String>, Option<String>) {
    let info = sf_io::project::info(s);
    let Some(name) = info["default_material"].as_str().filter(|n| !n.is_empty()) else {
        return (None, None);
    };
    match super::materials::density_of(name) {
        Some(density) => {
            model.insert("material".into(), json!(name));
            model.insert("density".into(), json!(density));
            (Some(name.to_owned()), None)
        }
        None => (
            None,
            Some(format!(
                "The project's default material `{name}` is not in the material library, so the part starts as Generic."
            )),
        ),
    }
}

fn feature_status(f: &Value, errors: &[(i64, String)]) -> Value {
    let id = feature_id(f);
    let mut v = json!({
        "id": id, "name": feature_name(f), "type": feature_type(f),
        "suppressed": f.get("suppressed").and_then(Value::as_bool).unwrap_or(false),
    });
    if let Some((_, m)) = errors.iter().find(|(i, _)| *i == id) {
        v["error"] = json!(m);
    }
    v
}

fn rebuild_command(s: &mut Session, i: DocInput) -> CommandResult {
    let (id, r) = rebuilt(s, i.doc.as_deref())?;
    let (_, entry) = s.entry(Some(&id))?;
    let statuses: Vec<Value> = features(&entry.doc.model)
        .iter()
        .map(|f| feature_status(f, &r.errors))
        .collect();
    // each error with its catalogue code and plain words (`crate::problems`), and the notes
    // of the log that belong to a feature
    let errors: Vec<Value> = r
        .errors
        .iter()
        .map(|(f, m)| crate::problems::error_json(*f, m))
        .collect();
    let names: Vec<(i64, &str)> = features(&entry.doc.model)
        .iter()
        .map(|f| (feature_id(f), feature_name(f)))
        .collect();
    let notes: Vec<Value> = crate::problems::notes_of(&r.log, &names)
        .into_iter()
        .map(|(f, n)| {
            let mut v = n.to_json();
            v["feature"] = json!(f);
            v
        })
        .collect();
    let mut out = Output::new(json!({
        "doc": id,
        "ok": r.errors.is_empty(),
        "bodies": bodies_summary(&r),
        "features": statuses,
        "errors": errors,
        "notes": notes,
        "log": r.log,
    }));
    if !r.meshes.is_empty() {
        out.value["meshes"] = Value::Array(meshes_summary(&r));
    }
    if !r.errors.is_empty() {
        out = out.with_warning(format!("{} feature(s) did not build.", r.errors.len()));
    }
    // a reference that was not found with confidence: the feature built, but maybe not where
    // it was meant to
    for note in &r.log {
        out = out.with_warning(note.clone());
    }
    Ok(out)
}

fn measure(s: &mut Session, i: MeasureInput) -> CommandResult {
    let (id, r) = rebuilt(s, i.doc.as_deref())?;
    let (_, entry) = s.entry(Some(&id))?;
    let density = entry.doc.model.get("density").and_then(Value::as_f64);
    let units = entry.doc.units.clone();
    let mut bodies = Vec::new();
    let mut total_volume = 0.0;
    for b in r.bodies.iter().filter(|b| b.valid()) {
        if i.body.as_deref().is_some_and(|n| n != b.name) {
            continue;
        }
        let mut v = body_summary(b);
        if let (Some(d), Some(vol)) = (density, v["volume"].as_f64()) {
            // volume is in cubic millimetres, density in g/cm3
            v["mass_g"] = json!(vol / 1000.0 * d);
        }
        total_volume += v["volume"].as_f64().unwrap_or(0.0);
        bodies.push(v);
    }
    // the reference meshes stand beside the bodies: they are not material, so they have no mass
    // and are not in the total
    let mut meshes = meshes_summary(&r);
    if let Some(n) = &i.body {
        meshes.retain(|m| m["name"] == json!(n));
    }
    if let Some(n) = &i.body
        && bodies.is_empty()
        && meshes.is_empty()
    {
        let names: Vec<String> = r
            .bodies
            .iter()
            .filter(|b| b.valid())
            .map(|b| b.name.clone())
            .chain(r.meshes.iter().map(|m| m.name.clone()))
            .collect();
        return Err(CommandError::new(
            "unknown_body",
            format!("The part has no body called `{n}`."),
        )
        .with_hint(if names.is_empty() {
            "The part has no bodies yet.".to_owned()
        } else {
            format!("The bodies are: {}.", names.join(", "))
        }));
    }
    // the same numbers as the person reads them in the document's units (the numbers above stay
    // in mm, mm3 and degrees)
    let system = sf_core::units::UnitSystem::of(&units);
    let shown: Vec<Value> = bodies
        .iter()
        .map(|b| {
            let text = |key: &str, f: &dyn Fn(f64) -> String| {
                b[key].as_f64().map_or(Value::Null, |x| json!(f(x)))
            };
            json!({
                "name": b["name"],
                "volume": text("volume", &|x| system.volume(x, 1)),
                "area": text("area", &|x| system.area(x)),
            })
        })
        .collect();
    let mut out = Output::new(json!({
        "doc": id, "units": units, "length_unit": "mm", "bodies": bodies, "total_volume": total_volume,
        "density_g_per_cm3": density,
        "display": {
            "length_unit": system.length.key(), "angle_unit": system.angle.key(),
            "total_volume": system.volume(total_volume, 1), "bodies": shown,
        },
    }));
    if !meshes.is_empty() {
        out.value["meshes"] = Value::Array(meshes);
    }
    Ok(out)
}

fn regions(s: &mut Session, i: RegionsInput) -> CommandResult {
    let (id, r) = rebuilt(s, i.doc.as_deref())?;
    let Some(sketch) = r.sketches.get(&i.sketch) else {
        return Err(CommandError::new("unknown_sketch", format!("Feature {} is not a sketch that builds.", i.sketch))
            .with_hint("Use the id of a sketch feature (see document.info), and make sure it is not suppressed."));
    };
    let regions: Vec<Value> = sf_profile::sketch_regions(sketch)
        .iter()
        .map(|r| json!({"index": r.index, "area": r.area, "centre": r.centre, "centroid": r.centroid}))
        .collect();
    Ok(Output::new(
        json!({"doc": id, "sketch": i.sketch, "regions": regions}),
    ))
}

pub fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "part.new", CommandKind::Session,
        "Create an empty part and make it the active document. Add features with the feature.add_… commands.",
        |s: &mut Session, i: NewInput| {
            let mut doc = Document::new(DocKind::Part);
            doc.model = new_part_model(i.title.as_deref());
            let (material, warning) = start_material(s, &mut doc.model);
            let id = s.add_document(doc, None);
            let mut answer = json!({"doc": id, "kind": "part"});
            if let Some(m) = material {
                answer["material"] = json!(m);
            }
            let out = Output::new(answer);
            Ok(match warning {
                Some(w) => out.with_warning(w),
                None => out,
            })
        });
    r.add(MODULE, "part.rebuild", CommandKind::Read,
        "Build the part from its features and report what came out: the bodies with volume, area, centre of mass and box, the status of every feature, and the error of each one that failed. A failing feature does not stop the ones after it.",
        rebuild_command);
    r.add(MODULE, "part.measure", CommandKind::Read,
        "Measure the part: for each body its volume (mm3), surface area (mm2), centre of mass, bounding box, mass in grams from the part's density, and counts of solids, faces and edges.",
        measure);
    r.add(MODULE, "part.export_step", CommandKind::Session,
        "Write the part's solids to a STEP file, for another program to open, with the part's name and each body's colour (one body: one product named after the part; several: an assembly of a product per body). All the bodies in one file, or one by name. In the document's unit (mm or inch) unless units is given. Colours painted on single faces are not written.",
        export_step);
    r.mark_writes_files("part.export_step");
    r.add(MODULE, "material.list", CommandKind::Read,
        "List the materials the program knows, with their density in g/cm3, and the appearances (colours) a part can be given.",
        material_list);
    r.add(MODULE, "part.set_material", CommandKind::Write,
        "Say what a part is made of: a material from material.list, library or your own (its density is used, and its look: colour, roughness, pattern), or any name with a density in g/cm3. Mass in part.measure follows the density.",
        set_material);
    r.add(MODULE, "part.set_appearance", CommandKind::Write,
        "Say how a whole part looks: a colour like #9aa7b6, a name from the `appearances` of material.list, or an empty text for the one its material comes in. Changes no mass. Names from appearance.list (Brushed steel, woods, glass ...) are for part.set_surface, which paints a body or a face; this command refuses them and says so.",
        set_appearance);
    r.add(MODULE, "part.regions", CommandKind::Read,
        "List the closed regions a sketch makes, numbered the way extrude, revolve and sweep take them in `regions`. Each has an area and a point on it; overlapping curves give the smallest enclosed areas, so three overlapping circles give seven regions.",
        regions);
}
