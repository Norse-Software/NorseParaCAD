use indexmap::IndexMap;
use sf_sketch::Plane;

/// The three planes through the origin every part has, by the short names the
/// sketches use for them.
pub fn standard_planes() -> IndexMap<String, Plane> {
    let make = |normal, xdir, name: &str| {
        Plane::new([0.0; 3], normal, xdir, name).expect("a standard plane is well formed")
    };
    let mut planes = IndexMap::new();
    planes.insert(
        "XY".to_owned(),
        make([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], "XY Plane"),
    );
    planes.insert(
        "XZ".to_owned(),
        make([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], "XZ Plane"),
    );
    planes.insert(
        "YZ".to_owned(),
        make([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], "YZ Plane"),
    );
    planes
}

/// How far a point is from the plane, positive on the side the normal points to.
pub fn distance_to(plane: &Plane, p: [f64; 3]) -> f64 {
    (0..3)
        .map(|i| (p[i] - plane.origin[i]) * plane.normal[i])
        .sum()
}

/// The plane turned about `axis` (through the plane's own origin direction, not
/// a point) by `angle_deg`.
pub fn rotate_plane(plane: &Plane, axis: [f64; 3], angle_deg: f64) -> Option<Plane> {
    let a = angle_deg.to_radians();
    let len = axis.iter().map(|c| c * c).sum::<f64>().sqrt();
    if len == 0.0 {
        return None;
    }
    let ax = [axis[0] / len, axis[1] / len, axis[2] / len];
    let (ca, sa) = (a.cos(), a.sin());
    let rot = |v: [f64; 3]| {
        let dot = v[0] * ax[0] + v[1] * ax[1] + v[2] * ax[2];
        let cross = [
            ax[1] * v[2] - ax[2] * v[1],
            ax[2] * v[0] - ax[0] * v[2],
            ax[0] * v[1] - ax[1] * v[0],
        ];
        [0, 1, 2].map(|i| v[i] * ca + cross[i] * sa + ax[i] * dot * (1.0 - ca))
    };
    Plane::new(
        plane.origin,
        rot(plane.normal),
        rot(plane.xdir),
        &plane.name,
    )
    .ok()
}

/// The plane of a flat model face, named "Face". `None` when the face is not flat.
pub fn plane_from_face(face: &sf_kernel::Shape) -> Option<Plane> {
    let p = face.face_plane().ok()??;
    Plane::new(p.origin, p.normal, p.xdir, "Face").ok()
}

/// The same plane seen from the other side: normal turned round, X kept.
pub fn reversed_plane(plane: &Plane) -> Plane {
    let n = plane.normal.map(|c| -c);
    Plane::new(plane.origin, n, plane.xdir, &plane.name).unwrap_or_else(|_| plane.clone())
}

/// The same plane turned so its Y axis points up in the world: the origin and the
/// normal stay, and the in-plane axes are chosen from the world instead of from the
/// face's own axes (which stand a sketch on a side face on its head). Y is world +Z
/// projected into the plane, or world +Y for a plane lying flat; X follows so that
/// X x Y is the normal.
pub fn upright_plane(plane: &Plane) -> Plane {
    let n = plane.normal;
    let len = n.iter().map(|c| c * c).sum::<f64>().sqrt();
    let len = if len == 0.0 { 1.0 } else { len };
    let n = n.map(|c| c / len);
    let up = if n[2].abs() < 0.99 {
        [0.0, 0.0, 1.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let dot: f64 = (0..3).map(|i| up[i] * n[i]).sum();
    let y: [f64; 3] = std::array::from_fn(|i| up[i] - dot * n[i]);
    let size = y.iter().map(|c| c * c).sum::<f64>().sqrt();
    if size < 1e-6 {
        return plane.clone();
    }
    let y = y.map(|c| c / size);
    let x = [
        y[1] * n[2] - y[2] * n[1],
        y[2] * n[0] - y[0] * n[2],
        y[0] * n[1] - y[1] * n[0],
    ];
    Plane::new(plane.origin, n, x, &plane.name).unwrap_or_else(|_| plane.clone())
}
