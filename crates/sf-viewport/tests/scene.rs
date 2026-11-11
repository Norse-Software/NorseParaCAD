#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Keeping the bodies on the card up to date, cutting a model open, lighting up a pick, and
//! the plain cases: no bodies, other picture sizes, an sRGB target.

mod common;

use common::*;
use sf_render::StandardView::*;
use sf_viewport::{Body, Element, Highlight, Mark, Section};

const SIZE: (u32, u32) = (400, 300);

fn covered(p: [u8; 3]) -> bool {
    p != WHITE
}

fn same(a: &[[u8; 3]], b: &[[u8; 3]]) -> bool {
    a == b
}

fn moved(b: &Body, dx: f64) -> Body {
    let mut b = b.clone();
    b.revision += 1;
    for f in b.faces.iter_mut().flatten() {
        for p in f.positions.as_chunks_mut::<3>().0 {
            p[0] += dx;
        }
    }
    for e in &mut b.edges {
        for p in e {
            p[0] += dx;
        }
    }
    b
}

#[test]
fn only_what_changed_is_uploaded_again() {
    let gpu = software();
    let bodies = excavator().clone();
    let mut vp = viewport(&gpu);
    let first = vp.sync(&bodies);
    assert_eq!(first.added.len(), 48);
    assert_eq!(vp.stats.body_uploads, 48);
    let all_bytes = vp.stats.bytes_uploaded;

    // the same bodies again: nothing goes to the card
    let again = vp.sync(&bodies);
    assert_eq!(again.unchanged.len(), 48);
    assert!(again.added.is_empty() && again.replaced.is_empty() && again.removed.is_empty());
    assert_eq!(vp.stats.body_uploads, 48);
    assert_eq!(vp.stats.bytes_uploaded, all_bytes);

    // one body changed: that one, and no other, is uploaded
    let mut changed = bodies.clone();
    changed[5] = moved(&bodies[5], 300.0);
    let report = vp.sync(&changed);
    assert_eq!(report.replaced, vec![5]);
    assert_eq!(report.unchanged.len(), 47);
    assert_eq!(vp.stats.body_uploads, 49);
    let mut alone = viewport(&gpu);
    alone.sync(&changed[5..6]);
    assert_eq!(
        vp.stats.bytes_uploaded - all_bytes,
        alone.stats.bytes_uploaded,
        "the bytes sent for the change are those of that one body"
    );

    // the picture is the one a fresh viewport makes of the new bodies, and not the old one
    let (_, cam) = camera_for(&changed, Iso, true, SIZE);
    let mut fresh = viewport(&gpu);
    fresh.sync(&changed);
    let now = gpu_picture(&mut vp, &cam, SIZE);
    assert!(same(&now, &gpu_picture(&mut fresh, &cam, SIZE)));
    let mut old = viewport(&gpu);
    old.sync(&bodies);
    assert!(!same(&now, &gpu_picture(&mut old, &cam, SIZE)));

    // a body gone, then back
    let report = vp.sync(&changed[..47]);
    assert_eq!(report.removed, vec![47]);
    assert_eq!(vp.body_ids().len(), 47);
    let report = vp.sync(&changed);
    assert_eq!(report.added, vec![47]);

    // a new colour is a change too
    let mut recoloured = changed.clone();
    recoloured[3].colour = [1, 2, 3];
    assert_eq!(vp.sync(&recoloured).replaced, vec![3]);
}

