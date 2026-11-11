//! Coulomb friction between bodies (F17.6, third part), against hand calculations written here:
//!
//! * a block on a plane, pressed with `N = p A` and pulled sideways with `T`: below `mu N` every
//!   point sticks, the joint carries exactly `T` (the block is held by nothing else) and the
//!   faces move against each other by `T / (k A)` on average (`k` the penalty per unit area: the
//!   area-weighted mean of the springs' stretch is their force over their stiffness). Above
//!   `mu N` a pull by a force has no static equilibrium (the block slides away: `RigidBodyModes`);
//!   pulled by a displacement of its top instead (the load stepping a slip needs in a static
//!   model: drive the slip, do not push past the limit) every point slips and the joint carries
//!   `mu N` along the faces, at every point `mu` times its own normal force.
//! * two layers of a cantilever squeezed together by a pressure `p` on both outer faces and loaded
//!   at the tip by `F`: friction passes the shear flow `q = mu p b` between them (all slip) up to
//!   what full composite action needs (`1.5 F / (b h)` as a shear stress). Each layer then
//!   carries the moment `(F - q h / 2)(L - x) / 2` by bending and the couple of the axial forces
//!   the rest, so the bending part of the tip deflection is
//!   `max(1 - q h / (2 F), 1/4) * 4 F L^3 / (3 E I)` (4 times the one-beam value frictionless,
//!   once bonded), the shear part `F L / (kappa G A)` stays. Monotone in `mu`, between the two.
//! * `mu = 0` is the frictionless contact exactly; a very large `mu` with every point pressing
//!   and sticking is the bonded contact (the springs `k (n n^T + t1 t1^T + t2 t2^T) = k I`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use sf_fem::contact::{ContactKind, ContactPoint, find_contact};
use sf_fem::mesh::{TetMesh, box_tets};
use sf_fem::{ContactOptions, ContactSolution, FRICTION_TOL, FemError, Grip, Material, Problem};

const E: f64 = 210_000.0;
const NU: f64 = 0.3;

/// A T10 box `size` divided `n`, its corner at `at`.
fn block(size: [f64; 3], n: [usize; 3], at: [f64; 3]) -> TetMesh {
    let mut m = box_tets(size[0], size[1], size[2], n[0], n[1], n[2])
        .unwrap()
        .to_t10();
    for p in &mut m.nodes {
        for d in 0..3 {
            p[d] += at[d];
        }
    }
    m
}

fn near(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * b.abs().max(1e-300)
}

fn friction(mu: f64) -> ContactOptions {
    ContactOptions {
        friction: mu,
        ..Default::default()
    }
}

fn sum(v: &[[f64; 3]]) -> [f64; 3] {
    v.iter()
        .fold([0.0; 3], |a, f| [a[0] + f[0], a[1] + f[1], a[2] + f[2]])
}

fn count(cs: &ContactSolution, g: Grip) -> usize {
    cs.grip.iter().filter(|x| **x == Some(g)).count()
}

/// How the block on the plane is pulled along x.
#[derive(Clone, Copy)]
enum Pull {
    /// A shear traction on its top face, `T` in all.
    Force(f64),
    /// Its top face moved along x by this much.
    Moved(f64),
}

#[derive(Debug)]
struct OnPlane {
    cs: ContactSolution,
    /// The force the plane puts on the block through the joint.
    joint: [f64; 3],
    /// The part of it friction carries.
    friction: [f64; 3],
    /// Per slave face (the points one after another on the same face): the friction force and
    /// the force across the faces, on the block.
    faces: Vec<([f64; 3], f64)>,
    /// The force along x the top face is held with (`Pull::Moved`).
    top_reaction_x: f64,
    /// The area-weighted mean of the relative displacement along x (block minus plane) at the
    /// contact points, from their shape functions.
    mean_slip: f64,
    /// The displacement along x of the block's top (mean over its nodes).
    top_u: f64,
    points: Vec<ContactPoint>,
}

