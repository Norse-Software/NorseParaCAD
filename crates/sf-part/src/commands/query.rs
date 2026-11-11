//! Making a part, rebuilding it, measuring it, listing a sketch's regions.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::model::{DocKind, Document};
use sf_core::session::Session;

use super::state::{
    bodies_summary, body_summary, feature_id, feature_name, feature_type, features, part_id,
    rebuilt,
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
    let density = match (i.density, known) {
        (Some(d), _) => d,
        (None, Some(m)) => m.density,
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
    /// Replace the file if it exists.
    #[serde(default)]
    overwrite: bool,
}

/// Write the part's bodies as a STEP file.
fn export_step(s: &mut Session, i: ExportStepInput) -> CommandResult {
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
    let (id, r) = rebuilt(s, i.doc.as_deref())?;
    let shapes: Vec<&sf_kernel::Shape> = r
        .bodies
        .iter()
        .filter(|b| b.valid() && i.body.as_deref().is_none_or(|n| n == b.name))
        .map(|b| &b.shape)
        .collect();
    if shapes.is_empty() {
        return Err(
            CommandError::new("nothing_to_export", "The part has no body to write.")
                .with_hint("Add a feature that makes a solid first, or name a body that exists."),
        );
    }
    let shape = if shapes.len() == 1 {
        shapes[0].clone()
    } else {
        sf_kernel::compound(&shapes)
    };
    sf_kernel::io::write_step(&shape, &target)
        .map_err(|e| CommandError::new("file_error", format!("{}: {e}", target.display())))?;
    Ok(Output::new(
        json!({"doc": id, "path": target.display().to_string(), "bodies": shapes.len()}),
    ))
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
    let errors: Vec<Value> = r
        .errors
        .iter()
        .map(|(f, m)| json!({"feature": f, "message": m}))
        .collect();
    let mut out = Output::new(json!({
        "doc": id,
        "ok": r.errors.is_empty(),
        "bodies": bodies_summary(&r),
        "features": statuses,
        "errors": errors,
        "log": r.log,
    }));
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
    if let Some(n) = &i.body
        && bodies.is_empty()
    {
        let names: Vec<String> = r
            .bodies
            .iter()
            .filter(|b| b.valid())
            .map(|b| b.name.clone())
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
    Ok(Output::new(json!({
        "doc": id, "units": units, "length_unit": "mm", "bodies": bodies, "total_volume": total_volume,
        "density_g_per_cm3": density,
    })))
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
            let id = s.add_document(doc, None);
            Ok(Output::new(json!({"doc": id, "kind": "part"})))
        });
    r.add(MODULE, "part.rebuild", CommandKind::Read,
        "Build the part from its features and report what came out: the bodies with volume, area, centre of mass and box, the status of every feature, and the error of each one that failed. A failing feature does not stop the ones after it.",
        rebuild_command);
    r.add(MODULE, "part.measure", CommandKind::Read,
        "Measure the part: for each body its volume (mm3), surface area (mm2), centre of mass, bounding box, mass in grams from the part's density, and counts of solids, faces and edges.",
        measure);
    r.add(MODULE, "part.export_step", CommandKind::Session,
        "Write the part's solids to a STEP file, for another program to open. All the bodies in one file, or one by name.",
        export_step);
    r.mark_writes_files("part.export_step");
    r.add(MODULE, "material.list", CommandKind::Read,
        "List the materials the program knows, with their density in g/cm3, and the appearances (colours) a part can be given.",
        material_list);
    r.add(MODULE, "part.set_material", CommandKind::Write,
        "Say what a part is made of: a material from material.list (its density is used), or any name with a density in g/cm3. Mass in part.measure follows the density.",
        set_material);
    r.add(MODULE, "part.set_appearance", CommandKind::Write,
        "Say how a whole part looks: a colour like #9aa7b6, a name from the `appearances` of material.list, or an empty text for the one its material comes in. Changes no mass. Names from appearance.list (Brushed steel, woods, glass ...) are for part.set_surface, which paints a body or a face; this command refuses them and says so.",
        set_appearance);
    r.add(MODULE, "part.regions", CommandKind::Read,
        "List the closed regions a sketch makes, numbered the way extrude, revolve and sweep take them in `regions`. Each has an area and a point on it; overlapping curves give the smallest enclosed areas, so three overlapping circles give seven regions.",
        regions);
}
