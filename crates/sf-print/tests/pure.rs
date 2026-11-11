#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The pure parts of print preparation, against values worked out by hand: rotations, laying
//! flat, the layout on the plate, the recipe's checks, the XML reader and a 3MF written and read
//! back without the geometry kernel.

use sf_print::model::{
    IDENTITY, Recipe, Role, apply, colour_text, from_angles, is_rotation, lay_flat, parse_colour,
    turn_onto,
};
use sf_print::place::place_all;
use sf_print::threemf::{self, ExportObject, SlotMaterial};
use sf_print::xml;
use sf_sculpt::export::Mesh;

fn close(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9)
}

/// A closed box from the origin, `a` x `b` x `c`, wound outwards.
fn box_mesh(a: f64, b: f64, c: f64) -> Mesh {
    let p = vec![
        [0.0, 0.0, 0.0],
        [a, 0.0, 0.0],
        [a, b, 0.0],
        [0.0, b, 0.0],
        [0.0, 0.0, c],
        [a, 0.0, c],
        [a, b, c],
        [0.0, b, c],
    ];
    let t = vec![
        [0, 2, 1],
        [0, 3, 2],
        [4, 5, 6],
        [4, 6, 7],
        [0, 1, 5],
        [0, 5, 4],
        [1, 2, 6],
        [1, 6, 5],
        [2, 3, 7],
        [2, 7, 6],
        [3, 0, 4],
        [3, 4, 7],
    ];
    Mesh::new(p, t)
}

