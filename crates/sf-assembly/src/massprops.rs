//! Mass properties of an assembly: every part of every component where it sits and at the density
//! of its own material, so the centre of mass and the inertia of a sub-assembly of two materials
//! are right. `assembly.mass_properties` is here; the sum of masses alone is in `mass.rs`.

use std::collections::BTreeSet;
use std::path::Path;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult};
use sf_core::model::DocKind;
use sf_core::session::Session;
use sf_kernel::Shape;
use sf_kernel::massprops::MassProps;
use sf_part::commands::mass_cmd::{
    MassInput, MassItem, STAND_IN_DENSITY, has_material, mass_report,
};

use crate::commands::{Ref, built, find_occurrence};
use crate::library::{Library, MAX_NESTING};
use crate::mass::own_density;
use crate::model::{Assembly, Occurrence};
use crate::rebuild::{component_path, density_of, placed_occurrence, rebuild};
use crate::variants::{read_variant, variant_of};

/// One part inside a component, standing where the component's assembly puts it.
pub struct Leaf {
    pub shape: Shape,
    /// g/cm3, and whether a material said so.
    pub density: f64,
    pub own_density: bool,
    pub material: Option<String>,
}

fn material_of(model: &Map<String, Value>) -> Option<String> {
    model
        .get("material")
        .and_then(Value::as_str)
        .filter(|m| !m.is_empty())
        .map(str::to_owned)
}

/// The parts of one component, placed. `shape` is its body in its own coordinates when it is
/// built already. `None` when its file or a body in it cannot be had.
pub fn component_leaves(
    library: &mut Library,
    o: &Occurrence,
    base: &Path,
    shape: Option<&Shape>,
    depth: usize,
) -> Option<Vec<Leaf>> {
    if depth > MAX_NESTING {
        return None;
    }
    let path = component_path(o, base)?;
    let variant = variant_of(o);
    let doc = read_variant(&path, variant.as_deref()).ok()?;
    if doc.kind == DocKind::Assembly && own_density(&doc.model).is_none() {
        let folder = path.parent().unwrap_or(Path::new(""));
        let mut sub = Assembly::from_model(&doc.model);
        crate::subasm::posed(&mut sub, &crate::subasm::joint_values(o)).ok()?;
        let scope = crate::library::scope_of(&doc.model);
        let made = rebuild(&mut sub, &scope, folder, library, depth + 1);
        let mut out = Vec::new();
        for inner in sub
            .occurrences
            .iter()
            .filter(|i| !i.suppressed && i.visible)
        {
            let state = made.state(inner.id)?;
            if !state.error.is_empty() {
                return None;
            }
            // (a part with nothing in it has no body and no mass)
            let Some(body) = &state.shape else { continue };
            for mut leaf in component_leaves(library, inner, folder, Some(body), depth + 1)? {
                leaf.shape = placed_occurrence(&leaf.shape, o).ok()?;
                out.push(leaf);
            }
        }
        return Some(out);
    }
    let local = match shape {
        Some(s) => s.clone(),
        None => {
            let adapted = crate::adaptive::values_of(o);
            let made = if adapted.is_empty() {
                library.shape_posed(
                    &path,
                    depth,
                    &crate::subasm::joint_values(o),
                    variant.as_deref(),
                )
            } else {
                library.shape_adapted(&path, variant.as_deref(), &adapted)
            };
            match made.ok()? {
                Some(s) => s,
                None => return Some(Vec::new()),
            }
        }
    };
    Some(vec![Leaf {
        shape: placed_occurrence(&local, o).ok()?,
        density: density_of(&doc.model),
        own_density: doc.kind == DocKind::Assembly || has_material(&doc.model),
        material: material_of(&doc.model),
    }])
}

/// The parts taken as one body.
pub fn leaves_props(leaves: &[Leaf]) -> Result<MassProps, sf_kernel::KernelError> {
    let each = leaves
        .iter()
        .map(|l| MassProps::of(&l.shape, l.density))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(MassProps::combine(&each))
}

/// The files under a file that have no material, and so are weighed at the stand-in density:
/// the names are added to `out`. A file that cannot be read adds nothing.
pub fn without_material(
    path: &Path,
    variant: Option<&str>,
    depth: usize,
    out: &mut BTreeSet<String>,
) {
    if depth > MAX_NESTING {
        return;
    }
    let Ok(doc) = read_variant(path, variant) else {
        return;
    };
    match doc.kind {
        DocKind::Assembly if own_density(&doc.model).is_none() => {
            let folder = path.parent().unwrap_or(Path::new(""));
            for o in &Assembly::from_model(&doc.model).occurrences {
                if o.suppressed || !o.visible {
                    continue;
                }
                if let Some(inner) = component_path(o, folder) {
                    without_material(&inner, variant_of(o).as_deref(), depth + 1, out);
                }
            }
        }
        DocKind::Part if !has_material(&doc.model) => {
            out.insert(
                path.file_stem()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            );
        }
        _ => {}
    }
}

