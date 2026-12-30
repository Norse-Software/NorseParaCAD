#![allow(clippy::unwrap_used, clippy::expect_used)]
//! STEP written with a product structure (`products::StepWriter`): what is written
//! is read back by the kernel's own readers, product tree and plain shape, and
//! must hold the same solids, the same total volume, the names and the colours.

mod common;

use common::temp;
use sf_kernel::products::{self, StepUnit, StepWriter, Transform};
use sf_kernel::{Kind, Shape};

fn volume(s: &Shape) -> f64 {
    s.properties().unwrap().volume
}

/// A turn of 90 degrees about Z and a shift.
fn turned(shift: [f64; 3]) -> Transform {
    Transform {
        matrix: [0.0, -1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0],
        translation: shift,
        ..Transform::IDENTITY
    }
}

fn shifted(shift: [f64; 3]) -> Transform {
    Transform {
        translation: shift,
        ..Transform::IDENTITY
    }
}

fn near(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * a.abs().max(b.abs()).max(1.0)
}

/// Two parts, one placed twice: three instances, two products.
fn write_assembly(unit: StepUnit, name: &str) -> (std::path::PathBuf, f64) {
    sf_kernel::init();
    let plate = sf_kernel::box_shape(40.0, 30.0, 5.0, [0.0; 3], false).unwrap();
    let pin = sf_kernel::cylinder(4.0, 20.0, [0.0; 3], [0.0, 0.0, 1.0]).unwrap();
    let mut w = StepWriter::new().unwrap();
    let p = w.part(&plate, "Plate", "#c03020").unwrap();
    let q = w.part(&pin, "Pin", "#2060c0").unwrap();
    let top = w.assembly("Bracket").unwrap();
    w.component(top, p, &Transform::IDENTITY, "Plate:1")
        .unwrap();
    w.component(top, q, &shifted([10.0, 10.0, 5.0]), "Pin:1")
        .unwrap();
    w.component(top, q, &turned([30.0, 20.0, 5.0]), "Pin:2")
        .unwrap();
    let path = temp(name).join("bracket.step");
    w.write(&path, unit).unwrap();
    (path, volume(&plate) + 2.0 * volume(&pin))
}

#[test]
fn an_assembly_is_written_as_products_with_placements() {
    let (path, want) = write_assembly(StepUnit::Millimetre, "asm-mm");
    let (placements, _) = products::survey(&path);
    assert_eq!(
        placements, 3,
        "one NEXT_ASSEMBLY_USAGE_OCCURRENCE per instance"
    );

    let tree = products::read_products(&path).unwrap();
    assert_eq!(tree.roots.len(), 1);
    let top = &tree.products[tree.roots[0]];
    assert_eq!(top.name, "Bracket");
    assert_eq!(top.components.len(), 3);
    let names: Vec<&str> = top.components.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Plate:1", "Pin:1", "Pin:2"]);
    // the pin is one product placed twice
    assert_eq!(top.components[1].product, top.components[2].product);
    assert_eq!(tree.distinct_parts(tree.roots[0]).len(), 2);
    let pin = &tree.products[top.components[1].product];
    assert_eq!(pin.name, "Pin");
    assert_eq!(pin.colour, "#2060c0");
    assert_eq!(tree.products[top.components[0].product].colour, "#c03020");
    // the placement survives
    let t = top.components[2].placement;
    assert!(t.is_rigid());
    assert!(near(t.translation[0], 30.0, 1e-9) && near(t.translation[1], 20.0, 1e-9));
    assert!(near(t.matrix[1], -1.0, 1e-9) && near(t.matrix[3], 1.0, 1e-9));

    // read as one shape: three solids, the volume of all instances
    let whole = sf_kernel::io::read_step(&path).unwrap();
    assert_eq!(whole.count(Kind::Solid), 3);
    assert!(
        near(volume(&whole), want, 1e-6),
        "{} vs {want}",
        volume(&whole)
    );
}

#[test]
fn an_assembly_in_inches_reads_back_at_the_same_size() {
    let (path, want) = write_assembly(StepUnit::Inch, "asm-inch");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("INCH"), "the file says its unit");
    let whole = sf_kernel::io::read_step(&path).unwrap();
    assert_eq!(whole.count(Kind::Solid), 3);
    assert!(
        near(volume(&whole), want, 1e-6),
        "{} vs {want}",
        volume(&whole)
    );
}

#[test]
fn a_part_keeps_its_name_and_colour() {
    sf_kernel::init();
    let block = sf_kernel::box_shape(20.0, 20.0, 20.0, [0.0; 3], false).unwrap();
    let mut w = StepWriter::new().unwrap();
    w.part(&block, "Block", "#11aa55").unwrap();
    let path = temp("part-colour").join("block.step");
    w.write(&path, StepUnit::Millimetre).unwrap();
    let tree = products::read_products(&path).unwrap();
    let p = &tree.products[tree.roots[0]];
    assert_eq!(p.name, "Block");
    assert_eq!(p.colour, "#11aa55");
    assert!(near(volume(p.shape.as_ref().unwrap()), 8000.0, 1e-9));
}

#[test]
fn a_mirrored_placement_is_refused() {
    sf_kernel::init();
    let block = sf_kernel::box_shape(5.0, 5.0, 5.0, [0.0; 3], false).unwrap();
    let mut w = StepWriter::new().unwrap();
    let p = w.part(&block, "Block", "").unwrap();
    let top = w.assembly("Top").unwrap();
    let mirror = Transform {
        matrix: [-1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
        negative: true,
        ..Transform::IDENTITY
    };
    assert!(w.component(top, p, &mirror, "m").is_err());
    // a part is not an assembly
    assert!(w.component(p, p, &Transform::IDENTITY, "x").is_err());
}
