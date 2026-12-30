//! What an assembly weighs: each part from its own material (of the variant it is placed as),
//! added up through the sub-assemblies. An assembly that has been given a density of its own
//! (anything but the stand-in, 1 g/cm3) weighs what that density says, as it always did.

use std::path::Path;

use serde_json::{Map, Value};
use sf_core::model::DocKind;
use sf_kernel::Shape;

use crate::library::{Library, MAX_NESTING};
use crate::model::{Assembly, Occurrence};
use crate::rebuild::{component_path, density_of, mass_g};
use crate::variants::{read_variant, variant_of};

/// The density an assembly was given for the whole of it, when it was given one.
pub fn own_density(model: &Map<String, Value>) -> Option<f64> {
    let d = density_of(model);
    ((d - 1.0).abs() > 1e-12).then_some(d)
}

/// The mass in grams of one component. `shape` is its body when it is built already. `None` when
/// its file or its body cannot be had.
pub fn component_mass(
    library: &mut Library,
    o: &Occurrence,
    base: &Path,
    shape: Option<&Shape>,
    depth: usize,
) -> Option<f64> {
    let path = component_path(o, base)?;
    let variant = variant_of(o);
    let adapted = crate::adaptive::values_of(o);
    if shape.is_some() || adapted.is_empty() {
        return file_mass(library, &path, variant.as_deref(), shape, depth);
    }
    let body = library.shape_adapted(&path, variant.as_deref(), &adapted);
    file_mass(
        library,
        &path,
        variant.as_deref(),
        body.ok()?.as_ref(),
        depth,
    )
}

/// The mass in grams of one of a file, as one of its variants when one is named. `shape` is its
/// body when it is built already.
pub fn file_mass(
    library: &mut Library,
    path: &Path,
    variant: Option<&str>,
    shape: Option<&Shape>,
    depth: usize,
) -> Option<f64> {
    if depth > MAX_NESTING {
        return None;
    }
    let doc = read_variant(path, variant).ok()?;
    if doc.kind == DocKind::Assembly && own_density(&doc.model).is_none() {
        let inner = path.parent().unwrap_or(Path::new(""));
        return assembly_mass(library, &Assembly::from_model(&doc.model), inner, depth + 1);
    }
    let built = match shape {
        Some(s) => Some(s.clone()),
        None => library
            .shape_posed(path, depth, &Map::new(), variant)
            .ok()?,
    };
    // (a part with nothing in it weighs nothing)
    let volume = built.map_or(Some(0.0), |s| s.properties().ok().map(|p| p.volume))?;
    Some(mass_g(volume, density_of(&doc.model)))
}

/// The mass in grams of everything an assembly shows. `None` when that of one part is not known.
pub fn assembly_mass(
    library: &mut Library,
    asm: &Assembly,
    base: &Path,
    depth: usize,
) -> Option<f64> {
    asm.occurrences
        .iter()
        .filter(|o| !o.suppressed && o.visible)
        .map(|o| component_mass(library, o, base, None, depth))
        .sum()
}
