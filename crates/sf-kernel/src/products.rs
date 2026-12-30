//! A STEP file read as an assembly.
//!
//! A STEP file from another program is usually an assembly, even when it is
//! called a part: which parts are used where and how many times, their names
//! and their colours are all in it. Reading it as one solid throws that away.
//! Here the file becomes a tree of products: every distinct part once, however
//! many times it is placed, and every sub-assembly with its placements.
//!
//! A file with no product structure, or an IGES or BREP file, becomes a product
//! per solid. A part that holds several solids is an assembly of those solids.
//!
//! Reading is [`read_products`]; turning the tree into Norse ParaCAD documents
//! is the assembly module's job. The writing half is [`StepWriter`]: parts with
//! names and colours, and assemblies that place them, as a STEP product
//! structure (NEXT_ASSEMBLY_USAGE_OCCURRENCE with a placement per instance).

use std::path::Path;

use crate::error::KernelError;
use crate::ffi;
use crate::io;
use crate::shape::{Kind, Shape};

/// A placement. OpenCASCADE reports it as a 3 x 3 matrix (with any scale in
/// it), a translation and a scale; a negative scale means the placement
/// mirrors the part.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    /// Row by row.
    pub matrix: [f64; 9],
    pub translation: [f64; 3],
    pub scale: f64,
    pub negative: bool,
}

impl Transform {
    pub const IDENTITY: Transform = Transform {
        matrix: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
        translation: [0.0; 3],
        scale: 1.0,
        negative: false,
    };

    /// A position and a rotation only: no mirroring and no scaling. Only such a
    /// placement can be a Norse ParaCAD component placement.
    pub fn is_rigid(&self) -> bool {
        !self.negative && (self.scale - 1.0).abs() < 1e-9
    }
}

/// One placement of a product inside an assembly.
#[derive(Debug, Clone, PartialEq)]
pub struct Component {
    /// Index into [`ProductTree::products`].
    pub product: usize,
    pub placement: Transform,
    /// The instance's own name, or the product's name when it has none.
    pub name: String,
}

/// A part (it has a shape) or an assembly (it has components).
#[derive(Debug, Clone)]
pub struct Product {
    /// Identifies the product inside its file. Parts made by splitting a
    /// multi-solid part get negative keys.
    pub key: i64,
    pub name: String,
    /// `#rrggbb`, or empty when nothing is painted.
    pub colour: String,
    pub shape: Option<Shape>,
    pub components: Vec<Component>,
}

/// The products of a file. A product used in several places is one entry.
#[derive(Debug, Clone)]
pub struct ProductTree {
    pub products: Vec<Product>,
    /// The top-level products.
    pub roots: Vec<usize>,
}

impl ProductTree {
    pub fn is_assembly(&self, product: usize) -> bool {
        self.products[product].shape.is_none()
    }

    /// The distinct parts under an assembly, first met first.
    pub fn distinct_parts(&self, top: usize) -> Vec<usize> {
        fn walk(tree: &ProductTree, node: usize, seen: &mut Vec<usize>) {
            for c in &tree.products[node].components {
                if tree.is_assembly(c.product) {
                    walk(tree, c.product, seen);
                } else if !seen
                    .iter()
                    .any(|&s| tree.products[s].key == tree.products[c.product].key)
                {
                    seen.push(c.product);
                }
            }
        }
        let mut seen = Vec::new();
        walk(self, top, &mut seen);
        seen
    }

    fn push_part(&mut self, key: i64, name: &str, shape: Shape, colour: &str) -> usize {
        self.products.push(Product {
            key,
            name: name.to_owned(),
            colour: colour.to_owned(),
            shape: Some(shape),
            components: vec![],
        });
        self.products.len() - 1
    }

    /// A part that holds more than one solid is an assembly of those solids,
    /// which is how anybody would want to work with it: "Rack Body 1",
    /// "Rack Body 2", and so on, the numbers padded to the same width.
    fn split_solids(
        &mut self,
        name: &str,
        shape: Shape,
        key: i64,
        colour: &str,
    ) -> Result<usize, KernelError> {
        let solids = shape.solids()?;
        if solids.len() <= 1 {
            return Ok(self.push_part(key, name, shape, colour));
        }
        let width = solids.len().to_string().len();
        let mut components = Vec::new();
        for (i, solid) in solids.into_iter().enumerate() {
            let n = i as i64 + 1;
            let part_name = format!("{name} Body {n:0width$}");
            let part = self.push_part(-(key * 100_000 + n), &part_name, solid, colour);
            components.push(Component {
                product: part,
                placement: Transform::IDENTITY,
                name: part_name,
            });
        }
        self.products.push(Product {
            key,
            name: name.to_owned(),
            colour: String::new(),
            shape: None,
            components,
        });
        Ok(self.products.len() - 1)
    }
}

