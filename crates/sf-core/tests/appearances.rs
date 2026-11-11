#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The surface appearance library: rules every entry has to keep, whatever is in it.

use std::collections::HashSet;

use sf_core::appearances::*;

#[test]
fn names_are_unique_and_groups_are_known_and_not_empty() {
    let mut seen = HashSet::new();
    for a in SURFACE_APPEARANCES {
        assert!(seen.insert(a.name), "{} twice", a.name);
        assert!(GROUPS.contains(&a.group), "{}: group {}", a.name, a.group);
    }
    for g in GROUPS {
        assert!(
            SURFACE_APPEARANCES.iter().any(|a| a.group == *g),
            "group {g} is empty"
        );
    }
    assert!(SURFACE_APPEARANCES.len() >= 24);
}

#[test]
fn values_are_in_range_and_patterns_have_a_size() {
    for a in SURFACE_APPEARANCES {
        for (what, v) in [
            ("gloss", a.gloss),
            ("metallic", a.metallic),
            ("opacity", a.opacity),
        ] {
            assert!((0.0..=1.0).contains(&v), "{}: {what} {v}", a.name);
        }
        assert!(a.opacity > 0.0, "{} is invisible", a.name);
        if a.pattern == Pattern::None {
            assert_eq!(a.pattern_scale_mm, 0.0, "{}", a.name);
        } else {
            assert!(a.pattern_scale_mm > 0.0, "{}", a.name);
        }
    }
}

#[test]
fn the_groups_hold_what_their_names_say() {
    let of = |g: &str| -> Vec<&SurfaceAppearance> {
        SURFACE_APPEARANCES
            .iter()
            .filter(|a| a.group == g)
            .collect()
    };
    assert!(of("Metal").iter().all(|a| a.metallic == 1.0));
    assert!(
        of("Plastic")
            .iter()
            .chain(of("Wood").iter())
            .all(|a| a.metallic == 0.0)
    );
    assert!(of("Glass").iter().all(|a| a.opacity < 1.0));
    assert!(of("Wood").iter().all(|a| a.pattern == Pattern::WoodGrain));
    assert!(
        surface_appearance("Chrome").unwrap().gloss
            > surface_appearance("Brushed steel").unwrap().gloss
    );
    assert!(surface_appearance("Nothing").is_none());
}

#[test]
fn pattern_ids_are_as_written_in_files() {
    let ids: Vec<&str> = Pattern::ALL.iter().map(|p| p.id()).collect();
    assert_eq!(ids, ["none", "brushed", "wood_grain", "checker", "noise"]);
}

#[test]
fn a_surface_reads_from_json_with_defaults() {
    let s: Surface = serde_json::from_str(r#"{"colour":[1,2,3]}"#).unwrap();
    assert_eq!(s.projection, "box");
    assert_eq!(s.scale_mm, 50.0);
    assert_eq!(s.offset_mm, [0.0, 0.0]);
    let back: Surface = serde_json::from_value(serde_json::to_value(&s).unwrap()).unwrap();
    assert_eq!(back, s);
}
