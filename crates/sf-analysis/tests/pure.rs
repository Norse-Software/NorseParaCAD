#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The pure parts of the stress check against formulas written here: section properties of
//! polygons and of sliced meshes (rectangle, hollow rectangle, circle), the notch factor, the
//! status, the material table.

use sf_analysis::geom::{V3, frame_round};
use sf_analysis::materials::{STRUCTURAL, by_name, for_part_material};
use sf_analysis::notch::{self, KT_CAP};
use sf_analysis::section::{self, Frame};
use sf_analysis::status_of;

fn close(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs().max(1e-12)
}

/// The 12 triangles of a box from `lo` to `hi`, wound outwards (or inwards, for a hole).
fn box_tris(lo: V3, hi: V3, outward: bool) -> Vec<[V3; 3]> {
    let p = |i: usize| -> V3 {
        [
            if i & 1 == 0 { lo[0] } else { hi[0] },
            if i & 2 == 0 { lo[1] } else { hi[1] },
            if i & 4 == 0 { lo[2] } else { hi[2] },
        ]
    };
    // each face as a quad, anticlockwise seen from outside
    let quads = [
        [0, 2, 3, 1], // z low
        [4, 5, 7, 6], // z high
        [0, 1, 5, 4], // y low
        [2, 6, 7, 3], // y high
        [0, 4, 6, 2], // x low
        [1, 3, 7, 5], // x high
    ];
    let mut out = Vec::new();
    for q in quads {
        let (a, b, c, d) = (p(q[0]), p(q[1]), p(q[2]), p(q[3]));
        if outward {
            out.push([a, b, c]);
            out.push([a, c, d]);
        } else {
            out.push([a, c, b]);
            out.push([a, d, c]);
        }
    }
    out
}

fn x_frame() -> Frame {
    let axis = [1.0, 0.0, 0.0];
    let (u, v) = frame_round(axis);
    Frame {
        origin: [0.0; 3],
        axis,
        u,
        v,
    }
}

#[test]
fn a_rectangle_has_the_textbook_area_centroid_and_second_moments() {
    let (b, h) = (10.0, 4.0);
    let s = section::polygon(&[
        [1.0, 2.0],
        [1.0 + b, 2.0],
        [1.0 + b, 2.0 + h],
        [1.0, 2.0 + h],
    ])
    .unwrap();
    assert!(close(s.area, b * h, 1e-12));
    assert!(close(s.centroid[0], 1.0 + b / 2.0, 1e-12));
    assert!(close(s.centroid[1], 2.0 + h / 2.0, 1e-12));
    // about the centroid: b h^3 / 12 about the u axis line ... in our names iuu = integral u^2
    assert!(close(s.iuu, h * b.powi(3) / 12.0, 1e-12), "{}", s.iuu);
    assert!(close(s.ivv, b * h.powi(3) / 12.0, 1e-12), "{}", s.ivv);
    assert!(s.iuv.abs() < 1e-9);
    // the corners are measured from the centroid: the farthest fibre is h / 2 away
    let c = s.corners.iter().map(|q| q[1].abs()).fold(0.0, f64::max);
    assert!(close(c, h / 2.0, 1e-12));
}

#[test]
fn a_triangle_has_its_product_of_inertia() {
    // right triangle with legs b (u) and h (v): Iuv about the centroid = -b^2 h^2 / 72
    let (b, h) = (6.0, 3.0);
    let s = section::polygon(&[[0.0, 0.0], [b, 0.0], [0.0, h]]).unwrap();
    assert!(close(s.area, b * h / 2.0, 1e-12));
    assert!(close(s.iuu, h * b.powi(3) / 36.0, 1e-12));
    assert!(close(s.ivv, b * h.powi(3) / 36.0, 1e-12));
    assert!(close(s.iuv, -b * b * h * h / 72.0, 1e-12), "{}", s.iuv);
}

#[test]
fn a_box_mesh_sliced_across_gives_the_rectangle() {
    let tris = box_tris([0.0, 0.0, 0.0], [100.0, 10.0, 5.0], true);
    let fr = x_frame();
    for s in [0.5, 37.0, 99.9] {
        let sec = section::properties(&section::slice(&tris, &fr, s)).unwrap();
        assert!(close(sec.area, 50.0, 1e-12));
        let (lo, hi) = sec.principal();
        assert!(close(lo, 10.0 * 125.0 / 12.0, 1e-12), "{lo}");
        assert!(close(hi, 5.0 * 1000.0 / 12.0, 1e-12), "{hi}");
    }
    // a plane through an end face is taken a hair below it: at the far end that is inside,
    // at the near end outside
    assert!(section::properties(&section::slice(&tris, &fr, 100.0)).is_some());
    assert!(section::properties(&section::slice(&tris, &fr, 0.0)).is_none());
    assert!(section::properties(&section::slice(&tris, &fr, 150.0)).is_none());
}