/// Read a file as a tree of products. STEP files are read through their product
/// structure; anything else (IGES, BREP) becomes one product, or one per solid.
pub fn read_products(path: &Path) -> Result<ProductTree, KernelError> {
    let ext = path
        .extension()
        .map_or_else(String::new, |e| e.to_string_lossy().to_lowercase());
    if ext == "step" || ext == "stp" {
        return read_step_tree(path);
    }
    let shape = io::read_shape(path)?;
    let mut tree = ProductTree {
        products: vec![],
        roots: vec![],
    };
    let top = tree.split_solids(&stem(&path.to_string_lossy()), shape, 1, "")?;
    tree.roots.push(top);
    Ok(tree)
}

fn read_step_tree(path: &Path) -> Result<ProductTree, KernelError> {
    let text = path
        .to_str()
        .ok_or_else(|| KernelError("the path is not valid text".to_owned()))?;
    let base = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    // STEP translators keep global state and take turns (see `io.rs`), with
    // the plain reader and writer too
    let model = io::one_at_a_time(|| ffi::read_step_model(text))?;
    let model = model
        .as_ref()
        .ok_or_else(|| KernelError("the STEP reader gave nothing".to_owned()))?;

    let mut tree = ProductTree {
        products: vec![],
        roots: vec![],
    };
    for i in 0..ffi::model_product_count(model) {
        let p = ffi::model_product(model, i);
        let shape = if p.is_assembly {
            None
        } else {
            Some(Shape::from_ptr(ffi::model_shape(model, i)?))
        };
        tree.products.push(Product {
            key: p.key,
            name: p.name,
            colour: p.colour,
            shape,
            components: vec![],
        });
    }
    for i in 0..ffi::model_child_count(model) {
        let c = ffi::model_child(model, i);
        tree.products[c.parent].components.push(Component {
            product: c.product,
            placement: Transform {
                matrix: c.matrix,
                translation: c.translation,
                scale: c.scale,
                negative: c.negative,
            },
            name: c.name,
        });
    }

    // only what holds geometry: an assembly, or a part with faces
    let roots: Vec<usize> = ffi::model_roots(model)
        .into_iter()
        .filter(|&r| {
            tree.is_assembly(r)
                || tree.products[r]
                    .shape
                    .as_ref()
                    .is_some_and(|s| s.count(Kind::Face) > 0)
        })
        .collect();
    if roots.is_empty() {
        return Err(KernelError(format!("{base} has no geometry in it")));
    }
    // a file that is one part with many solids in it is an assembly of those solids
    for r in roots {
        if tree.is_assembly(r) {
            tree.roots.push(r);
        } else {
            let (key, name, colour, shape) = {
                let p = &tree.products[r];
                (
                    p.key,
                    p.name.clone(),
                    p.colour.clone(),
                    p.shape.clone().expect("a part has a shape"),
                )
            };
            let top = tree.split_solids(&name, shape, key, &colour)?;
            tree.roots.push(top);
        }
    }
    Ok(tree)
}

/// How many placements and solids a STEP file declares, without translating it:
/// a glance at the text, to decide whether to offer an assembly before spending
/// the seconds a real read takes. `(0, 0)` for anything that is not STEP.
pub fn survey(path: &Path) -> (usize, usize) {
    let ext = path
        .extension()
        .map_or_else(String::new, |e| e.to_string_lossy().to_lowercase());
    if ext != "step" && ext != "stp" {
        return (0, 0);
    }
    let Ok(bytes) = std::fs::read(path) else {
        return (0, 0);
    };
    let text: String = bytes.iter().map(|&b| b as char).collect();
    let (mut placements, mut solids) = (0, 0);
    for line in text.lines() {
        if line.contains("NEXT_ASSEMBLY_USAGE_OCCURRENCE") {
            placements += 1;
        }
        if line.contains("MANIFOLD_SOLID_BREP") || line.contains("BREP_WITH_VOIDS") {
            solids += 1;
        }
    }
    (placements, solids)
}

/// A copy of a part moved by a placement that may mirror it. A mirrored
/// placement cannot be a position and a rotation, so the part is mirrored into
/// a copy of its own instead.
pub fn mirrored_copy(shape: &Shape, placement: &Transform) -> Result<Shape, KernelError> {
    Ok(Shape::from_ptr(ffi::transformed_copy(
        shape.raw(),
        &placement.matrix,
        &placement.translation,
    )?))
}