#[test]
fn a_section_plane_cuts_away_one_side_for_the_picture_and_for_picking() {
    let gpu = software();
    let bodies = solids().remove(0).1; // 30 x 20 x 10, z from 0 to 10
    let mut vp = viewport(&gpu);
    vp.set_show_edges(false);
    vp.sync(&bodies);
    let (_, cam) = camera_for(&bodies, Front, false, SIZE);
    let rows = |pic: &[[u8; 3]]| {
        let mut r: Vec<u32> = Vec::new();
        for y in 0..SIZE.1 {
            if (0..SIZE.0).any(|x| covered(pic[(y * SIZE.0 + x) as usize])) {
                r.push(y);
            }
        }
        (*r.first().unwrap(), *r.last().unwrap())
    };
    let full = rows(&gpu_picture(&mut vp, &cam, SIZE));
    let height = f64::from(full.1 - full.0 + 1);

    vp.set_section(Some(Section {
        axis: 2,
        position: 5.0,
        keep_below: true,
    }));
    let low = rows(&gpu_picture(&mut vp, &cam, SIZE));
    assert!(
        (f64::from(low.1 - low.0 + 1) - height / 2.0).abs() <= 2.0,
        "{full:?} {low:?}"
    );
    assert!(
        low.1.abs_diff(full.1) <= 1,
        "the lower half stays where it was: bottom {low:?} vs {full:?}"
    );

    vp.set_section(Some(Section {
        axis: 2,
        position: 5.0,
        keep_below: false,
    }));
    let high = rows(&gpu_picture(&mut vp, &cam, SIZE));
    assert!(
        (f64::from(high.1 - high.0 + 1) - height / 2.0).abs() <= 2.0,
        "{high:?}"
    );
    assert!(high.0.abs_diff(full.0) <= 1, "{high:?} vs {full:?}");

    // picking sees the cut too: the upper half is gone when the lower is kept
    vp.set_section(Some(Section {
        axis: 2,
        position: 5.0,
        keep_below: true,
    }));
    let upper = (full.0 + 2, SIZE.0 / 2);
    assert_eq!(vp.pick(SIZE, &cam, upper.1, upper.0, 0), None);
    let lower = (full.1 - 2, SIZE.0 / 2);
    assert!(vp.pick(SIZE, &cam, lower.1, lower.0, 0).is_some());

    // and with the plane taken away, all of it is back
    vp.set_section(None);
    assert_eq!(rows(&gpu_picture(&mut vp, &cam, SIZE)), full);
}

#[test]
fn a_marked_face_or_body_changes_its_own_pixels_and_no_others() {
    let gpu = software();
    let bodies = excavator().clone();
    let mut vp = viewport(&gpu);
    vp.set_show_edges(false);
    vp.sync(&bodies);
    let (_, cam) = camera_for(&bodies, Iso, true, SIZE);
    let reference = reference_ids(&bodies, &cam, SIZE);
    let base = gpu_picture(&mut vp, &cam, SIZE);

    // the face with the most pixels
    let mut count = std::collections::HashMap::new();
    for w in reference.who.iter().flatten() {
        *count.entry(*w).or_insert(0usize) += 1;
    }
    let (&(body, face), &n) = count.iter().max_by_key(|(k, v)| (**v, **k)).unwrap();
    assert!(n > 300, "{n}");

    let near_region = |inside: &dyn Fn(Option<(u32, u32)>) -> bool, i: usize| {
        let (x, y) = ((i as u32 % SIZE.0) as i32, (i as u32 / SIZE.0) as i32);
        (-2i32..=2).any(|dy| {
            (-2i32..=2).any(|dx| {
                let (px, py) = (x + dx, y + dy);
                px >= 0
                    && py >= 0
                    && px < SIZE.0 as i32
                    && py < SIZE.1 as i32
                    && inside(reference.who[(py as u32 * SIZE.0 + px as u32) as usize])
            })
        })
    };
    let check = |marked: &[[u8; 3]], inside: &dyn Fn(Option<(u32, u32)>) -> bool, what: &str| {
        let (mut region, mut changed_in, mut changed_out) = (0, 0, 0);
        for i in 0..base.len() {
            let differs = base[i] != marked[i];
            if reference.who[i].is_some_and(|w| inside(Some(w)))
                && (-2i32..=2).all(|d| {
                    let x = ((i as u32 % SIZE.0) as i32 + d).clamp(0, SIZE.0 as i32 - 1);
                    inside(reference.who[(i as u32 / SIZE.0 * SIZE.0) as usize + x as usize])
                })
            {
                region += 1;
                changed_in += usize::from(differs);
            } else if differs && !near_region(inside, i) {
                changed_out += 1;
            }
        }
        assert!(region > 100, "{what}: region {region}");
        assert!(
            changed_in as f64 >= 0.97 * region as f64,
            "{what}: {changed_in} of {region} changed"
        );
        assert_eq!(changed_out, 0, "{what}: pixels away from it changed");
    };

    vp.set_highlights(&[Highlight {
        body,
        element: Some(Element::Face(face)),
        mark: Mark::Selected,
    }]);
    let selected = gpu_picture(&mut vp, &cam, SIZE);
    check(&selected, &|w| w == Some((body, face)), "face");

    vp.set_highlights(&[Highlight {
        body,
        element: Some(Element::Face(face)),
        mark: Mark::Hover,
    }]);
    let hover = gpu_picture(&mut vp, &cam, SIZE);
    assert!(!same(&hover, &selected), "hover and selected look the same");
    check(&hover, &|w| w == Some((body, face)), "hover face");

    vp.set_highlights(&[Highlight {
        body,
        element: None,
        mark: Mark::Selected,
    }]);
    let whole = gpu_picture(&mut vp, &cam, SIZE);
    check(&whole, &|w| w.is_some_and(|(b, _)| b == body), "body");

    vp.set_highlights(&[]);
    assert!(
        same(&gpu_picture(&mut vp, &cam, SIZE), &base),
        "taking the mark away gives the first picture back"
    );
}