#[test]
fn a_hollow_box_slices_to_the_outer_rectangle_less_the_hole() {
    let mut tris = box_tris([0.0, 0.0, 0.0], [50.0, 20.0, 12.0], true);
    tris.extend(box_tris([-1.0, 2.0, 2.0], [51.0, 18.0, 10.0], false));
    let sec = section::properties(&section::slice(&tris, &x_frame(), 25.0)).unwrap();
    assert!(close(sec.area, 20.0 * 12.0 - 16.0 * 8.0, 1e-12));
    let want = (20.0 * 12f64.powi(3) - 16.0 * 8f64.powi(3)) / 12.0;
    let (lo, _) = sec.principal();
    assert!(close(lo, want, 1e-12), "{lo} {want}");
}

#[test]
fn a_fine_polygon_circle_comes_near_pi_r4_over_4() {
    let r = 7.0;
    let n = 2000;
    let pts: Vec<[f64; 2]> = (0..n)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            [3.0 + r * a.cos(), -2.0 + r * a.sin()]
        })
        .collect();
    let s = section::polygon(&pts).unwrap();
    assert!(close(s.area, std::f64::consts::PI * r * r, 1e-5));
    assert!(close(s.iuu, std::f64::consts::PI * r.powi(4) / 4.0, 1e-5));
    assert!(close(s.ivv, std::f64::consts::PI * r.powi(4) / 4.0, 1e-5));
}

#[test]
fn a_mesh_wound_the_wrong_way_has_no_section() {
    let tris = box_tris([0.0, 0.0, 0.0], [10.0, 10.0, 10.0], false);
    assert!(section::properties(&section::slice(&tris, &x_frame(), 5.0)).is_none());
}

#[test]
fn the_notch_factor_is_one_plus_twice_the_root_and_capped() {
    // Kt = 1 + 2 sqrt(t / r)
    assert!(close(notch::kt(0.125, 0.5), 1.0 + 2.0 * 0.5, 1e-12));
    assert!(close(notch::kt(0.02, 0.5), 1.0 + 2.0 * 0.2, 1e-12));
    assert_eq!(notch::kt(0.0, 0.5), 1.0);
    assert_eq!(notch::kt(50.0, 0.5), KT_CAP);
    assert_eq!(KT_CAP, 3.0);
    assert_eq!(notch::kt(1.0, 0.0), KT_CAP);
}

#[test]
fn a_step_has_one_sharp_inside_corner_and_a_box_none() {
    let one = notch::weld(&box_tris([0.0; 3], [10.0, 10.0, 10.0], true), 1e-6);
    assert!(notch::sharp_inside_corners(&one).is_empty());
    // an L made of two boxes that share a face: build the outline by hand instead, as a
    // closed mesh of the L prism (extruded along y)
    let l: [[f64; 2]; 6] = [
        [0.0, 0.0],
        [20.0, 0.0],
        [20.0, 5.0],
        [8.0, 5.0],
        [8.0, 15.0],
        [0.0, 15.0],
    ];
    let mut tris: Vec<[V3; 3]> = Vec::new();
    let w = 10.0;
    // sides
    for i in 0..6 {
        let (a, b) = (l[i], l[(i + 1) % 6]);
        let p = |q: [f64; 2], y: f64| [q[0], y, q[1]];
        // outline anticlockwise in (x, z) seen from -y; outward normal of side i
        tris.push([p(a, 0.0), p(b, w), p(b, 0.0)]);
        tris.push([p(a, 0.0), p(a, w), p(b, w)]);
    }
    // the two L ends, as fans from the inside corner (8, 5), which sees every edge
    let c = [8.0, 5.0];
    for i in 0..6 {
        let (a, b) = (l[i], l[(i + 1) % 6]);
        if a == c || b == c {
            continue;
        }
        tris.push([[c[0], 0.0, c[1]], [a[0], 0.0, a[1]], [b[0], 0.0, b[1]]]);
        tris.push([[c[0], w, c[1]], [b[0], w, b[1]], [a[0], w, a[1]]]);
    }
    let m = notch::weld(&tris, 1e-6);
    let corners = notch::sharp_inside_corners(&m);
    assert_eq!(corners.len(), 1, "{corners:?}");
    let k = &corners[0];
    assert!(
        (k.at[0] - 8.0).abs() < 1e-9 && (k.at[2] - 5.0).abs() < 1e-9,
        "{k:?}"
    );
    assert!((k.turn_deg - 90.0).abs() < 1e-6);
    assert!((k.length - w).abs() < 1e-9);
}

