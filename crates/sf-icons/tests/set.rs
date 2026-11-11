#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The whole set: every icon draws something inside its grid, at the sizes a window uses, no two
//! look the same, and a light window and a dimmed state change colours without losing the shape.

use std::collections::HashMap;

use sf_icons::{Cmd, GRID, Icon, Origin, Palette, render, set};

/// What the ribbon, the tree, the view and the agent panel ask for.
const REQUIRED: &[&str] = &[
    "new",
    "open",
    "save",
    "undo",
    "redo",
    "sketch",
    "extrude",
    "revolve",
    "sweep",
    "loft",
    "box",
    "cylinder",
    "sphere",
    "cone",
    "torus",
    "hole",
    "fillet",
    "chamfer",
    "shell",
    "pattern",
    "pattern_circ",
    "mirror",
    "move",
    "plane",
    "import",
    "export",
    "delete",
    "edit",
    "suppress",
    "rollback",
    "update",
    "fit",
    "front",
    "top",
    "right",
    "iso",
    "shaded",
    "shaded_edges",
    "wireframe",
    "section",
    "ortho",
    "grid",
    "material",
    "appearance",
    "properties",
    "mass",
    "params",
    "rule",
    "code",
    "measure",
    "dimension",
    "project",
    "construction",
    "ellipse",
    "assembly",
    "place",
    "ground",
    "interference",
    "bom",
    "c3d_mate",
    "c3d_flush",
    "c3d_angle",
    "c3d_tangent",
    "c3d_insert",
    "drawing",
    "view_base",
    "view_projected",
    "view_section",
    "view_detail",
    "view_aux",
    "note",
    "balloon",
    "parts_list",
    "dim_angular",
    "dim_radius",
    "dim_diameter",
    "dim_ordinate",
    "export_pdf",
    "export_svg",
    "export_dxf",
    "export_png",
    "picture",
    "cam",
    "sheet",
    "tool",
    "nest",
    "toolpath",
    "gcode",
    "orbit",
    "pan",
    "zoom",
    "search",
    "eye",
    "eye_off",
    "lock",
    "agent",
    "stop",
    "allow",
    "refuse",
    "history",
    "flange",
    "hem",
    "bend",
    "unfold",
    "render",
    "stress",
    "animate",
    "weld",
    "settings",
    "help",
    "copy",
    "cut",
    "paste",
    "warning",
    "home",
    "file",
    "feature",
    "finish",
    "cancel",
    "select",
];

fn bounds(icon: &Icon) -> (f32, f32, f32, f32) {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for op in &icon.ops {
        let half = op.stroke.as_ref().map_or(0.0, |s| s.width / 2.0);
        for c in &op.path {
            let pts: Vec<(f32, f32)> = match *c {
                Cmd::Move(x, y) | Cmd::Line(x, y) => vec![(x, y)],
                Cmd::Cubic(_, _, _, _, x, y) => vec![(x, y)],
            };
            for (x, y) in pts {
                x0 = x0.min(x - half);
                y0 = y0.min(y - half);
                x1 = x1.max(x + half);
                y1 = y1.max(y + half);
            }
        }
    }
    (x0, y0, x1, y1)
}

fn ink(rgba: &[u8]) -> f64 {
    rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 40).count() as f64 / (rgba.len() / 4) as f64
}

#[test]
fn every_icon_the_windows_ask_for_exists() {
    let missing: Vec<&&str> = REQUIRED.iter().filter(|n| set().get(n).is_none()).collect();
    assert!(missing.is_empty(), "missing: {missing:?}");
}

#[test]
fn the_old_icons_are_all_there_and_the_new_ones_make_the_set_whole() {
    let old = set()
        .names()
        .filter(|n| set().origin(n) == Some(Origin::Old))
        .count();
    let new = set()
        .names()
        .filter(|n| set().origin(n) == Some(Origin::New))
        .count();
    println!("{old} old icons, {new} new, {} in all", set().len());
    assert_eq!(
        old,
        96 - set()
            .names()
            .filter(|n| set().origin(n) == Some(Origin::New) && ["box"].contains(n))
            .count()
    );
    assert!(new >= 55, "{new}");
}

#[test]
fn each_icon_stays_inside_its_grid_and_draws_a_sensible_amount() {
    for name in set().names() {
        let icon = set().get(name).unwrap();
        let (x0, y0, x1, y1) = bounds(icon);
        // an icon the old program drew may run off the grid and be cut there (as Qt cut it); a
        // new one stays inside
        if set().origin(name) == Some(Origin::New) {
            assert!(
                x0 >= 0.0 && y0 >= 0.0 && x1 <= GRID && y1 <= GRID,
                "{name}: {x0} {y0} {x1} {y1}"
            );
        }
        for size in [16u32, 24, 48] {
            let c = ink(&render(icon, size, &Palette::dark()));
            assert!(
                c > 0.03 && c < 0.8,
                "{name} at {size}: {c:.3} of the pixels"
            );
        }
    }
}

