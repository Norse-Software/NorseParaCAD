#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The house set: every id has both masters in every style, every picture parses and inks a
//! sensible amount at the sizes a window uses, the master is chosen by physical pixels, the
//! pictures are white masks drawn the same every time, the strengths are parameters, and every
//! icon name of the program either maps to a house id or is listed as keeping its old drawing.

use std::collections::BTreeSet;
use std::path::Path;

use sf_icons::house::{
    self, ALIASES, DRAWN_FALLBACK, DRAWN_FALLBACK_REUSE, Grid, Source, Strength, Style,
};

#[test]
fn the_set_has_the_72_icons_of_the_first_batch_with_both_masters_in_every_style() {
    let ids: Vec<&str> = house::ids().collect();
    assert_eq!(ids.len(), 72, "{ids:?}");
    let unique: BTreeSet<&str> = ids.iter().copied().collect();
    assert_eq!(unique.len(), ids.len(), "an id twice");
    for id in &ids {
        assert!(
            id.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
            "{id} is not kebab-case"
        );
        for grid in [Grid::G16, Grid::G24] {
            for style in Style::ALL {
                let text = house::svg(id, grid, style).unwrap();
                let side = grid.side();
                assert!(
                    text.contains(&format!("viewBox=\"0 0 {side} {side}\"")),
                    "{id} {grid:?} {style:?}"
                );
                assert!(text.contains("currentColor"), "{id} {grid:?} {style:?}");
            }
        }
    }
    assert!(house::svg("no-such-icon", Grid::G24, Style::Mono).is_none());
    assert!(house::info("no-such-icon").is_none());
}

#[test]
fn the_stroke_is_2_on_the_24_grid_and_1_5_on_the_16_grid() {
    for id in house::ids() {
        assert!(
            house::svg(id, Grid::G24, Style::Mono)
                .unwrap()
                .contains("stroke-width=\"2\""),
            "{id}"
        );
        assert!(
            house::svg(id, Grid::G16, Style::Mono)
                .unwrap()
                .contains("stroke-width=\"1.5\""),
            "{id}"
        );
    }
}

#[test]
fn the_master_is_chosen_by_physical_pixels() {
    assert_eq!(Grid::for_pixels(16), Grid::G16);
    assert_eq!(Grid::for_pixels(17), Grid::G16);
    assert_eq!(Grid::for_pixels(18), Grid::G16);
    assert_eq!(Grid::for_pixels(19), Grid::G24);
    assert_eq!(Grid::for_pixels(24), Grid::G24);
    assert_eq!(Grid::for_pixels(48), Grid::G24);
    // 16 points at 125 % are 20 pixels: the large master
    let m = house::rasterise("extrude", Style::Mono, 20, Strength::DARK).unwrap();
    assert_eq!(m.grid, Grid::G24);
    let m = house::rasterise("extrude", Style::Mono, 17, Strength::DARK).unwrap();
    assert_eq!(m.grid, Grid::G16);
    assert_eq!(m.side, 17);
    assert_eq!(m.rgba.len(), 17 * 17 * 4);
}

#[test]
fn every_icon_rasterises_at_16_20_24_and_32_pixels_with_a_sensible_amount_of_ink() {
    for id in house::ids() {
        for px in [16u32, 20, 24, 32] {
            for style in [Style::Mono, Style::Active, Style::Duo] {
                let m = house::rasterise(id, style, px, Strength::DARK).unwrap();
                let ink = m.ink();
                // the reference pack's own bounds: between 1/25 and 3/4 of the pixels
                assert!(
                    (0.04..0.75).contains(&ink),
                    "{id} {style:?} at {px}: {ink:.3} of the pixels"
                );
            }
            let mark = house::rasterise(id, Style::AccentMark, px, Strength::DARK).unwrap();
            if house::has_mark(id, Grid::for_pixels(px)) {
                assert!(mark.ink() > 0.01, "{id} at {px}: no accented part drawn");
            } else {
                assert_eq!(
                    mark.coverage(),
                    0.0,
                    "{id} at {px}: an accent without a subject"
                );
            }
        }
    }
}

#[test]
fn a_picture_is_a_white_mask_and_is_drawn_the_same_every_time() {
    for id in house::ids() {
        let a = house::rasterise(id, Style::Mono, 24, Strength::DARK).unwrap();
        let b = house::rasterise(id, Style::Mono, 24, Strength::DARK).unwrap();
        assert_eq!(a, b, "{id}");
        assert!(
            a.rgba.as_chunks::<4>().0.iter().all(|p| p[..3] == [255; 3]),
            "{id}: not white"
        );
        // and the cache hands out the same pixels
        let c = house::mask(id, Style::Mono, 24, Strength::DARK).unwrap();
        assert_eq!(*c, a, "{id}");
    }
}