// ------------------------------------------------------------------- names

/// The name a file is called for what it holds: without folder and extension,
/// and without the extra suffix an export carries to say which program's file
/// it came from ("Dryer.prt.step" is called "Dryer").
pub fn stem(path: &str) -> String {
    let base = path.rsplit(['/', '\\']).next().unwrap_or(path);
    // like os.path.splitext: leading dots belong to the name
    let lead = base.len() - base.trim_start_matches('.').len();
    let stem = match base[lead..].rfind('.') {
        Some(i) => &base[..lead + i],
        None => base,
    };
    for tail in [".ipt", ".iam", ".sldprt", ".sldasm", ".prt", ".asm"] {
        if stem.to_lowercase().ends_with(tail) {
            return stem[..stem.len() - tail.len()].to_owned();
        }
    }
    stem.to_owned()
}

/// A product name with a trailing source-file suffix removed.
pub fn strip_origin(name: &str) -> String {
    for tail in [".ipt", ".iam"] {
        if name.to_lowercase().ends_with(tail) {
            return name[..name.len() - tail.len()].to_owned();
        }
    }
    name.to_owned()
}

/// A product name made safe to be a file name on any system.
pub fn file_name(name: &str) -> String {
    let replaced: String = name
        .chars()
        .map(|c| {
            if "<>:\"/\\|?*".contains(c) || (c as u32) < 0x20 {
                '_'
            } else {
                c
            }
        })
        .collect();
    let text = replaced.trim().trim_end_matches('.');
    if text.is_empty() {
        return "Part".to_owned();
    }
    let lower = text.to_lowercase();
    let reserved = ["con", "prn", "aux", "nul"].contains(&lower.as_str())
        || (1..=9).any(|i| lower == format!("com{i}") || lower == format!("lpt{i}"));
    let text = if reserved {
        format!("_{text}")
    } else {
        text.to_owned()
    };
    text.chars().take(100).collect()
}

// ------------------------------------------------------------------- writing

/// The length unit a STEP file is written in. The shapes are millimetres; the
/// writer converts, and a reader converts back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StepUnit {
    #[default]
    Millimetre,
    Inch,
}

/// A STEP file built up product by product, then written once: parts (a shape
/// each, with a name and a colour), assemblies, and the placements of parts and
/// assemblies inside assemblies. A product placed several times is written once.
pub struct StepWriter {
    out: cxx::UniquePtr<ffi::StepOut>,
}

impl StepWriter {
    pub fn new() -> Result<StepWriter, KernelError> {
        Ok(StepWriter {
            out: ffi::step_out_new()?,
        })
    }

    fn out(&mut self) -> Result<std::pin::Pin<&mut ffi::StepOut>, KernelError> {
        self.out
            .as_mut()
            .ok_or_else(|| KernelError("the STEP document was not started".to_owned()))
    }

    /// A part: one shape (a solid, or a compound of several). `colour` is
    /// `#rrggbb` or empty. Returns the product's number.
    pub fn part(&mut self, shape: &Shape, name: &str, colour: &str) -> Result<usize, KernelError> {
        Ok(ffi::step_out_part(self.out()?, shape.raw(), name, colour)?)
    }

    /// An empty assembly; fill it with [`StepWriter::component`].
    pub fn assembly(&mut self, name: &str) -> Result<usize, KernelError> {
        Ok(ffi::step_out_assembly(self.out()?, name)?)
    }

    /// Place `product` in `assembly`. The placement must be rigid (no mirror,
    /// no scale): a mirrored instance is a mirrored copy, its own part.
    pub fn component(
        &mut self,
        assembly: usize,
        product: usize,
        placement: &Transform,
        name: &str,
    ) -> Result<(), KernelError> {
        if !placement.is_rigid() {
            return Err(KernelError(
                "a STEP placement is a rotation and a shift only".to_owned(),
            ));
        }
        Ok(ffi::step_out_component(
            self.out()?,
            assembly,
            product,
            &placement.matrix,
            &placement.translation,
            name,
        )?)
    }

    /// Write the file (AP214, names and colours, in `unit`).
    pub fn write(&self, path: &Path, unit: StepUnit) -> Result<(), KernelError> {
        let text = path
            .to_str()
            .ok_or_else(|| KernelError("the path is not valid text".to_owned()))?;
        let out = self
            .out
            .as_ref()
            .ok_or_else(|| KernelError("the STEP document was not started".to_owned()))?;
        Ok(io::one_at_a_time(|| {
            ffi::step_out_write(out, text, unit == StepUnit::Inch)
        })?)
    }
}