#[test]
fn a_picture_of_any_size_is_the_same_as_one_from_a_fresh_viewport() {
    let gpu = software();
    let bodies = vec![bucket()];
    let mut vp = viewport(&gpu);
    vp.sync(&bodies);
    for size in [(200, 100), (640, 480), (200, 100), (333, 217)] {
        let (_, cam) = camera_for(&bodies, Iso, true, size);
        let mut fresh = viewport(&gpu);
        fresh.sync(&bodies);
        assert!(
            same(
                &gpu_picture(&mut vp, &cam, size),
                &gpu_picture(&mut fresh, &cam, size)
            ),
            "{size:?}"
        );
    }
}

#[test]
fn nothing_to_draw_is_a_blank_picture_and_a_body_with_no_faces_does_no_harm() {
    let gpu = software();
    let mut vp = viewport(&gpu);
    let cam = sf_viewport::OrbitCamera::default().camera(1.0, 100.0);
    let pic = gpu_picture(&mut vp, &cam, SIZE);
    assert!(pic.iter().all(|p| *p == WHITE));
    assert_eq!(vp.pick(SIZE, &cam, 10, 10, 2), None);

    let wire = Body {
        id: 7,
        name: "wire".into(),
        colour: [0, 0, 0],
        revision: 1,
        faces: vec![None],
        edges: vec![vec![[-10.0, 0.0, 0.0], [10.0, 0.0, 0.0]]],
        surface: None,
        face_surfaces: Default::default(),
    };
    let empty = Body {
        id: 8,
        edges: vec![],
        faces: vec![],
        ..wire.clone()
    };
    vp.sync(&[wire.clone(), empty]);
    let (_, cam) = camera_for(&[wire], Front, false, SIZE);
    let pic = gpu_picture(&mut vp, &cam, SIZE);
    assert!(pic.iter().any(|p| *p != WHITE), "the edge is drawn");
}

#[test]
fn an_srgb_target_gets_the_same_picture_as_a_plain_one() {
    let gpu = software();
    let bodies = vec![bucket()];
    let mut plain = viewport(&gpu);
    plain.set_show_edges(false);
    plain.sync(&bodies);
    let mut srgb = sf_viewport::Viewport::new(
        gpu.device.clone(),
        gpu.queue.clone(),
        wgpu::TextureFormat::Rgba8UnormSrgb,
    );
    srgb.set_show_edges(false);
    srgb.sync(&bodies);
    let (_, cam) = camera_for(&bodies, Iso, true, SIZE);
    let (a, b) = (
        gpu_picture(&mut plain, &cam, SIZE),
        gpu_picture(&mut srgb, &cam, SIZE),
    );
    let (mut sum, mut n) = (0u64, 0u64);
    for (p, q) in a.iter().zip(&b) {
        for k in 0..3 {
            sum += u64::from(p[k].abs_diff(q[k]));
            n += 1;
        }
    }
    let mean = sum as f64 / n as f64;
    println!("sRGB target against plain: mean difference {mean:.3}/255");
    assert!(mean < 1.5, "{mean}");
}

#[test]
fn a_body_put_in_by_hand_replaces_the_one_with_its_number_and_a_removed_one_is_gone() {
    let gpu = software();
    let original = bucket();
    let mut shifted = original.clone();
    shifted = moved(&shifted, 40.0);
    let mut vp = viewport(&gpu);
    vp.set_show_edges(false);
    vp.upsert(&original);
    let (_, cam) = camera_for(std::slice::from_ref(&shifted), Iso, true, SIZE);
    let before = gpu_picture(&mut vp, &cam, SIZE);
    vp.upsert(&shifted);
    assert_eq!(
        vp.body_ids(),
        vec![original.id],
        "same number: one body, not two"
    );
    let after = gpu_picture(&mut vp, &cam, SIZE);
    assert!(!same(&before, &after), "the new copy is drawn");
    let mut fresh = viewport(&gpu);
    fresh.set_show_edges(false);
    fresh.upsert(&shifted);
    assert!(same(&after, &gpu_picture(&mut fresh, &cam, SIZE)));
    assert!(vp.remove(original.id));
    assert!(!vp.remove(original.id), "gone is gone");
    assert!(gpu_picture(&mut vp, &cam, SIZE).iter().all(|p| *p == WHITE));
}