#[test]
fn the_cache_keeps_a_picture_per_id_style_size_and_strength() {
    let a = house::mask("fillet", Style::Mono, 33, Strength::DARK).unwrap();
    let b = house::mask("fillet", Style::Mono, 33, Strength::DARK).unwrap();
    assert!(std::sync::Arc::ptr_eq(&a, &b), "drawn twice");
    let c = house::mask("fillet", Style::Mono, 33, Strength::LIGHT).unwrap();
    assert!(!std::sync::Arc::ptr_eq(&a, &c));
    let d = house::mask("fillet", Style::Active, 33, Strength::DARK).unwrap();
    assert_ne!(*a, *d);
    assert!(house::cached() >= 3);
    assert!(house::mask("no-such-icon", Style::Mono, 33, Strength::DARK).is_none());
}

#[test]
fn the_active_form_has_more_ink_than_the_outline_for_an_icon_with_a_body() {
    // icons whose active form knocks out more (a hole, a bore) than filling the body adds
    const KNOCKED: &[&str] = &[
        "hole",
        "explode",
        "section-view",
        "print-bed",
        "tool",
        "bolt",
    ];
    let mut checked = 0;
    let mut less = Vec::new();
    for id in house::ids().filter(|id| house::info(id).unwrap().body) {
        let mono = house::rasterise(id, Style::Mono, 32, Strength::DARK).unwrap();
        let active = house::rasterise(id, Style::Active, 32, Strength::DARK).unwrap();
        let duo = house::rasterise(id, Style::Duo, 32, Strength::DARK).unwrap();
        assert_ne!(active, mono, "{id}: the active form is the outline");
        if active.coverage() <= mono.coverage() {
            less.push(id);
        }
        assert!(duo.coverage() > mono.coverage(), "{id}: duo is not filled");
        checked += 1;
    }
    assert_eq!(
        less, KNOCKED,
        "icons whose active form has less ink than mono"
    );
    assert!(checked >= 20, "{checked} icons with a body");
}

#[test]
fn the_secondary_and_faint_strengths_are_parameters() {
    // extrude has a secondary part (the inner edges of the block, 50 % in the file)
    let text = house::svg("extrude", Grid::G24, Style::Mono).unwrap();
    assert!(text.contains("stroke-opacity=\"0.5\""));
    let light = house::prepared(text, Style::Mono, Strength::LIGHT);
    assert!(light.contains("stroke-opacity=\"0.6\""), "{light}");
    assert!(!light.contains("stroke-opacity=\"0.5\""));
    assert!(!light.contains("currentColor"));
    let file = house::rasterise("extrude", Style::Mono, 48, Strength::DARK).unwrap();
    let lighter = house::rasterise("extrude", Style::Mono, 48, Strength::LIGHT).unwrap();
    let high = house::rasterise("extrude", Style::Mono, 48, Strength::HIGH_CONTRAST).unwrap();
    assert!(lighter.coverage() > file.coverage());
    assert!(high.coverage() > lighter.coverage());
    // the same pixels carry ink: only the strength changes, not the shape
    let covered = |m: &house::Mask| {
        m.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| p[3] > 0)
            .collect::<Vec<_>>()
    };
    assert_eq!(covered(&file), covered(&lighter));
    // a strength of 0.32 for the secondary is not then taken for a faint part
    let odd = house::prepared(
        text,
        Style::Mono,
        Strength {
            secondary: 0.32,
            faint: 0.9,
        },
    );
    assert!(odd.contains("stroke-opacity=\"0.32\""), "{odd}");
}

#[test]
fn high_contrast_draws_every_part_at_full_strength() {
    for id in house::ids() {
        let text = house::svg(id, Grid::G24, Style::Mono).unwrap();
        let p = house::prepared(text, Style::Mono, Strength::HIGH_CONTRAST);
        assert!(
            !p.contains("-opacity=\"0.5\"") && !p.contains("-opacity=\"0.32\""),
            "{id}"
        );
    }
}

#[test]
fn the_accent_layers_split_the_accent_file_and_together_draw_it() {
    for id in house::ids().filter(|id| house::info(id).unwrap().accent) {
        let text = house::svg(id, Grid::G24, Style::AccentBase).unwrap();
        assert!(text.contains(house::ACCENT_PLACEHOLDER), "{id}");
        let base = house::rasterise(id, Style::AccentBase, 32, Strength::DARK).unwrap();
        let mark = house::rasterise(id, Style::AccentMark, 32, Strength::DARK).unwrap();
        let mono = house::rasterise(id, Style::Mono, 32, Strength::DARK).unwrap();
        // the accented parts are at full strength in the accent style, so the two layers hold at
        // least the ink of mono, and neither layer alone is the whole
        assert!(base.coverage() < mono.coverage(), "{id}");
        assert!(
            base.coverage() + mark.coverage() >= mono.coverage() * 0.98,
            "{id}: {:.1} + {:.1} vs {:.1}",
            base.coverage(),
            mark.coverage(),
            mono.coverage()
        );
    }
}

