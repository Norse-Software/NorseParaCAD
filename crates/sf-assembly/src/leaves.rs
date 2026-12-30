//! The parts of an assembly one by one, each where it stands, down through the sub-assemblies.
//!
//! A drawing's section cuts every part by itself, gives each a hatch of its own and leaves
//! fasteners whole, so it needs to know which body belongs to which part; the one shape a rebuild
//! makes does not say. A part is named by the ids of the components on the way down to it
//! (`3/2` is component 2 of the assembly placed as component 3), which stand when a component is
//! renamed, and by their names (`gearbox:1/bolt:2`) for a person.

use std::path::Path;

use sf_core::model::DocKind;
use sf_kernel::Shape;

use crate::library::{Library, MAX_NESTING, scope_of};
use crate::model::{Assembly, Occurrence};
use crate::placement::{V3, rotation_matrix};
use crate::rebuild::{Rebuild, component_path, label_of, placed_occurrence};
use crate::subasm::joint_values;
use crate::variants::{read_variant, variant_of};

/// The groups of the catalogue whose parts a drawing leaves whole when they are cut lengthwise.
pub const FASTENER_GROUPS: [&str; 5] = ["Bolts", "Screws", "Nuts", "Washers", "Pins"];

/// One part of an assembly, where it stands.
#[derive(Debug, Clone)]
pub struct Leaf {
    /// The ids of the components on the way down to it, with `/` between them.
    pub key: String,
    /// Their names, the same way.
    pub name: String,
    pub shape: Shape,
    /// A bolt, screw, nut, washer or pin the catalogue made.
    pub fastener: bool,
    /// Which way the part's own Z axis points; a catalogue fastener lies along it.
    pub axis: V3,
}

/// The parts found, and what could not be had, in the words a person reads.
#[derive(Debug, Clone, Default)]
pub struct Leaves {
    pub parts: Vec<Leaf>,
    pub problems: Vec<String>,
}

/// Whether a part's document is a fastener the catalogue made.
pub fn is_fastener(model: &serde_json::Map<String, serde_json::Value>) -> bool {
    sf_catalog::standard::identify(model).is_some_and(|s| {
        let group = sf_standards::fasteners::kind(&s.kind)
            .map(|k| k.group)
            .or_else(|| sf_standards::parts::kind(&s.kind).map(|k| k.group));
        group.is_some_and(|g| FASTENER_GROUPS.contains(&g))
    })
}

/// The parts of the assembly in a file, as one of its variants when one is named. A part file is
/// its own only part, with an empty key and name.
pub fn of_file(
    library: &mut Library,
    path: &Path,
    variant: Option<&str>,
) -> Result<Leaves, String> {
    let doc = read_variant(path, variant).map_err(|e| e.0)?;
    if doc.kind != DocKind::Assembly {
        let shape = library
            .shape_posed(path, 0, &serde_json::Map::new(), variant)
            .map_err(|e| e.0)?;
        return Ok(Leaves {
            parts: shape
                .map(|shape| Leaf {
                    key: String::new(),
                    name: String::new(),
                    shape,
                    fastener: is_fastener(&doc.model),
                    axis: [0.0, 0.0, 1.0],
                })
                .into_iter()
                .collect(),
            problems: vec![],
        });
    }
    let mut asm = Assembly::from_model(&doc.model);
    let base = path.parent().unwrap_or(Path::new("")).to_path_buf();
    let built = crate::rebuild::rebuild(&mut asm, &scope_of(&doc.model), &base, library, 0);
    Ok(of_components(library, &asm.occurrences, &built, &base, 0))
}

/// The parts of placed components. `built` holds their bodies (each in its own coordinates);
/// `components` says where each stands, which need not be where it was built (an exploded view).
pub fn of_components(
    library: &mut Library,
    components: &[Occurrence],
    built: &Rebuild,
    base: &Path,
    depth: usize,
) -> Leaves {
    let mut out = Leaves::default();
    for o in components.iter().filter(|o| !o.suppressed && o.visible) {
        let label = label_of(o);
        let state = built.state(o.id);
        let Some(body) = state.and_then(|s| s.shape.as_ref()) else {
            // (a file with nothing in it yet has no body and no error: there is nothing to miss)
            if let Some(e) = state.map(|s| &s.error).filter(|e| !e.is_empty()) {
                out.problems.push(format!("{label} is left out: {e}"));
            }
            continue;
        };
        let inside = below(library, o, body, base, depth);
        out.problems
            .extend(inside.problems.iter().map(|p| format!("{label}: {p}")));
        for part in inside.parts {
            match placed_occurrence(&part.shape, o) {
                Ok(shape) => out.parts.push(Leaf {
                    key: joined(&o.id.to_string(), &part.key),
                    name: joined(&label, &part.name),
                    shape,
                    fastener: part.fastener,
                    axis: turned(part.axis, o),
                }),
                Err(e) => out
                    .problems
                    .push(format!("{} is left out: {e}", joined(&label, &part.name))),
            }
        }
    }
    out
}

fn joined(above: &str, below: &str) -> String {
    if below.is_empty() {
        above.to_owned()
    } else {
        format!("{above}/{below}")
    }
}

/// A direction in a component's own coordinates, as it points where the component stands.
fn turned(v: V3, o: &Occurrence) -> V3 {
    let flips = o.reflect();
    let v = [0, 1, 2].map(|i| if flips[i] { -v[i] } else { v[i] });
    let m = rotation_matrix(o.placement.rotation);
    [0, 1, 2].map(|i| (0..3).map(|j| m[i][j] * v[j]).sum())
}

/// The parts of one component in its own coordinates: those of a sub-assembly, else itself.
fn below(library: &mut Library, o: &Occurrence, body: &Shape, base: &Path, depth: usize) -> Leaves {
    let whole = |fastener: bool| Leaves {
        parts: vec![Leaf {
            key: String::new(),
            name: String::new(),
            shape: body.clone(),
            fastener,
            axis: [0.0, 0.0, 1.0],
        }],
        problems: vec![],
    };
    let Some(path) = component_path(o, base) else {
        return whole(false);
    };
    let Ok(doc) = read_variant(&path, variant_of(o).as_deref()) else {
        return whole(false);
    };
    if doc.kind != DocKind::Assembly {
        return whole(is_fastener(&doc.model));
    }
    let mut sub = Assembly::from_model(&doc.model);
    if depth >= MAX_NESTING || crate::subasm::posed(&mut sub, &joint_values(o)).is_err() {
        return whole(false);
    }
    let inner = path.parent().unwrap_or(Path::new("")).to_path_buf();
    let built =
        crate::rebuild::rebuild(&mut sub, &scope_of(&doc.model), &inner, library, depth + 1);
    of_components(library, &sub.occurrences, &built, &inner, depth + 1)
}
