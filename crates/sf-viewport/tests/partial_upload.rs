#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A body that keeps its triangles and gets new positions (the skin of a sculpt after a brush
//! stroke) has only the vertices that changed written into the buffers the card holds (perf
//! track C): far fewer bytes, and the same picture and the same ids as a viewport that was given
//! the body in full. A body whose triangles, colour or edges changed is uploaded in full.

mod common;

use common::*;
use sf_kernel::mesh::FaceMesh;
use sf_viewport::{Body, WireMode};

/// An indexed ball of `seg` segments, with a bump of height `bump` at `at` (a place on it).
fn ball(seg: usize, rev: u64, bump: f64, at: [f64; 3]) -> Body {
    let rings = seg / 2;
    let mut pos = Vec::new();
    let mut nrm = Vec::new();
    for r in 0..=rings {
        for s in 0..=seg {
            let t = std::f64::consts::PI * r as f64 / rings as f64;
            let a = std::f64::consts::TAU * s as f64 / seg as f64;
            let n = [t.sin() * a.cos(), t.sin() * a.sin(), t.cos()];
            let d =
                ((n[0] - at[0]).powi(2) + (n[1] - at[1]).powi(2) + (n[2] - at[2]).powi(2)).sqrt();
            let h = 20.0 + bump * (1.0 - d / 0.3).max(0.0);
            pos.extend(n.map(|c| c * h));
            nrm.extend(n);
        }
    }
    let mut idx = Vec::new();
    let w = (seg + 1) as u32;
    for r in 0..rings as u32 {
        for s in 0..seg as u32 {
            let (a, b, c, d) = (
                r * w + s,
                (r + 1) * w + s,
                (r + 1) * w + s + 1,
                r * w + s + 1,
            );
            idx.extend([a, b, c, a, c, d]);
        }
    }
    Body {
        id: 7,
        name: "skin".into(),
        colour: [200, 160, 60],
        revision: rev,
        faces: vec![Some(FaceMesh {
            deflection: 0.0,
            positions: pos,
            normals: nrm,
            indices: idx,
        })],
        edges: Vec::new(),
        surface: None,
        face_surfaces: Default::default(),
    }
}

#[test]
fn a_stroke_writes_only_the_vertices_it_moved_and_the_picture_is_the_full_upload() {
    let gpu = software();
    let mut vp = viewport(&gpu);
    let mut fresh = viewport(&gpu);
    let size = (320, 240);
    let first = ball(96, 1, 0.0, [1.0, 0.0, 0.0]);
    let (_, cam) = camera_for(
        std::slice::from_ref(&first),
        sf_render::StandardView::Iso,
        true,
        size,
    );
    vp.sync(std::slice::from_ref(&first));
    let full_bytes = vp.stats.bytes_uploaded;
    let mut rev = 2;
    for (k, at) in [[0.6, 0.6, 0.5], [0.5, 0.7, 0.5], [0.0, 0.0, 1.0]]
        .iter()
        .enumerate()
    {
        let b = ball(96, rev, 2.0 + k as f64, *at);
        rev += 1;
        let before = vp.stats;
        let report = vp.sync(std::slice::from_ref(&b));
        assert_eq!(report.replaced, vec![7]);
        assert_eq!(
            vp.stats.partial_uploads,
            before.partial_uploads + 1,
            "stroke {k}"
        );
        let sent = vp.stats.bytes_uploaded - before.bytes_uploaded;
        assert!(
            sent > 0 && sent * 10 < full_bytes,
            "stroke {k}: {sent} of {full_bytes} bytes"
        );
        // the same picture and ids as a viewport given the body in full
        fresh.sync(&[]);
        fresh.sync(std::slice::from_ref(&b));
        assert_eq!(fresh.stats.partial_uploads, 0);
        for mode in [WireMode::Shaded, WireMode::ShadedWire] {
            vp.set_wire_mode(mode);
            fresh.set_wire_mode(mode);
            assert!(
                vp.render_rgba(size, &cam, WHITE) == fresh.render_rgba(size, &cam, WHITE),
                "stroke {k}, {mode:?}: the picture differs from the full upload"
            );
        }
        assert!(
            vp.id_image(size, &cam) == fresh.id_image(size, &cam),
            "stroke {k}: ids"
        );
        assert_eq!(vp.bounds(), fresh.bounds());
    }
    // the same body again with a new revision and nothing moved: nothing is sent
    let same = ball(96, rev, 2.0 + 2.0, [0.0, 0.0, 1.0]);
    let before = vp.stats.bytes_uploaded;
    vp.sync(std::slice::from_ref(&same));
    assert_eq!(vp.stats.bytes_uploaded, before);
    // other triangles, another colour: in full
    for b in [ball(64, rev + 1, 0.0, [1.0, 0.0, 0.0]), {
        let mut b = ball(64, rev + 2, 0.0, [1.0, 0.0, 0.0]);
        b.colour = [10, 20, 30];
        b
    }] {
        let before = vp.stats;
        vp.sync(std::slice::from_ref(&b));
        assert_eq!(vp.stats.partial_uploads, before.partial_uploads);
        assert_eq!(vp.stats.body_uploads, before.body_uploads + 1);
        fresh.sync(&[]);
        fresh.sync(std::slice::from_ref(&b));
        assert!(vp.render_rgba(size, &cam, WHITE) == fresh.render_rgba(size, &cam, WHITE));
    }
}