// ------------------------------------------------------------------ names of the program

#[test]
fn every_alias_points_at_a_house_icon_and_names_a_drawn_icon() {
    for (name, id) in ALIASES {
        assert!(
            house::info(id).is_some(),
            "{name} -> {id}: no such house icon"
        );
        assert!(
            sf_icons::set().get(name).is_some(),
            "{name}: the alias names no icon of the program"
        );
    }
    let names: BTreeSet<&str> = ALIASES.iter().map(|(n, _)| *n).collect();
    assert_eq!(names.len(), ALIASES.len(), "a name twice in the aliases");
}

#[test]
fn every_icon_name_of_the_program_maps_to_a_house_icon_or_keeps_its_old_drawing() {
    let aliased: BTreeSet<&str> = ALIASES.iter().map(|(n, _)| *n).collect();
    let reuse: BTreeSet<&str> = DRAWN_FALLBACK_REUSE.iter().copied().collect();
    let drawn: BTreeSet<&str> = DRAWN_FALLBACK.iter().copied().collect();
    assert_eq!(reuse.len(), DRAWN_FALLBACK_REUSE.len(), "a name twice");
    assert_eq!(drawn.len(), DRAWN_FALLBACK.len(), "a name twice");
    let mut unlisted = Vec::new();
    let mut twice = Vec::new();
    for name in sf_icons::set().names() {
        let n = [
            aliased.contains(name),
            reuse.contains(name),
            drawn.contains(name),
        ]
        .iter()
        .filter(|b| **b)
        .count();
        match n {
            0 => unlisted.push(name),
            1 => {}
            _ => twice.push(name),
        }
        // a name on a fallback list keeps the old drawing; an aliased name gets its house icon
        let src = house::source(name).unwrap();
        if aliased.contains(name) {
            assert!(matches!(src, Source::House(_)), "{name}");
        }
    }
    assert!(
        unlisted.is_empty(),
        "names neither aliased nor on a fallback list: {unlisted:?}"
    );
    assert!(twice.is_empty(), "names on two lists: {twice:?}");
    // the lists name only icons that exist
    for name in reuse.iter().chain(&drawn) {
        assert!(sf_icons::set().get(name).is_some(), "{name}: no such icon");
        assert_eq!(
            house::house_id(name),
            None,
            "{name} is listed as drawn but resolves to a house icon"
        );
        assert_eq!(house::source(name), Some(Source::Drawn));
    }
    println!(
        "{} names: {} with a house icon, {} drawn (of them {} to take from the reference pack)",
        sf_icons::set().len(),
        aliased.len(),
        reuse.len() + drawn.len(),
        reuse.len()
    );
}

#[test]
fn a_house_id_resolves_as_itself_and_an_unknown_name_to_nothing() {
    assert_eq!(house::house_id("subtract"), Some("subtract"));
    assert_eq!(house::house_id("c3d_mate"), Some("mate"));
    assert_eq!(house::house_id("box"), None);
    assert_eq!(house::source("box"), Some(Source::Drawn));
    assert_eq!(house::source("no_such_name"), None);
}

// ------------------------------------------------------------------ the files and their licence

fn crate_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn the_generated_files_are_up_to_date_with_their_sources() {
    let script = crate_dir().join("house/make_icons.py");
    let Ok(out) = std::process::Command::new("python3")
        .arg("-I")
        .arg(&script)
        .arg("--check")
        .output()
    else {
        println!("python3 is not installed: the check is left to tools/check.sh");
        return;
    };
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn the_origin_of_the_set_is_credited() {
    let root = crate_dir().join("../..");
    let notices = std::fs::read_to_string(root.join("THIRD-PARTY-NOTICES.md")).unwrap();
    assert!(
        notices.contains("Norse Vecpixel"),
        "the notice line of the icon set"
    );
    assert!(notices.contains("Copyright (c) 2026 Norse Software"));
    assert!(notices.contains("crates/sf-icons/house"));
    let script = std::fs::read_to_string(crate_dir().join("house/make_icons.py")).unwrap();
    assert!(script.contains("Norse Vecpixel") && script.contains("MIT licence"));
    let style = std::fs::read_to_string(crate_dir().join("house/STYLE.md")).unwrap();
    assert!(style.contains("Norse Vecpixel") && style.contains("MIT"));
    // the files are generated: nothing in them names a program, a person or a path
    for id in house::ids() {
        for grid in [Grid::G16, Grid::G24] {
            for style in [Style::Mono, Style::Active, Style::Duo, Style::AccentBase] {
                let t = house::svg(id, grid, style).unwrap();
                assert!(!t.contains("<text") && !t.contains("<image"), "{id}");
                assert!(!t.contains("/home") && !t.contains("<!--"), "{id}");
            }
        }
    }
}
