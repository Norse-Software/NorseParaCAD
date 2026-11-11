#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What the wire costs a brush stroke: each touch makes a new skin that goes to the card
//! (`upsert`) and is drawn. The time of that, with the wire off and on, for a skin of about
//! 100 000 triangles with a vertex for each corner of each triangle (as the Sculpt tab sends
//! it). It prints the numbers (run with `--ignored --nocapture`) and asserts only that the wire
//! does not make a touch cost more than three times as much, which holds with a wide margin on
//! the software device, where the lines are drawn by the processor too.

mod common;

use std::time::Instant;

use common::*;
use sf_kernel::mesh::FaceMesh;
use sf_viewport::{Body, WireMode};

fn soup(seg: usize, rev: u64) -> Body {
    let (rings, mut pos, mut idx) = (seg / 2, Vec::new(), Vec::new());
    let p = |r: usize, s: usize| {
        let t = std::f64::consts::PI * r as f64 / rings as f64;
        let a = std::f64::consts::TAU * s as f64 / seg as f64;
        [
            20.0 * t.sin() * a.cos(),
            20.0 * t.sin() * a.sin(),
            20.0 * t.cos(),
        ]
    };
    for r in 0..rings {
        for s in 0..seg {
            let quad = [p(r, s), p(r + 1, s), p(r + 1, s + 1), p(r, s + 1)];
            for tri in [[0, 1, 2], [0, 2, 3]] {
                for k in tri {
                    idx.push((pos.len() / 3) as u32);
                    pos.extend(quad[k]);
                }
            }
        }
    }
    Body {
        id: 0,
        name: "skin".into(),
        colour: [210; 3],
        revision: rev,
        faces: vec![Some(FaceMesh {
            deflection: 0.0,
            normals: pos.clone(),
            positions: pos,
            indices: idx,
        })],
        edges: Vec::new(),
        surface: None,
        face_surfaces: Default::default(),
    }
}

fn touch_ms(
    vp: &mut sf_viewport::Viewport,
    cam: &sf_render::Camera,
    touches: u64,
    base: u64,
) -> f64 {
    let size = (400, 300);
    let t = Instant::now();
    for k in 0..touches {
        vp.upsert(&soup(224, base + k));
        let _ = vp.render_rgba(size, cam, WHITE);
    }
    t.elapsed().as_secs_f64() * 1000.0 / touches as f64
}

#[test]
#[ignore = "a measurement; prints its numbers"]
fn a_touch_with_the_wire_on_costs_little_more_than_one_without() {
    let gpu = software();
    let mut vp = viewport(&gpu);
    let first = soup(224, 1);
    let tris = first.triangle_count();
    let (_, cam) = camera_for(
        std::slice::from_ref(&first),
        sf_render::StandardView::Iso,
        true,
        (400, 300),
    );
    vp.upsert(&first);
    let _ = vp.render_rgba((400, 300), &cam, WHITE);
    let off = touch_ms(&mut vp, &cam, 6, 10);
    vp.set_wire_mode(WireMode::ShadedWire);
    let on = touch_ms(&mut vp, &cam, 6, 100);
    vp.set_wire_mode(WireMode::WireOnly);
    let only = touch_ms(&mut vp, &cam, 6, 200);
    // the same skin drawn again with nothing uploaded: the share of the drawing
    let draw = |vp: &mut sf_viewport::Viewport| {
        let t = Instant::now();
        for _ in 0..6 {
            let _ = vp.render_rgba((400, 300), &cam, WHITE);
        }
        t.elapsed().as_secs_f64() * 1000.0 / 6.0
    };
    vp.set_wire_mode(WireMode::Shaded);
    let draw_off = draw(&mut vp);
    vp.set_wire_mode(WireMode::ShadedWire);
    let draw_on = draw(&mut vp);
    println!("drawing alone: {draw_off:.1} ms shaded, {draw_on:.1} ms with wire");
    println!(
        "{tris} triangles: a touch takes {off:.1} ms shaded, {on:.1} ms with wire ({:+.0} %), {only:.1} ms wire only",
        (on / off - 1.0) * 100.0
    );
    assert!(on < off * 3.0, "{on} against {off}");
}
