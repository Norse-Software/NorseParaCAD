#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Differential test (F2): STEP files read as assemblies, against the Python
//! reference.
//!
//! The files in `oracle/step` were made from geometry built here (no file from
//! another program is involved) with OpenCASCADE's document writer: nested
//! sub-assemblies, a part used in many places, instance names, colours on whole
//! parts and on single faces, parts with several solids, files with several top
//! products. The old reader says what structure it finds; the Rust reader must
//! find the same, product by product.

mod common;

use std::collections::BTreeMap;

use common::{close, fixture, root, temp};
use serde_json::Value;
use sf_kernel::products::{self, ProductTree, Transform};

fn path_in(dir: &str, name: &str) -> std::path::PathBuf {
    root().join("oracle").join(dir).join(name)
}

/// The products reachable from the roots, by key, as the old recording did.
fn reachable(tree: &ProductTree) -> BTreeMap<String, usize> {
    fn walk(tree: &ProductTree, i: usize, out: &mut BTreeMap<String, usize>) {
        let key = tree.products[i].key.to_string();
        if out.contains_key(&key) {
            return;
        }
        out.insert(key, i);
        for c in &tree.products[i].components {
            walk(tree, c.product, out);
        }
    }
    let mut out = BTreeMap::new();
    for &r in &tree.roots {
        walk(tree, r, &mut out);
    }
    out
}

fn nums(v: &Value) -> Vec<f64> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect()
}

fn same(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| close(*x, *y))
}