#[test]
fn the_status_has_its_four_bands() {
    assert_eq!(status_of(0.99), "fails");
    assert_eq!(status_of(1.0), "weak");
    assert_eq!(status_of(1.19), "weak");
    assert_eq!(status_of(1.2), "marginal");
    assert_eq!(status_of(1.99), "marginal");
    assert_eq!(status_of(2.0), "ok");
    assert_eq!(status_of(f64::INFINITY), "ok");
    assert_eq!(status_of(f64::NAN), "fails");
}

#[test]
fn the_material_table_is_sane() {
    let mut names: Vec<&str> = STRUCTURAL.iter().map(|m| m.name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), STRUCTURAL.len(), "a name twice");
    for want in [
        "Steel S235",
        "Steel S355",
        "Stainless steel 304",
        "Aluminium 6061-T6",
        "Aluminium 5083",
        "Brass",
        "Copper",
        "Titanium Ti-6Al-4V",
        "Grey cast iron",
        "PLA (printed)",
        "PETG (printed)",
        "ABS (printed)",
        "Nylon (printed)",
    ] {
        assert!(by_name(want).is_some(), "{want}");
    }
    for m in STRUCTURAL {
        // E in MPa: metals 40 to 250 GPa, plastics 0.5 to 5 GPa
        let metal = m.category != "Printed plastic";
        if metal {
            assert!(
                (40_000.0..=250_000.0).contains(&m.youngs_modulus),
                "{}",
                m.name
            );
            assert!((1.5..=9.0).contains(&m.density), "{}", m.name);
        } else {
            assert!((500.0..=5_000.0).contains(&m.youngs_modulus), "{}", m.name);
            assert!((0.9..=1.5).contains(&m.density), "{}", m.name);
            assert!(m.anisotropic && m.brittle, "{}", m.name);
            assert!(m.note.contains("layers"), "{}", m.name);
        }
        assert!((0.2..0.5).contains(&m.poisson_ratio), "{}", m.name);
        assert!(
            m.yield_strength > 0.0 && m.yield_strength <= m.ultimate_strength,
            "{}",
            m.name
        );
        // strain at yield sigma / E stays below 3 per cent (a unit slip, GPa for MPa, breaks it)
        let eps = m.yield_strength / m.youngs_modulus;
        assert!((1e-4..0.03).contains(&eps), "{}: {eps}", m.name);
        // G = E / (2 (1 + nu)), and for these materials G is between E/3 and E/2
        let g = m.youngs_modulus / (2.0 * (1.0 + m.poisson_ratio));
        assert!(close(m.shear_modulus(), g, 1e-12));
        assert!(
            m.shear_modulus() > m.youngs_modulus / 3.0
                && m.shear_modulus() < m.youngs_modulus / 2.0
        );
        assert!(!m.source.is_empty(), "{}", m.name);
        // a library material it stands for is in the library
        if let Some(p) = m.part_material {
            assert!(sf_core::materials::material(p).is_some(), "{p}");
            assert_eq!(for_part_material(p).unwrap().name, m.name);
        }
    }
    let s235 = by_name("steel s235").unwrap();
    assert_eq!(s235.youngs_modulus, 210_000.0);
    assert_eq!(s235.yield_strength, 235.0);
    assert_eq!(by_name("Steel S355").unwrap().yield_strength, 355.0);
    assert_eq!(for_part_material("Steel, Mild").unwrap().name, "Steel S235");
    assert!(by_name("Grey cast iron").unwrap().brittle);
    assert!(!by_name("Aluminium 6061-T6").unwrap().brittle);
}

#[test]
fn numbers_are_written_with_significant_digits() {
    use sf_analysis::sig;
    assert_eq!(sig(0.0002, 3), "0.000200");
    assert_eq!(sig(0.7623, 3), "0.762");
    assert_eq!(sig(12.3456, 3), "12.3");
    assert_eq!(sig(1234.5, 3), "1234");
    assert_eq!(sig(-0.0123456, 3), "-0.0123");
    assert_eq!(sig(0.0, 3), "0");
    assert_eq!(sig(f64::NAN, 3), "?");
    assert_eq!(
        sf_analysis::report::max_deflection_label(0.0002),
        "max deflection 0.000200 mm"
    );
}