#[test]
fn the_new_icons_are_drawn_with_the_old_ones_line_weights_and_reach() {
    for name in set()
        .names()
        .filter(|n| set().origin(n) == Some(Origin::New))
    {
        let icon = set().get(name).unwrap();
        for op in &icon.ops {
            if let Some(s) = &op.stroke {
                assert!(
                    (0.9..=2.5).contains(&s.width),
                    "{name}: a line {} wide",
                    s.width
                );
            }
        }
        let (x0, y0, x1, y1) = bounds(icon);
        let (w, h) = (x1 - x0, y1 - y0);
        assert!(
            w.max(h) >= 15.0 && w.min(h) >= 6.0,
            "{name} is too small for its grid: {w} by {h}"
        );
    }
}

#[test]
fn no_two_icons_look_alike() {
    let mut seen: HashMap<Vec<u8>, &str> = HashMap::new();
    let mut twins = Vec::new();
    for name in set().names() {
        let px = render(set().get(name).unwrap(), 32, &Palette::dark());
        if let Some(other) = seen.insert(px, name) {
            twins.push((other, name));
        }
    }
    // the old set drew a few the same on purpose: a box, a feature in the tree and the shaded view are one block
    let allowed: &[(&str, &str)] = &[("box", "feature"), ("feature", "shaded")];
    let unexpected: Vec<_> = twins.iter().filter(|t| !allowed.contains(t)).collect();
    assert!(unexpected.is_empty(), "{unexpected:?}");
}

#[test]
fn a_light_window_changes_the_silver_and_a_dimmed_icon_is_the_same_shape_fainter() {
    let icon = set().get("assembly").unwrap();
    let dark = render(icon, 48, &Palette::dark());
    let light = render(icon, 48, &Palette::light());
    let dim = render(icon, 48, &Palette::dark().dimmed());
    // the same pixels carry ink in all three
    let covered = |v: &[u8]| {
        v.as_chunks::<4>()
            .0
            .iter()
            .map(|p| p[3] > 0)
            .collect::<Vec<_>>()
    };
    assert_eq!(covered(&dark), covered(&light));
    assert_eq!(covered(&dark), covered(&dim));
    // light: the bright silver outline is gone, replaced by something dark
    let brightest = |v: &[u8]| {
        v.as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] == 255)
            .map(|p| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]))
            .max()
            .unwrap()
    };
    assert!(
        brightest(&light) < brightest(&dark) - 150,
        "{} vs {}",
        brightest(&light),
        brightest(&dark)
    );
    // dimmed: less opaque, and grey
    let mean_alpha = |v: &[u8]| {
        v.as_chunks::<4>()
            .0
            .iter()
            .map(|p| f64::from(p[3]))
            .sum::<f64>()
            / (v.len() / 4) as f64
    };
    assert!(
        mean_alpha(&dim) < 0.6 * mean_alpha(&dark),
        "{} vs {}",
        mean_alpha(&dim),
        mean_alpha(&dark)
    );
    assert!(
        dim.as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] > 0)
            .all(|p| p[0] == p[1] && p[1] == p[2])
    );
}

#[test]
fn drawing_is_the_same_every_time_and_a_bigger_size_has_more_pixels_not_a_different_picture() {
    let icon = set().get("cam").unwrap();
    assert_eq!(
        render(icon, 40, &Palette::dark()),
        render(icon, 40, &Palette::dark())
    );
    let (small, big) = (
        render(icon, 24, &Palette::dark()),
        render(icon, 96, &Palette::dark()),
    );
    // the big one, shrunk by averaging 4 by 4, is near the small one
    let mut sum = 0.0;
    for y in 0..24usize {
        for x in 0..24usize {
            let mut a = 0.0;
            for dy in 0..4 {
                for dx in 0..4 {
                    a += f64::from(big[((y * 4 + dy) * 96 + x * 4 + dx) * 4 + 3]);
                }
            }
            sum += (a / 16.0 - f64::from(small[(y * 24 + x) * 4 + 3])).abs();
        }
    }
    assert!(sum / 576.0 < 12.0, "mean alpha difference {}", sum / 576.0);
}

#[test]
fn a_ring_has_a_hole_in_it() {
    // the torus is two ellipses, one in the other, filled between them (even-odd)
    let px = render(set().get("torus").unwrap(), 48, &Palette::dark());
    let alpha = |x: f32, y: f32| px[(((y * 2.0) as usize) * 48 + (x * 2.0) as usize) * 4 + 3];
    assert!(
        alpha(12.0, 12.5) < 30,
        "the hole is clear: {}",
        alpha(12.0, 12.5)
    );
    assert!(
        alpha(18.5, 12.5) > 80,
        "the ring is filled: {}",
        alpha(18.5, 12.5)
    );
}
