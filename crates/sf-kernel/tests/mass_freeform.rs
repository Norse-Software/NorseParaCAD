#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Inertia of curved solids: a sphere against 2/5 m r², and a free-form (smoothly lofted) body
//! against the same integrals summed here over the tetrahedra of a fine mesh of it.

use sf_kernel::massprops::MassProps;

const Z: [f64; 3] = [0.0, 0.0, 1.0];

fn close(got: f64, want: f64, rel: f64, what: &str) {
    assert!(
        (got - want).abs() <= rel * want.abs(),
        "{what}: {got} != {want}"
    );
}

#[test]
fn a_sphere_has_two_fifths_m_r_squared() {
    sf_kernel::init();
    let s = sf_kernel::sphere(12.0, [5.0, -3.0, 40.0]).unwrap();
    let p = MassProps::of(&s, 2.0).unwrap();
    let m = 4.0 / 3.0 * std::f64::consts::PI * 12.0_f64.powi(3) * 2.0 / 1000.0;
    close(p.mass, m, 1e-9, "mass");
    for k in 0..3 {
        close(p.inertia[k][k], 0.4 * m * 144.0, 1e-7, "moment");
        close(p.centre[k], [5.0, -3.0, 40.0][k], 1e-9, "centre");
    }
}

#[test]
fn a_free_form_body_agrees_with_the_integrals_over_its_mesh() {
    sf_kernel::init();
    let disc = |r: f64, z: f64| sf_kernel::circle_face([0.0, 0.0, z], Z, r).unwrap();
    let body = sf_kernel::loft(
        &[&disc(10.0, 0.0), &disc(15.0, 20.0), &disc(8.0, 40.0)],
        true,
        false,
    )
    .unwrap();
    let got = MassProps::of(&body, 1000.0).unwrap(); // 1 g per mm3
    let mesh = sf_kernel::mesh::mesh_data(&body, Some(0.002)).unwrap();
    // volume, first and second moments of the tetrahedra from the origin
    let (mut v, mut first, mut second) = (0.0, [0.0; 3], [[0.0; 3]; 3]);
    for face in mesh.faces.iter().flatten() {
        for [a, b, c] in face.triangles() {
            let det = a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]);
            v += det / 6.0;
            let s = [0, 1, 2].map(|i| a[i] + b[i] + c[i]);
            for i in 0..3 {
                first[i] += det / 24.0 * s[i];
                for j in 0..3 {
                    second[i][j] +=
                        det / 120.0 * (a[i] * a[j] + b[i] * b[j] + c[i] * c[j] + s[i] * s[j]);
                }
            }
        }
    }
    let centre = first.map(|f| f / v);
    let central = |i: usize| second[i][i] - v * centre[i] * centre[i];
    close(got.volume, v, 2e-3, "volume");
    close(got.centre[2], centre[2], 2e-3, "centre height");
    close(got.inertia[0][0], central(1) + central(2), 3e-3, "Ixx");
    close(got.inertia[2][2], central(0) + central(1), 3e-3, "Izz");
}