fn compare(label: &str, tree: &ProductTree, want: &Value, wrong: &mut Vec<String>) {
    let roots: Vec<i64> = tree.roots.iter().map(|&r| tree.products[r].key).collect();
    let want_roots: Vec<i64> = want["roots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k.as_i64().unwrap())
        .collect();
    if roots != want_roots {
        wrong.push(format!("{label}: roots {roots:?}, want {want_roots:?}"));
    }
    let got = reachable(tree);
    let want_products = want["products"].as_object().unwrap();
    if got.keys().collect::<Vec<_>>() != want_products.keys().collect::<Vec<_>>() {
        let mut keys: Vec<_> = want_products.keys().collect();
        let mut have: Vec<_> = got.keys().collect();
        keys.sort();
        have.sort();
        if keys != have {
            wrong.push(format!("{label}: products {have:?}, want {keys:?}"));
            return;
        }
    }
    for (key, w) in want_products {
        let p = &tree.products[got[key]];
        let at = |what: &str| format!("{label} product {key} ({}): {what}", p.name);
        if p.name != w["name"].as_str().unwrap() {
            wrong.push(at(&format!("name {:?}, want {}", p.name, w["name"])));
        }
        if p.colour != w["colour"].as_str().unwrap() {
            wrong.push(at(&format!("colour {:?}, want {}", p.colour, w["colour"])));
        }
        if tree.is_assembly(got[key]) != w["is_assembly"].as_bool().unwrap() {
            wrong.push(at("assembly or part"));
        }
        if let (Some(shape), Some(ws)) = (&p.shape, w.get("shape")) {
            let m = shape.properties().unwrap();
            let b = m.bbox.unwrap();
            let ok = close(m.volume, ws["volume"].as_f64().unwrap())
                && close(m.area, ws["area"].as_f64().unwrap())
                && m.faces as u64 == ws["faces"].as_u64().unwrap()
                && m.solids as u64 == ws["solids"].as_u64().unwrap()
                && same(&m.centre, &nums(&ws["centre"]))
                && same(&b.min, &nums(&ws["bbox_min"]))
                && same(&b.max, &nums(&ws["bbox_max"]));
            if !ok {
                wrong.push(at(&format!("shape {m:?} differs from {ws}")));
            }
        } else if p.shape.is_some() != w.get("shape").is_some() {
            wrong.push(at("has a shape, or should"));
        }
        let kids = w["children"].as_array().unwrap();
        if p.components.len() != kids.len() {
            wrong.push(at(&format!(
                "{} components, want {}",
                p.components.len(),
                kids.len()
            )));
            continue;
        }
        for (i, (c, wc)) in p.components.iter().zip(kids).enumerate() {
            let t = &c.placement;
            let ok = tree.products[c.product].key == wc["product"].as_i64().unwrap()
                && c.name == wc["name"].as_str().unwrap()
                && same(&t.matrix, &nums(&wc["matrix"]))
                && same(&t.translation, &nums(&wc["translation"]))
                && close(t.scale, wc["scale"].as_f64().unwrap())
                && t.negative == wc["negative"].as_bool().unwrap();
            if !ok {
                wrong.push(at(&format!(
                    "component {i} {:?} placed {t:?}, want {wc}",
                    c.name
                )));
            }
        }
    }
    for (top, keys) in want["distinct"].as_object().unwrap() {
        let root = tree
            .roots
            .iter()
            .copied()
            .find(|&r| tree.products[r].key.to_string() == *top)
            .unwrap();
        let got: Vec<i64> = tree
            .distinct_parts(root)
            .into_iter()
            .map(|i| tree.products[i].key)
            .collect();
        let want: Vec<i64> = keys
            .as_array()
            .unwrap()
            .iter()
            .map(|k| k.as_i64().unwrap())
            .collect();
        if got != want {
            wrong.push(format!("{label}: distinct parts {got:?}, want {want:?}"));
        }
    }
}

/// The old app's messages say DATUM where this one says Norse ParaCAD.
fn in_our_words(message: &str) -> String {
    message.replace("DATUM", "Norse ParaCAD")
}

#[test]
fn every_scenario_reads_as_the_python_reader_reads_it() {
    sf_kernel::init();
    let fx = fixture("step.json");
    let scenarios = fx["scenarios"].as_object().unwrap();
    assert_eq!(
        scenarios.len(),
        11,
        "the fixture changed size: read why before changing this"
    );
    let mut wrong = Vec::new();
    for (name, want) in scenarios {
        let result = products::read_products(&path_in("step", &format!("{name}.step")));
        match (want.get("ok"), result) {
            (Some(ok), Ok(tree)) => compare(name, &tree, ok, &mut wrong),
            (Some(_), Err(e)) => wrong.push(format!("{name}: failed with {e}")),
            (None, Ok(_)) => wrong.push(format!(
                "{name}: worked, the reference failed with {}",
                want["error"]
            )),
            (None, Err(e)) => {
                if e.0 != in_our_words(want["error"].as_str().unwrap()) {
                    wrong.push(format!("{name}: error {:?}, want {}", e.0, want["error"]));
                }
            }
        }
        let (placements, solids) = products::survey(&path_in("step", &format!("{name}.step")));
        let w = nums(&want["survey"]);
        if placements as f64 != w[0] || solids as f64 != w[1] {
            wrong.push(format!(
                "{name}: survey ({placements}, {solids}), want {:?}",
                want["survey"]
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn other_files_and_bad_files_give_what_the_python_reader_gives() {
    sf_kernel::init();
    let fx = fixture("step.json");
    let dir = temp("others");
    let mut wrong = Vec::new();
    for (name, want) in fx["others"].as_object().unwrap() {
        let path = match name.as_str() {
            "junk.step" | "empty.step" => path_in("step", name),
            "missing.step" => dir.join("nothing.step"),
            "missing.brep" => dir.join("nothing.brep"),
            "a.dxf" => {
                std::fs::write(dir.join("a.dxf"), "x").unwrap();
                dir.join("a.dxf")
            }
            other => root().join("oracle").join(other),
        };
        match (want.get("ok"), products::read_products(&path)) {
            (Some(ok), Ok(tree)) => compare(name, &tree, ok, &mut wrong),
            (Some(_), Err(e)) => wrong.push(format!("{name}: failed with {e}")),
            (None, Ok(_)) => wrong.push(format!(
                "{name}: worked, the reference failed with {}",
                want["error"]
            )),
            (None, Err(e)) => {
                let w = want["error"].as_str().unwrap();
                // a missing file names its path, which differs from machine to machine
                let ok = if w.starts_with("file not found: ") {
                    e.0.starts_with("file not found: ")
                } else {
                    e.0 == in_our_words(w)
                };
                if !ok {
                    wrong.push(format!("{name}: error {:?}, want {w:?}", e.0));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn names_are_made_the_way_the_python_app_made_them() {
    let fx = fixture("step.json");
    let mut wrong = Vec::new();
    for (input, want) in fx["file_name"].as_object().unwrap() {
        let got = products::file_name(input);
        if got != want.as_str().unwrap() {
            wrong.push(format!("file_name({input:?}) = {got:?}, want {want}"));
        }
    }
    for (input, want) in fx["stem"].as_object().unwrap() {
        let got = products::stem(input);
        if got != want.as_str().unwrap() {
            wrong.push(format!("stem({input:?}) = {got:?}, want {want}"));
        }
    }
    for (input, want) in fx["strip_origin"].as_object().unwrap() {
        let got = products::strip_origin(input);
        if got != want.as_str().unwrap() {
            wrong.push(format!("strip_origin({input:?}) = {got:?}, want {want}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

fn transform_from(v: &Value) -> Transform {
    let m = nums(&v["matrix"]);
    let t = nums(&v["translation"]);
    Transform {
        matrix: [m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7], m[8]],
        translation: [t[0], t[1], t[2]],
        scale: v["scale"].as_f64().unwrap(),
        negative: v["negative"].as_bool().unwrap(),
    }
}

#[test]
fn only_a_position_and_a_rotation_counts_as_rigid() {
    let fx = fixture("step.json");
    for (name, v) in fx["rigid"].as_object().unwrap() {
        assert_eq!(
            transform_from(v).is_rigid(),
            v["is_rigid"].as_bool().unwrap(),
            "{name}"
        );
    }
}

#[test]
fn a_mirrored_placement_is_baked_into_a_mirrored_copy() {
    sf_kernel::init();
    let fx = fixture("step.json");
    let mirror = transform_from(&fx["rigid"]["mirror"]);
    assert!(!mirror.is_rigid());
    let part = sf_kernel::box_shape(10.0, 20.0, 30.0, [5.0, 5.0, 5.0], false).unwrap();
    let copy = products::mirrored_copy(&part, &mirror).unwrap();
    let (a, b) = (part.properties().unwrap(), copy.properties().unwrap());
    assert!(
        close(a.volume, b.volume) && close(a.area, b.area),
        "{a:?} vs {b:?}"
    );
    // the box stood at x 5..15 and the mirror is in the plane x = 0
    assert!(
        close(b.centre[0], -a.centre[0])
            && close(b.centre[1], a.centre[1])
            && close(b.centre[2], a.centre[2]),
        "{:?}",
        b.centre
    );
    assert_eq!(b.solids, 1);
    // a rigid placement moves it without mirroring
    let moved = products::mirrored_copy(
        &part,
        &Transform {
            translation: [100.0, 0.0, 0.0],
            ..Transform::IDENTITY
        },
    )
    .unwrap();
    assert!(close(
        moved.properties().unwrap().centre[0],
        a.centre[0] + 100.0
    ));
}

#[test]
fn a_part_used_many_times_is_one_product() {
    sf_kernel::init();
    let tree = products::read_products(&path_in("step", "bracket.step")).unwrap();
    let top = tree.roots[0];
    let names: Vec<(&str, usize)> = tree.products[top]
        .components
        .iter()
        .map(|c| (c.name.as_str(), c.product))
        .collect();
    assert_eq!(names.len(), 6);
    let bolts: Vec<usize> = names
        .iter()
        .filter(|(n, _)| n.starts_with("Bolt"))
        .map(|(_, p)| *p)
        .collect();
    assert_eq!(bolts.len(), 3);
    assert!(
        bolts.iter().all(|&b| b == bolts[0]),
        "three bolts must be one stored part"
    );
    let hinges: Vec<usize> = names
        .iter()
        .filter(|(n, _)| n.starts_with("Hinge"))
        .map(|(_, p)| *p)
        .collect();
    assert_eq!(
        hinges[0], hinges[1],
        "a sub-assembly used twice is one product"
    );
    assert!(tree.is_assembly(hinges[0]));
    // 6 products in the file: the top, the plate, the bolt, the hinge, the pin, the leaf
    assert_eq!(reachable(&tree).len(), 6);
    assert_eq!(
        tree.distinct_parts(top).len(),
        4,
        "plate, bolt, pin and leaf"
    );
    // the two leaves share a part but are placed differently
    let hinge = &tree.products[hinges[0]];
    assert_eq!(hinge.components[1].product, hinge.components[2].product);
    assert_ne!(hinge.components[1].placement, hinge.components[2].placement);
    assert!(hinge.components.iter().all(|c| c.placement.is_rigid()));
}

#[test]
fn a_part_with_several_solids_becomes_numbered_bodies() {
    sf_kernel::init();
    let tree = products::read_products(&path_in("step", "multi_solid_twelve.step")).unwrap();
    let top = &tree.products[tree.roots[0]];
    assert_eq!(top.name, "Shelf");
    assert!(top.shape.is_none() && top.components.len() == 12);
    let names: Vec<&str> = top.components.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names[0], "Shelf Body 01");
    assert_eq!(names[11], "Shelf Body 12");
    for c in &top.components {
        let part = &tree.products[c.product];
        assert_eq!(
            part.shape.as_ref().unwrap().count(sf_kernel::Kind::Solid),
            1
        );
        assert!(part.key < 0, "split parts get their own negative keys");
        assert_eq!(c.placement, Transform::IDENTITY);
    }
}

#[test]
fn many_threads_can_read_assemblies_at_once() {
    sf_kernel::init();
    let handles: Vec<_> = (0..8)
        .map(|_| {
            std::thread::spawn(|| {
                for name in ["bracket", "two_roots", "face_colours", "multi_solid"] {
                    let tree =
                        products::read_products(&path_in("step", &format!("{name}.step"))).unwrap();
                    assert!(!tree.roots.is_empty());
                }
            })
        })
        .collect();
    for h in handles {
        h.join().expect("a thread failed");
    }
}