#[test]
fn a_quarter_turn_about_each_axis_moves_the_axes_by_the_right_hand_rule() {
    // about X: Y goes to Z
    assert!(close(
        apply(&from_angles([90.0, 0.0, 0.0]), [0.0, 1.0, 0.0]),
        [0.0, 0.0, 1.0]
    ));
    // about Y: Z goes to X
    assert!(close(
        apply(&from_angles([0.0, 90.0, 0.0]), [0.0, 0.0, 1.0]),
        [1.0, 0.0, 0.0]
    ));
    // about Z: X goes to Y
    assert!(close(
        apply(&from_angles([0.0, 0.0, 90.0]), [1.0, 0.0, 0.0]),
        [0.0, 1.0, 0.0]
    ));
    // X first, then Z: Y -> Z (about X) -> Z (about Z leaves it)
    let r = from_angles([90.0, 0.0, 90.0]);
    assert!(close(apply(&r, [0.0, 1.0, 0.0]), [0.0, 0.0, 1.0]));
    // and X -> X (about X) -> Y (about Z)
    assert!(close(apply(&r, [1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]));
    assert!(is_rotation(&r));
}

#[test]
fn laying_flat_turns_the_face_normal_straight_down_and_opposite_directions_turn_half_round() {
    let n = [1.0, 2.0, 2.0];
    let r = lay_flat(&IDENTITY, n).unwrap();
    assert!(close(
        apply(&r, [1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0]),
        [0.0, 0.0, -1.0]
    ));
    assert!(is_rotation(&r));
    // after a turn, the face is found where the turn put it
    let turned = from_angles([30.0, 40.0, 50.0]);
    let r = lay_flat(&turned, [0.0, 0.0, 1.0]).unwrap();
    assert!(close(apply(&r, [0.0, 0.0, 1.0]), [0.0, 0.0, -1.0]));
    // up to down: half a turn, still a rotation
    let h = turn_onto([0.0, 0.0, 1.0], [0.0, 0.0, -1.0]);
    assert!(close(apply(&h, [0.0, 0.0, 1.0]), [0.0, 0.0, -1.0]));
    assert!(is_rotation(&h));
    // a face already down needs no turn
    assert_eq!(turn_onto([0.0, 0.0, -1.0], [0.0, 0.0, -1.0]), IDENTITY);
    assert!(lay_flat(&IDENTITY, [0.0, 0.0, 0.0]).is_none());
}

#[test]
fn a_body_rests_on_the_plate_with_its_footprint_where_it_is_placed() {
    let mut r = Recipe::default();
    let bodies = vec![("A".to_owned(), box_mesh(10.0, 20.0, 30.0))];
    // alone, the layout puts it in the middle of the 256 mm plate
    let p = place_all(&r, &bodies);
    assert_eq!(p.len(), 1);
    assert!(close(p[0].translation, [128.0 - 5.0, 128.0 - 10.0, 0.0]));
    assert!(close(p[0].min, [123.0, 118.0, 0.0]));
    assert!(close(p[0].max, [133.0, 138.0, 30.0]));
    // turned a quarter about X: (x, y, z) -> (x, -z, y), so 10 wide, 30 deep, 20 high
    {
        let b = r.plan_mut("A");
        b.rotation = from_angles([90.0, 0.0, 0.0]);
        b.at = Some([50.0, 60.0]);
    }
    let p = place_all(&r, &bodies);
    assert!(close(p[0].min, [45.0, 45.0, 0.0]));
    assert!(close(p[0].max, [55.0, 75.0, 20.0]));
    // the model corner (10, 20, 30) lands at (10, -30, 20) + t; t = (45 - 0, 45 + 30, 0)
    assert!(close(p[0].point([10.0, 20.0, 30.0]), [55.0, 45.0, 20.0]));
    // the 3MF transform does the same with row vectors
    let m = p[0].three_mf_transform();
    let q = [10.0, 20.0, 30.0];
    let row = [
        q[0] * m[0] + q[1] * m[3] + q[2] * m[6] + m[9],
        q[0] * m[1] + q[1] * m[4] + q[2] * m[7] + m[10],
        q[0] * m[2] + q[1] * m[5] + q[2] * m[8] + m[11],
    ];
    assert!(close(row, [55.0, 45.0, 20.0]));
}

#[test]
fn the_layout_lines_bodies_up_across_the_middle_with_a_gap_and_skips_left_out_ones() {
    let mut r = Recipe::default();
    r.plate.width = 200.0;
    r.plate.depth = 100.0;
    let bodies = vec![
        ("A".to_owned(), box_mesh(20.0, 10.0, 5.0)),
        ("B".to_owned(), box_mesh(40.0, 30.0, 5.0)),
        ("C".to_owned(), box_mesh(7.0, 7.0, 7.0)),
    ];
    r.plan_mut("C").include = false;
    let p = place_all(&r, &bodies);
    assert_eq!(p.len(), 2);
    // total 20 + 10 + 40 = 70, starting at 100 - 35 = 65
    assert!(close(p[0].min, [65.0, 45.0, 0.0]));
    assert!(close(p[1].min, [95.0, 35.0, 0.0]));
    assert!(close(p[1].max, [135.0, 65.0, 5.0]));
}

#[test]
fn the_recipe_refuses_bad_slots_colours_turns_and_twice_listed_bodies() {
    let mut r = Recipe::default();
    assert!(r.validate().is_ok());
    r.plan_mut("A").slot = 0;
    assert!(r.validate().is_err());
    r.plan_mut("A").slot = 17;
    assert!(r.validate().is_err());
    r.plan_mut("A").slot = 2;
    r.plan_mut("A").rotation = [[2.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    assert!(r.validate().is_err());
    // a mirror is not a turn
    r.plan_mut("A").rotation = [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    assert!(r.validate().is_err());
    r.plan_mut("A").rotation = IDENTITY;
    assert!(r.validate().is_ok());
    let dup = r.bodies[0].clone();
    r.bodies.push(dup);
    assert!(r.validate().is_err());
    r.bodies.pop();
    r.filaments[1].colour = "red".to_owned();
    assert!(r.validate().is_err());
    r.filaments[1].colour = "#d62828".to_owned();
    assert!(r.validate().is_ok());
    r.plate.width = 0.0;
    assert!(r.validate().is_err());
    assert_eq!(parse_colour("#D62828").unwrap(), [0xD6, 0x28, 0x28]);
    assert_eq!(parse_colour("00ff7f").unwrap(), [0, 255, 127]);
    assert!(parse_colour("#12345").is_err());
    assert_eq!(colour_text([0, 255, 127]), "#00FF7F");
    // the recipe round-trips through JSON to the bit
    let mut r = Recipe::default();
    r.plan_mut("A").rotation = from_angles([12.5, 33.3, 71.0]);
    r.plan_mut("A").at = Some([0.1 + 0.2, 77.7]);
    r.plan_mut("A").role = Role::Support;
    let back: Recipe = serde_json::from_value(serde_json::to_value(&r).unwrap()).unwrap();
    assert_eq!(back, r);
}

#[test]
fn xml_text_is_escaped_and_read_back() {
    let name = "A & B <\"quoted\"> 'x'";
    let doc = format!(
        "<?xml version=\"1.0\"?>\n<!-- c --><a k=\"{}\" j='1'><b/>{}</a>",
        xml::escape(name),
        xml::escape(name)
    );
    let ev = xml::events(&doc).unwrap();
    assert_eq!(ev[0].attr("k"), Some(name));
    assert_eq!(ev[0].attr("j"), Some("1"));
    assert!(matches!(&ev[1], xml::Event::Start { name, empty: true, .. } if name == "b"));
    assert_eq!(ev[2], xml::Event::Text(name.to_owned()));
    assert_eq!(xml::unescape("&#65;&#x42;"), "AB");
}

#[test]
fn a_3mf_written_with_two_objects_reads_back_with_names_slots_colours_roles_and_transforms() {
    let objects = vec![
        ExportObject {
            name: "Box & lid".to_owned(),
            role: Role::Model,
            slot: 1,
            colour: [1, 2, 3],
            mesh: box_mesh(10.0, 20.0, 30.0),
            transform: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 5.0, 6.0, 0.0],
            meta: vec![],
        },
        ExportObject {
            name: "Fin".to_owned(),
            role: Role::Support,
            slot: 3,
            colour: [0xD6, 0x28, 0x28],
            mesh: box_mesh(1.0, 2.0, 3.0),
            // a quarter turn about Z, written for row vectors: x -> y, y -> -x
            transform: [
                0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 100.0, 0.0, 0.0,
            ],
            meta: vec![],
        },
    ];
    let slots = vec![
        SlotMaterial {
            name: "Filament 1".to_owned(),
            colour: [1, 2, 3],
        },
        SlotMaterial {
            name: "Filament 2".to_owned(),
            colour: [9, 9, 9],
        },
        SlotMaterial {
            name: "Filament 3".to_owned(),
            colour: [0xD6, 0x28, 0x28],
        },
    ];
    let model = threemf::model_xml("plate", "Norse ParaCAD test", &slots, &objects).unwrap();
    let bytes = threemf::package(&model, &[]).unwrap();
    let back = threemf::read(&bytes).unwrap();
    assert_eq!(back.unit, "millimeter");
    assert_eq!(back.objects.len(), 2);
    assert_eq!(back.items.len(), 2);
    assert_eq!(back.materials[0].1.len(), 3);
    let o = &back.objects[0];
    assert_eq!(o.name, "Box & lid");
    assert_eq!(o.kind, "model");
    assert_eq!(back.material_of(o).unwrap().1, "#010203");
    assert_eq!(o.meta("paracad:role"), Some("model"));
    let fin = &back.objects[1];
    assert_eq!(back.material_of(fin).unwrap().0, "Filament 3");
    assert_eq!(back.material_of(fin).unwrap().1, "#D62828");
    assert_eq!(fin.meta("paracad:role"), Some("support"));
    assert_eq!(fin.meta("paracad:filament_slot"), Some("3"));
    // volumes by the divergence theorem, and the placed corner (1, 2, 3) -> (-2, 1, 3) + (100, 0, 0)
    let m0 = back.placed_mesh(&back.items[0]).unwrap();
    assert!((m0.signed_volume() - 6000.0).abs() < 1e-6);
    let m1 = back.placed_mesh(&back.items[1]).unwrap();
    assert!((m1.signed_volume() - 6.0).abs() < 1e-9);
    assert!(close(
        back.items[1].apply([1.0, 2.0, 3.0]),
        [98.0, 1.0, 3.0]
    ));
    // a slot past the list, an empty mesh and a bad point are refused
    let mut bad = objects.clone();
    bad[0].slot = 4;
    assert!(threemf::model_xml("p", "x", &slots, &bad).is_err());
    let mut bad = objects.clone();
    bad[0].mesh.points[0][0] = f64::NAN;
    assert!(threemf::model_xml("p", "x", &slots, &bad).is_err());
    let mut bad = objects;
    bad[1].mesh.triangles.clear();
    assert!(threemf::model_xml("p", "x", &slots, &bad).is_err());
    // and something that is not a 3MF is refused when read
    assert!(threemf::read(b"not a zip").is_err());
}