const PENALTY: f64 = 1e3 * E / 5.0;
/// The block's footprint, mm2.
const FOOT: f64 = 400.0;

/// A plane (a 20 x 20 x 10 slab, held on its bottom) and a 20 x 20 x 4 block on it (the
/// meshes match on the joint), pressed by `p` on its top face and pulled along x.
fn on_plane(kind: ContactKind, mu: f64, p: f64, pull: Pull) -> Result<OnPlane, FemError> {
    let plane = block([20.0, 20.0, 10.0], [4, 4, 2], [0.0; 3]);
    let top = block([20.0, 20.0, 4.0], [4, 4, 1], [0.0, 0.0, 10.0]);
    let (mesh, body) = TetMesh::merged(&[plane, top]).unwrap();
    let mut pr = Problem::new(&mesh, Material::new(E, NU).unwrap());
    pr.fix(&mesh.nodes_where(|q| q[2].abs() < 1e-9), [true; 3])
        .unwrap();
    let top_face = mesh.faces_where(|c, n| (c[2] - 14.0).abs() < 1e-9 && n[2] > 0.99);
    let top_nodes = mesh.nodes_where(|q| (q[2] - 14.0).abs() < 1e-9);
    match pull {
        Pull::Force(t) => pr.add_traction(&top_face, [t / FOOT, 0.0, -p]).unwrap(),
        Pull::Moved(d) => {
            pr.add_pressure(&top_face, p).unwrap();
            for &n in &top_nodes {
                pr.prescribe(n, 0, d).unwrap();
            }
        }
    }
    let points = find_contact(&mesh, &body, 1.0);
    pr.add_contact_with(&points, kind, PENALTY, friction(mu))
        .unwrap();
    let sol = pr.solve()?;
    let cs = sol.contact.clone().unwrap();
    // the forces are the master's on the slave: on the block when it is the slave
    let sign = if points.iter().all(|q| q.slave_body == 1) {
        1.0
    } else {
        assert!(points.iter().all(|q| q.slave_body == 0));
        -1.0
    };
    let on_block = |f: [f64; 3]| f.map(|x| sign * x);
    let rel = |pt: &ContactPoint| -> f64 {
        let s: f64 = pt
            .slave
            .iter()
            .map(|(n, v)| v * sol.displacement[*n][0])
            .sum();
        let m: f64 = pt
            .master
            .iter()
            .map(|(n, v)| v * sol.displacement[*n][0])
            .sum();
        sign * (s - m)
    };
    let area: f64 = points.iter().map(|p| p.area).sum();
    let mean_slip = points.iter().map(|p| p.area * rel(p)).sum::<f64>() / area;
    let mut faces: Vec<([f64; 3], f64)> = Vec::new();
    for (i, q) in points.iter().enumerate() {
        let fr = on_block(cs.friction.get(i).copied().unwrap_or_default());
        let across = on_block(cs.forces[i])[2];
        let same = i > 0
            && points[i - 1]
                .slave
                .iter()
                .map(|x| x.0)
                .eq(q.slave.iter().map(|x| x.0));
        match faces.last_mut() {
            Some((f, nn)) if same => {
                *f = sum(&[*f, fr]);
                *nn += across;
            }
            _ => faces.push((fr, across)),
        }
    }
    Ok(OnPlane {
        joint: on_block(sum(&cs.forces)),
        friction: on_block(sum(&cs.friction)),
        faces,
        top_reaction_x: top_nodes.iter().map(|n| sol.reaction[*n][0]).sum(),
        top_u: top_nodes
            .iter()
            .map(|n| sol.displacement[*n][0])
            .sum::<f64>()
            / top_nodes.len() as f64,
        cs,
        mean_slip,
        points,
    })
}