/// The files without a material under the components of an assembly, in words for a warning.
pub(crate) fn unmaterialed_warning(
    asm: &Assembly,
    model: &Map<String, Value>,
    base: &Path,
) -> Option<String> {
    if own_density(model).is_some() {
        return None;
    }
    let mut names = BTreeSet::new();
    for o in asm
        .occurrences
        .iter()
        .filter(|o| !o.suppressed && o.visible)
    {
        if let Some(path) = component_path(o, base) {
            without_material(&path, variant_of(o).as_deref(), 0, &mut names);
        }
    }
    (!names.is_empty()).then(|| {
        format!(
            "No material of its own: {}. Weighed at {STAND_IN_DENSITY} g/cm³, which is not steel (7.85).",
            names.into_iter().collect::<Vec<_>>().join(", ")
        )
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct MassPropertiesInput {
    /// The assembly. The active document when left out.
    doc: Option<String>,
    /// Only these components (ids or names). All the visible ones when left out.
    components: Option<Vec<Ref>>,
}

fn mass_properties(session: &mut Session, i: MassPropertiesInput) -> CommandResult {
    let (doc, b) = built(session, i.doc.as_deref())?;
    let (_, entry) = session.entry(Some(&doc))?;
    let model = entry.doc.model.clone();
    let units = entry.doc.units.clone();
    let name = entry.path.as_deref().and_then(Path::file_stem).map_or_else(
        || "Assembly".to_owned(),
        |n| n.to_string_lossy().into_owned(),
    );
    let whole = own_density(&model);
    let wanted: Option<Vec<i64>> = match &i.components {
        Some(list) => Some(
            list.iter()
                .map(|r| Ok(b.assembly.occurrences[find_occurrence(&b.assembly, r)?].id))
                .collect::<Result<_, CommandError>>()?,
        ),
        None => None,
    };
    let library = &mut session.ext::<crate::commands::AssemblyCache>().library;
    let (mut items, mut area) = (Vec::new(), 0.0);
    let (mut left_out, mut failed) = (Vec::new(), Vec::new());
    for o in &b.assembly.occurrences {
        if wanted.as_ref().is_some_and(|w| !w.contains(&o.id)) {
            continue;
        }
        if o.suppressed || !o.visible {
            left_out.push(o.name.clone());
            continue;
        }
        let state = b.rebuild.state(o.id);
        if state.is_some_and(|s| !s.error.is_empty()) {
            failed.push(o.name.clone());
            continue;
        }
        let Some(local) = state.and_then(|s| s.shape.as_ref()) else {
            continue;
        };
        let broken = |e: sf_kernel::KernelError| {
            CommandError::new("render_failed", format!("{}: {e}", o.name))
        };
        let leaves = match whole {
            // the assembly has been given a density of its own
            Some(d) => Some(vec![Leaf {
                shape: placed_occurrence(local, o).map_err(broken)?,
                density: d,
                own_density: true,
                material: material_of(&model),
            }]),
            None => component_leaves(library, o, &b.base, Some(local), 0),
        };
        let Some(leaves) = leaves else {
            failed.push(o.name.clone());
            continue;
        };
        let props = leaves_props(&leaves).map_err(broken)?;
        if props.volume <= 0.0 {
            continue;
        }
        for l in &leaves {
            area += l.shape.properties().map_err(broken)?.area;
        }
        let mut materials: Vec<&str> = leaves
            .iter()
            .filter_map(|l| l.material.as_deref())
            .collect();
        materials.sort_unstable();
        materials.dedup();
        items.push(MassItem {
            name: o.name.clone(),
            material: (!materials.is_empty()).then(|| materials.join(", ")),
            density: props.mass / props.volume * 1000.0,
            own_density: leaves.iter().all(|l| l.own_density),
            props,
        });
    }
    let mut out = mass_report(MassInput {
        doc: &doc,
        name: &name,
        units: &units,
        items,
        area,
    })?;
    if !failed.is_empty() {
        out = out.with_warning(format!(
            "Not counted, as they could not be built: {}. The figures are not those of the whole assembly.",
            failed.join(", ")
        ));
    }
    if !left_out.is_empty() {
        out = out.with_warning(format!(
            "Hidden or suppressed components are not counted: {}.",
            left_out.join(", ")
        ));
    }
    Ok(out)
}

pub(crate) fn register(r: &mut CommandRegistry) {
    r.add("assembly", "assembly.mass_properties", CommandKind::Read,
        "Mass properties of the assembly, or of the `components` named: mass, volume, area, centre of mass, moments and products of inertia about the centre of mass and about the origin, principal moments and axes and radii of gyration. Every part is weighed at its own material, also inside sub-assemblies, unless the assembly has a density of its own. Raw numbers are in g, mm and g mm2; `display` and `text` give them in the document's units. Parts with no material are weighed at 1 g/cm3 and a warning names them. Hidden and suppressed components and sculpt skins are not counted.",
        mass_properties);
}
