//! Shared helpers for the export tests: mesh builders and small independent file readers.
#![allow(dead_code, clippy::needless_range_loop)]

use sf_sculpt::export::Mesh;

/// An axis-aligned box with 8 shared points and 12 triangles. Each triangle is oriented
/// so that its normal points away from the box centre (or towards it with `inward`),
/// decided by a dot product, not by a memorised corner order.
pub fn cuboid(lo: [f64; 3], hi: [f64; 3], inward: bool) -> Mesh {
    let corner = |i: usize| -> [f64; 3] {
        [
            if i & 1 == 0 { lo[0] } else { hi[0] },
            if i & 2 == 0 { lo[1] } else { hi[1] },
            if i & 4 == 0 { lo[2] } else { hi[2] },
        ]
    };
    let points: Vec<[f64; 3]> = (0..8).map(corner).collect();
    let centre = [
        (lo[0] + hi[0]) / 2.0,
        (lo[1] + hi[1]) / 2.0,
        (lo[2] + hi[2]) / 2.0,
    ];
    let quads: [[u32; 4]; 6] = [
        [0, 2, 6, 4],
        [1, 3, 7, 5],
        [0, 1, 5, 4],
        [2, 3, 7, 6],
        [0, 1, 3, 2],
        [4, 5, 7, 6],
    ];
    let mut triangles = Vec::new();
    for q in quads {
        for tri in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
            let [a, b, c] = tri.map(|i| points[i as usize]);
            let n = cross(sub(b, a), sub(c, a));
            let mid = [
                (a[0] + b[0] + c[0]) / 3.0 - centre[0],
                (a[1] + b[1] + c[1]) / 3.0 - centre[1],
                (a[2] + b[2] + c[2]) / 3.0 - centre[2],
            ];
            let outward = dot(n, mid) > 0.0;
            triangles.push(if outward != inward {
                tri
            } else {
                [tri[0], tri[2], tri[1]]
            });
        }
    }
    Mesh { points, triangles }
}

pub fn merge(a: &Mesh, b: &Mesh) -> Mesh {
    let off = a.points.len() as u32;
    let mut m = a.clone();
    m.points.extend(&b.points);
    m.triangles
        .extend(b.triangles.iter().map(|t| t.map(|i| i + off)));
    m
}

/// Every triangle gets its own three points.
pub fn unwelded(mesh: &Mesh) -> Mesh {
    let mut points = Vec::new();
    let mut triangles = Vec::new();
    for t in 0..mesh.triangles.len() {
        let base = points.len() as u32;
        points.extend(mesh.corners(t));
        triangles.push([base, base + 1, base + 2]);
    }
    Mesh { points, triangles }
}

pub fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * (1.0 + a.abs().max(b.abs()))
}

pub fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("rf_export_{}_{}", std::process::id(), name));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir
}

// ---- independent readers -------------------------------------------------------------

pub struct StlTri {
    pub normal: [f32; 3],
    pub v: [[f32; 3]; 3],
    pub attr: u16,
}

pub fn read_stl(bytes: &[u8]) -> Vec<StlTri> {
    assert!(bytes.len() >= 84, "too short for a binary STL");
    let n = u32::from_le_bytes(bytes[80..84].try_into().expect("valid")) as usize;
    assert_eq!(
        bytes.len(),
        84 + 50 * n,
        "size must be 84 + 50 per triangle"
    );
    let f = |o: usize| f32::from_le_bytes(bytes[o..o + 4].try_into().expect("valid"));
    (0..n)
        .map(|i| {
            let o = 84 + 50 * i;
            let g = |k: usize| [f(o + 12 * k), f(o + 12 * k + 4), f(o + 12 * k + 8)];
            StlTri {
                normal: g(0),
                v: [g(1), g(2), g(3)],
                attr: u16::from_le_bytes(bytes[o + 48..o + 50].try_into().expect("valid")),
            }
        })
        .collect()
}

/// All values of attribute `name` in elements that start with `<tag `.
pub fn xml_attr(text: &str, tag: &str, name: &str) -> Vec<String> {
    let open = format!("<{tag} ");
    let key = format!("{name}=\"");
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(p) = rest.find(&open) {
        rest = &rest[p + open.len()..];
        let end = rest.find('>').expect("valid");
        let elem = &rest[..end];
        let k = elem.find(&key).expect("attribute present");
        let val = &elem[k + key.len()..];
        out.push(val[..val.find('"').expect("valid")].to_string());
    }
    out
}