#[test]
fn a_block_pulled_below_mu_n_sticks_and_the_joint_carries_the_pull() {
    let (mu, p) = (0.3, 10.0);
    let n = p * FOOT;
    let t = 0.2 * mu * n;
    let r = on_plane(ContactKind::Friction, mu, p, Pull::Force(t)).unwrap();
    // the block is held only through the joint: it carries the load exactly
    assert!(near(r.joint[0], -t, 1e-9), "along the faces {:?}", r.joint);
    assert!(near(r.joint[2], n, 1e-9), "across the faces {:?}", r.joint);
    assert!(r.joint[1].abs() < 1e-9 * n);
    let fr = r.friction;
    assert!(near(fr[0], -t, 1e-9) && fr[2].abs() < 1e-9 * n, "{fr:?}");
    // every point sticks, so the springs carry k g: the mean relative displacement is T / (k A)
    assert_eq!(count(&r.cs, Grip::Stick), r.points.len());
    assert!(r.cs.settled);
    let want = t / (PENALTY * FOOT);
    assert!(
        near(r.mean_slip, want, 1e-6),
        "mean slip {} against {want}",
        r.mean_slip
    );
    // and on every face the force along the faces is within mu times its pressing force
    for (f, across) in &r.faces {
        assert!(
            f[0].hypot(f[1]) <= mu * across * (1.0 + 1e-6),
            "{f:?} {across}"
        );
    }
    // the same with a bonded joint: every point presses and sticks, so the same springs
    let b = on_plane(ContactKind::Bonded, 0.0, p, Pull::Force(t)).unwrap();
    assert!(
        near(b.top_u, r.top_u, 1e-9),
        "{} against {}",
        b.top_u,
        r.top_u
    );
}

#[test]
fn a_block_pulled_by_a_force_above_mu_n_slides_away() {
    let (mu, p) = (0.3, 10.0);
    let n = p * FOOT;
    match on_plane(ContactKind::Friction, mu, p, Pull::Force(1.5 * mu * n)) {
        Err(FemError::RigidBodyModes { piece, modes, .. }) => {
            assert_eq!(piece, 1, "the block");
            assert!(
                modes.iter().any(|m| m.contains("translation along X")),
                "{modes:?}"
            );
        }
        other => panic!("no static equilibrium above mu N: {other:?}"),
    }
    // just below the limit it holds (some points at the edges may slip), the joint carrying T
    // just below the limit it holds: the back of the block (pressed less: the pull tips it
    // forward) slips, the front sticks, and the joint carries T
    let t = 0.9 * mu * n;
    let r = on_plane(ContactKind::Friction, mu, p, Pull::Force(t)).unwrap();
    println!(
        "0.9 mu N: {} stick, {} slip, {} passes",
        count(&r.cs, Grip::Stick),
        count(&r.cs, Grip::Slip),
        r.cs.passes
    );
    assert!(r.cs.settled);
    assert!(near(r.joint[0], -t, 1e-9) && near(r.joint[2], n, 1e-9));
    assert!(count(&r.cs, Grip::Stick) > 0 && count(&r.cs, Grip::Slip) > 0);
    // the slipping faces carry mu times their pressing force, the sticking ones less
    for (f, across) in &r.faces {
        assert!(f[0].hypot(f[1]) <= mu * across * (1.0 + 2.0 * FRICTION_TOL));
    }
}

