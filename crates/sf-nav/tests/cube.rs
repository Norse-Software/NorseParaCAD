#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The cube against the old program's own: its 26 facets, which of them is under each pixel,
//! and the sizes the facets have. The picks were measured on the old program's real OpenCASCADE
//! view with the cube in its corner (`oracle/cube_picks.json`).

use serde_json::Value;
use sf_nav::cube::*;

fn picks() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../oracle/cube_picks.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn v3(v: &Value) -> [f64; 3] {
    let a = v.as_array().unwrap();
    [0, 1, 2].map(|i| a[i].as_f64().unwrap())
}

#[test]
fn there_are_twenty_six_facets_named_as_the_old_program_names_them() {
    let all = facets();
    assert_eq!(all.len(), 26);
    let kinds = |k: Kind| all.iter().filter(|f| f.kind == k).count();
    assert_eq!(
        (kinds(Kind::Face), kinds(Kind::Edge), kinds(Kind::Corner)),
        (6, 12, 8)
    );
    let p = picks();
    let want: Vec<&str> = p["facets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    let mut ours: Vec<String> = all.iter().map(Facet::name).collect();
    ours.sort();
    assert_eq!(ours, want);
    // the words on the faces
    let label = |dir: [i8; 3]| all.iter().find(|f| f.dir == dir).unwrap().label;
    assert_eq!(label([0, -1, 0]), Some("FRONT"));
    assert_eq!(label([0, 1, 0]), Some("BACK"));
    assert_eq!(label([-1, 0, 0]), Some("LEFT"));
    assert_eq!(label([1, 0, 0]), Some("RIGHT"));
    assert_eq!(label([0, 0, 1]), Some("TOP"));
    assert_eq!(label([0, 0, -1]), Some("BOTTOM"));
    assert_eq!(label([1, 1, 0]), None);
}

#[test]
fn the_shapes_have_the_sizes_the_old_cube_has() {
    // size 64, the facets 9.6 off the box: a face is a 64 square at 41.6; an edge a strip
    // 13.58 wide and 64 long at 52.04; a corner a triangle in the corner
    let all = facets();
    let face = all.iter().find(|f| f.dir == [0, 0, 1]).unwrap();
    assert!(face.polygon.iter().all(|p| (p[2] - 41.6).abs() < 1e-9));
    let xs: Vec<f64> = face.polygon.iter().map(|p| p[0]).collect();
    assert!((xs.iter().cloned().fold(f64::MIN, f64::max) - 32.0).abs() < 1e-9);
    let edge = all.iter().find(|f| f.dir == [1, 0, 1]).unwrap();
    assert!((edge.offset() - 52.04).abs() < 0.01, "{}", edge.offset());
    let width = {
        let (a, b) = (edge.polygon[1], edge.polygon[2]);
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    };
    assert!((width - 13.58).abs() < 0.01, "{width}");
    let corner = all.iter().find(|f| f.dir == [1, 1, 1]).unwrap();
    assert_eq!(corner.polygon.len(), 3);
    assert!(corner.polygon.contains(&[41.6, 32.0, 32.0]));
}

#[test]
fn looking_straight_at_a_facet_picks_it_in_the_middle_of_the_cube() {
    let p = picks();
    let all = facets();
    let w = p["view"]["width"].as_f64().unwrap();
    let mut n = 0;
    for s in p["surveys"].as_array().unwrap() {
        let tag = s["tag"].as_str().unwrap();
        let Some(dir) = tag.strip_prefix("on_") else {
            continue;
        };
        let d: Vec<i8> = dir.split('_').map(|v| v.parse().unwrap()).collect();
        let seen = Seen::in_corner(v3(&s["toward"]), v3(&s["up"]), w);
        let at = seen.centre;
        let hit = seen.pick(&all, at[0], at[1]).map(|i| all[i].dir);
        assert_eq!(hit, Some([d[0], d[1], d[2]]), "{tag}");
        n += 1;
    }
    assert_eq!(n, 26);
}

#[test]
fn the_cubes_picks_agree_with_the_old_programs_on_nine_pixels_in_ten() {
    let p = picks();
    let all = facets();
    let w = p["view"]["width"].as_f64().unwrap();
    let names: Vec<&str> = p["facets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    let (mut total, mut same, mut missed, mut extra) = (0u32, 0u32, 0u32, 0u32);
    for s in p["surveys"].as_array().unwrap() {
        let seen = Seen::in_corner(v3(&s["toward"]), v3(&s["up"]), w);
        let o = s["origin"].as_array().unwrap();
        let (ox, oy) = (o[0].as_f64().unwrap(), o[1].as_f64().unwrap());
        let st = s["step"].as_f64().unwrap();
        for (j, row) in s["rows"].as_array().unwrap().iter().enumerate() {
            for (i, ch) in row.as_str().unwrap().chars().enumerate() {
                let want = (ch != '.').then(|| names[(ch as u8 - b'a') as usize]);
                let (x, y) = (
                    ox + -80.0 + i as f64 * st + 0.5,
                    oy - 80.0 + j as f64 * st + 0.5,
                );
                let got = seen.pick(&all, x, y).map(|k| all[k].name());
                total += 1;
                match (want, got.as_deref()) {
                    (None, None) => same += 1,
                    (Some(a), Some(b)) if a == b => same += 1,
                    (Some(_), None) => missed += 1,
                    (None, Some(_)) => extra += 1,
                    _ => {}
                }
            }
        }
    }
    let rate = f64::from(same) / f64::from(total);
    println!(
        "{total} pixels, {:.1} % the same, {missed} the old one found and this did not, {extra} the other way",
        rate * 100.0
    );
    assert!(rate > 0.90, "{rate}");
}

#[test]
fn a_unit_of_the_cube_is_two_over_root_three_pixels_and_the_middle_sits_in_the_corner() {
    let seen = Seen::in_corner([0.0, -1.0, 0.0], [0.0, 0.0, 1.0], 1143.0);
    assert_eq!(seen.centre, [1143.0 - 85.0, 85.0]);
    let (x, y, depth) = seen.project([32.0, -41.6, 32.0]);
    let k = 2.0 / 3f64.sqrt();
    assert!((x - (1058.0 + 32.0 * k)).abs() < 1e-9 && (y - (85.0 - 32.0 * k)).abs() < 1e-9);
    assert!((depth - -41.6 * -1.0).abs() < 1e-9, "{depth}");
}