#[test]
fn a_block_dragged_by_its_top_slips_with_mu_n() {
    let (mu, p) = (0.3, 10.0);
    let n = p * FOOT;
    // far past the slip: every point slips, the joint carries mu N along the faces
    let r = on_plane(ContactKind::Friction, mu, p, Pull::Moved(0.01)).unwrap();
    assert!(r.cs.settled, "{} passes", r.cs.passes);
    assert_eq!(count(&r.cs, Grip::Slip), r.points.len());
    let fr = r.friction;
    println!(
        "dragged: friction {fr:?}, joint {:?}, top held with {} ({} passes)",
        r.joint, r.top_reaction_x, r.cs.passes
    );
    // the pressing force is p A exactly (nothing else holds the block across the faces)
    assert!(near(r.joint[2], n, 1e-9));
    assert!(
        near(fr[0], -mu * n, 2.0 * FRICTION_TOL),
        "friction {fr:?} against {}",
        -mu * n
    );
    assert!(fr[1].abs() < 1e-6 * n);
    // what drags the top is what the friction holds back
    assert!(near(r.top_reaction_x, mu * n, 2.0 * FRICTION_TOL));
    // on every face the slip force is mu times the face's normal force, against the slip
    for (f, across) in &r.faces {
        assert!(near(f[0].hypot(f[1]), mu * across, 2e-3), "{f:?} {across}");
        assert!(f[0] < 0.0);
    }
    // the block has moved along with its top, far more than the springs could stretch
    assert!(r.mean_slip > 100.0 * mu * n / (PENALTY * FOOT));
    // dragged only a little (well below the elastic shear of the block at mu N): it sticks
    let s = on_plane(ContactKind::Friction, mu, p, Pull::Moved(1e-5)).unwrap();
    assert_eq!(count(&s.cs, Grip::Slip), 0);
    let held = -s.friction[0];
    assert!(held > 0.0 && held < mu * n, "held {held}");
    assert!(near(s.top_reaction_x, held, 1e-9));
    // twice the friction coefficient, twice the force
    let r2 = on_plane(ContactKind::Friction, 2.0 * mu, p, Pull::Moved(0.01)).unwrap();
    assert!(near(r2.friction[0], -2.0 * mu * n, 2.0 * FRICTION_TOL));
}

/// A cantilever along x (200 long, 20 wide in y) of two layers 5 deep, clamped at x = 0, `F`
/// down on the end face of the top layer and the two layers squeezed by `squeeze` on the top
/// and bottom faces; joined by `kind` with the coefficient `mu`. The tip deflection (down) and
/// what the contact did.
fn layers(kind: ContactKind, mu: f64, squeeze: f64) -> (f64, ContactSolution) {
    let (mesh, body) = TetMesh::merged(&[
        block([200.0, 20.0, 5.0], [40, 4, 2], [0.0; 3]),
        block([200.0, 20.0, 5.0], [40, 4, 2], [0.0, 0.0, 5.0]),
    ])
    .unwrap();
    let mut pr = Problem::new(&mesh, Material::new(E, NU).unwrap());
    pr.fix(&mesh.nodes_where(|q| q[0].abs() < 1e-9), [true; 3])
        .unwrap();
    let end = mesh.faces_where(|c, n| (c[0] - 200.0).abs() < 1e-9 && n[0] > 0.99 && c[2] > 5.0);
    pr.add_traction(&end, [0.0, 0.0, -100.0 / (20.0 * 5.0)])
        .unwrap();
    if squeeze > 0.0 {
        let outer = mesh.faces_where(|c, n| {
            ((c[2] - 10.0).abs() < 1e-9 && n[2] > 0.99) || (c[2].abs() < 1e-9 && n[2] < -0.99)
        });
        pr.add_pressure(&outer, squeeze).unwrap();
    }
    let points = find_contact(&mesh, &body, 1.0);
    pr.add_contact_with(&points, kind, 1e3 * E / 5.0, friction(mu))
        .unwrap();
    let sol = pr.solve().unwrap();
    let tip = mesh.nodes_where(|q| (q[0] - 200.0).abs() < 1e-9);
    let w = -tip.iter().map(|n| sol.displacement[*n][2]).sum::<f64>() / tip.len() as f64;
    (w, sol.contact.unwrap())
}

#[test]
fn squeezed_layers_bend_between_frictionless_and_bonded_as_the_friction_passes_shear() {
    let (f, l, b, h, p): (f64, f64, f64, f64, f64) = (100.0, 200.0, 20.0, 10.0, 1.0);
    let g = E / (2.0 * (1.0 + NU));
    let bending = f * l.powi(3) / (3.0 * E * (b * h.powi(3) / 12.0));
    let shear = f * l / (5.0 / 6.0 * g * b * h);
    // the hand calculation: the shear flow mu p b, capped by full composite action
    let hand = |mu: f64| (1.0 - mu * p * b * h / (2.0 * f)).max(0.25) * 4.0 * bending + shear;
    let (loose, _) = layers(ContactKind::Frictionless, 0.0, p);
    let (bonded, _) = layers(ContactKind::Bonded, 0.0, p);
    println!(
        "loose {loose:.5} (hand {:.5}), bonded {bonded:.5} (hand {:.5})",
        hand(0.0),
        hand(10.0)
    );
    assert!(near(loose, hand(0.0), 0.03));
    assert!(near(bonded, hand(10.0), 0.02));
    let mut last = f64::INFINITY;
    for mu in [0.1, 0.25, 0.5, 2.0] {
        let (w, cs) = layers(ContactKind::Friction, mu, p);
        // the hand value scaled between the two finite element limits (their mesh error apart)
        let share = (hand(0.0) - hand(mu)) / (hand(0.0) - hand(10.0));
        let between = loose - share * (loose - bonded);
        println!(
            "mu {mu}: tip {w:.5}, hand {:.5}, between the limits {between:.5}; {} stick, {} slip, {} passes, settled {}",
            hand(mu),
            count(&cs, Grip::Stick),
            count(&cs, Grip::Slip),
            cs.passes,
            cs.settled
        );
        assert!(cs.settled, "mu {mu}");
        assert!(
            w < last && w < loose && w >= bonded * (1.0 - 1e-6),
            "mu {mu}: {w}"
        );
        assert!(near(w, hand(mu), 0.04), "mu {mu}: {w} against {}", hand(mu));
        assert!(
            (w - between).abs() < 0.03 * (loose - bonded),
            "mu {mu}: {w} against {between}"
        );
        if mu < 0.75 {
            // the demand (0.75 MPa) is above what the friction holds: nearly everything slips,
            // and the friction passes mu p over the joint along x
            assert!(count(&cs, Grip::Slip) > 9 * cs.grip.len() / 10);
            let along: f64 = -sum(&cs.friction)[0];
            println!(
                "  friction along x {along:.2} N, mu p A = {:.2} N",
                mu * p * l * b
            );
            // (the load at the tip presses the layers a little more there)
            assert!(near(along.abs(), mu * p * l * b, 0.01), "{along}");
        }
        last = w;
    }
}

#[test]
fn no_friction_is_frictionless_and_a_very_large_one_is_bonded() {
    let p = 1.0;
    let (loose, lc) = layers(ContactKind::Frictionless, 0.0, p);
    let (zero, zc) = layers(ContactKind::Friction, 0.0, p);
    assert_eq!(zero, loose, "mu = 0 is the frictionless contact");
    assert_eq!(zc.forces, lc.forces);
    assert_eq!(
        zc.passes, lc.passes,
        "the same passes, not a detour through sticking"
    );
    assert!(zc.grip.is_empty() && zc.friction.is_empty());
    let (tiny, _) = layers(ContactKind::Friction, 1e-4, p);
    let (bonded, _) = layers(ContactKind::Bonded, 0.0, p);
    assert!(
        (tiny - loose).abs() < 1e-3 * (loose - bonded),
        "{tiny} against {loose}"
    );
    let (huge, hc) = layers(ContactKind::Friction, 1e3, p);
    assert_eq!(count(&hc, Grip::Stick), hc.grip.len());
    assert!(near(huge, bonded, 1e-6), "{huge} against {bonded}");
    // a negative or broken coefficient is refused
    let (mesh, body) = TetMesh::merged(&[
        block([10.0; 3], [1, 1, 1], [0.0; 3]),
        block([10.0; 3], [1, 1, 1], [0.0, 0.0, 10.0]),
    ])
    .unwrap();
    let mut pr = Problem::new(&mesh, Material::new(E, NU).unwrap());
    let points = find_contact(&mesh, &body, 1.0);
    for bad in [-0.1, f64::NAN, f64::INFINITY] {
        assert!(matches!(
            pr.add_contact_with(&points, ContactKind::Friction, 1e6, friction(bad)),
            Err(FemError::BadInput(_))
        ));
    }
}
