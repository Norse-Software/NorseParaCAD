//! The cases of the kernel measurement (`tests/measured.rs`): each has a shape to make and the
//! answer worked out by hand. Lengths are in millimetres. `docs/KERNEL-MEASURED.md` has the results.

use std::f64::consts::PI;

use sf_kernel::sweeps::{SweepGuide, guided_sweep};
use sf_kernel::{
    BoolOp, ChamferSides, KernelError, Shape, ShellSide, arc_edge, boolean, box_shape, chamfer,
    chamfer_sides, circle_edge, circle_face, circle_wire, cylinder, draft, extrude, fillet,
    helix_wire, line_edge, loft, polygon_face, polygon_face_with_holes, polyline_wire, shell,
    shell_sided, sphere, surface, sweep, sweep_pipe, torus, unify, wire_of,
};

pub type Made = Result<Shape, KernelError>;

/// What a case must come to.
#[derive(Debug, Clone)]
pub enum Want {
    /// One of these volumes (more than one where two conventions are both right).
    Volume(Vec<f64>),
    /// The request cannot be done: the kernel must say no.
    Refuse,
    /// No, or a shape with one of these volumes (the request is at the limit of what has meaning).
    RefuseOr(Vec<f64>),
}

pub struct Case {
    pub group: &'static str,
    pub name: String,
    pub make: Box<dyn Fn() -> Made>,
    pub want: Want,
    /// Relative tolerance on the volume (plus 1e-9 mm³ absolute).
    pub tol: f64,
    /// Points that must be inside (`true`) or outside (`false`) the result.
    pub probes: Vec<([f64; 3], bool)>,
    /// Part of the subset that runs as a normal test.
    pub quick: bool,
}

#[derive(Default)]
pub struct Cases(pub Vec<Case>);

impl Cases {
    fn add(
        &mut self,
        group: &'static str,
        name: impl Into<String>,
        want: Want,
        make: impl Fn() -> Made + 'static,
    ) -> &mut Case {
        self.0.push(Case {
            group,
            name: name.into(),
            make: Box::new(make),
            want,
            tol: 1e-6,
            probes: Vec::new(),
            quick: false,
        });
        let at = self.0.len() - 1;
        &mut self.0[at]
    }
}

impl Case {
    fn quick(&mut self) -> &mut Case {
        self.quick = true;
        self
    }
    fn tol(&mut self, tol: f64) -> &mut Case {
        self.tol = tol;
        self
    }
    fn probe(&mut self, point: [f64; 3], inside: bool) -> &mut Case {
        self.probes.push((point, inside));
        self
    }
}

fn v(x: f64) -> Want {
    Want::Volume(vec![x])
}

// ------------------------------------------------------------------ bodies

/// The standard block.
const A: f64 = 40.0;
const B: f64 = 30.0;
const C: f64 = 20.0;
const BLOCK: f64 = A * B * C;

fn block() -> Made {
    box_shape(A, B, C, [0.0; 3], false)
}

fn cube(s: f64) -> Made {
    box_shape(s, s, s, [0.0; 3], false)
}

fn prism(points: &[[f64; 2]], h: f64) -> Made {
    let pts: Vec<[f64; 3]> = points.iter().map(|p| [p[0], p[1], 0.0]).collect();
    extrude(&polygon_face(&pts)?, [0.0, 0.0, 1.0], h)
}

/// An L: a 40 x 10 foot and a 10 x 20 upright on it. Area 400 + 200 = 600.
const ELL: [[f64; 2]; 6] = [
    [0.0, 0.0],
    [40.0, 0.0],
    [40.0, 10.0],
    [10.0, 10.0],
    [10.0, 30.0],
    [0.0, 30.0],
];
const ELL_AREA: f64 = 600.0;

/// Cylinder radius and height used by the round cases.
const CR: f64 = 10.0;
const CH: f64 = 25.0;

fn can() -> Made {
    cylinder(CR, CH, [0.0; 3], [0.0, 0.0, 1.0])
}

/// The block with a through hole of radius `r` down the middle.
fn holed(r: f64) -> Made {
    let tool = cylinder(r, 30.0, [20.0, 15.0, -5.0], [0.0, 0.0, 1.0])?;
    Ok(unify(&boolean(&block()?, &tool, BoolOp::Cut)?))
}

fn picks(shape: &Shape, faces: bool, at: &[[f64; 3]]) -> Result<Vec<usize>, KernelError> {
    let all = if faces {
        shape.faces()?
    } else {
        shape.edges()?
    };
    let mut centres = Vec::new();
    for s in &all {
        let b = s.bounding_box()?;
        centres.push(b.map(|b| [0, 1, 2].map(|k| 0.5 * (b.min[k] + b.max[k]))));
    }
    at.iter()
        .map(|p| {
            centres
                .iter()
                .position(|c| c.is_some_and(|c| (0..3).all(|k| (c[k] - p[k]).abs() < 1e-4)))
                .ok_or_else(|| KernelError(format!("HARNESS: nothing at {p:?}")))
        })
        .collect()
}

fn fil(body: Made, at: &[[f64; 3]], r: f64) -> Made {
    let body = body?;
    fillet(&body, &picks(&body, false, at)?, r)
}

fn cham(body: Made, at: &[[f64; 3]], d: f64) -> Made {
    let body = body?;
    chamfer(&body, &picks(&body, false, at)?, d)
}

fn sides(body: Made, at: &[[f64; 3]], s: ChamferSides, flip: bool) -> Made {
    let body = body?;
    chamfer_sides(&body, &picks(&body, false, at)?, s, flip)
}

fn box_edges(a: f64, b: f64, c: f64) -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    for u in [0.0, 1.0] {
        for w in [0.0, 1.0] {
            out.push([a / 2.0, u * b, w * c]);
            out.push([u * a, b / 2.0, w * c]);
            out.push([u * a, w * b, c / 2.0]);
        }
    }
    out
}

/// The top edge along x at y = 0.
const TOP_FRONT: [f64; 3] = [20.0, 0.0, 20.0];
const TOP_BACK: [f64; 3] = [20.0, 30.0, 20.0];
/// The three edges at the origin.
const CORNER: [[f64; 3]; 3] = [[20.0, 0.0, 0.0], [0.0, 15.0, 0.0], [0.0, 0.0, 10.0]];
const UPRIGHTS: [[f64; 3]; 4] = [
    [0.0, 0.0, 10.0],
    [40.0, 0.0, 10.0],
    [0.0, 30.0, 10.0],
    [40.0, 30.0, 10.0],
];
const TOP_LOOP: [[f64; 3]; 4] = [
    [20.0, 0.0, 20.0],
    [20.0, 30.0, 20.0],
    [0.0, 15.0, 20.0],
    [40.0, 15.0, 20.0],
];

// ------------------------------------------------------------------ formulas

/// Cross-section area a rolling ball of radius `r` takes off a right-angled edge: the square
/// r x r less the quarter disc.
fn spandrel(r: f64) -> f64 {
    r * r * (1.0 - PI / 4.0)
}

/// Distance of that area's centroid from either face: (r*r*r/2 - quarter disc moment) / area
/// = r (10 - 3 pi) / (3 (4 - pi)).
fn spandrel_centre(r: f64) -> f64 {
    r * (10.0 - 3.0 * PI) / (3.0 * (4.0 - PI))
}

/// Integral of sqrt(r^2 - u^2) from 0 to x.
fn disc_part(r: f64, x: f64) -> f64 {
    0.5 * (x * (r * r - x * x).max(0.0).sqrt() + r * r * (x / r).clamp(-1.0, 1.0).asin())
}

/// Volume of the block with all twelve edges rounded: the inner box grown by a ball (Steiner).
fn rounded_box(a: f64, b: f64, c: f64, r: f64) -> f64 {
    let (x, y, z) = (a - 2.0 * r, b - 2.0 * r, c - 2.0 * r);
    x * y * z
        + 2.0 * r * (x * y + x * z + y * z)
        + PI * r * r * (x + y + z)
        + 4.0 / 3.0 * PI * r * r * r
}

/// Area of a rectangle a x b with corner radius r.
fn rounded_rect(a: f64, b: f64, r: f64) -> f64 {
    a * b - (4.0 - PI) * r * r
}

// ------------------------------------------------------------------ fillet

fn fillets(c: &mut Cases) {
    const G: &str = "fillet";
    let one = |r: f64| BLOCK - A * spandrel(r);
    for r in [0.001, 0.1, 1.0, 5.0, 10.0, 19.0, 19.999] {
        let case = c.add(G, format!("one edge r={r}"), v(one(r)), move || {
            fil(block(), &[TOP_FRONT], r)
        });
        if r == 5.0 {
            case.quick()
                .probe([20.0, 0.2, 19.8], false)
                .probe([20.0, 0.2, 1.0], true);
        }
    }
    // r = C: the round takes the whole front face
    c.add(G, "one edge r=20 (the whole face)", v(one(20.0)), || {
        fil(block(), &[TOP_FRONT], 20.0)
    });
    // r > C: the ball rolls on the top face and on the bottom edge (a cliff edge), or no.
    // Its centre is y0 = sqrt(r^2 - (r-C)^2) from the front; kept under the arc up to y0.
    for r in [20.001, 25.0] {
        let y0 = (r * r - (r - C) * (r - C)).sqrt();
        let kept = (C - r) * y0 + disc_part(r, y0);
        c.add(
            G,
            format!("one edge r={r} (more than the face)"),
            Want::RefuseOr(vec![BLOCK - A * (C * y0 - kept)]),
            move || fil(block(), &[TOP_FRONT], r),
        );
    }
    c.add(G, "one edge r=200 (nonsense)", Want::Refuse, || {
        fil(block(), &[TOP_FRONT], 200.0)
    });
    let two = |r: f64| BLOCK - 2.0 * A * spandrel(r);
    for r in [5.0, 14.999, 15.0] {
        c.add(
            G,
            format!("two facing edges r={r} on a 30 face"),
            v(two(r)),
            move || fil(block(), &[TOP_FRONT, TOP_BACK], r),
        );
    }
    // past half the width the two rounds cross: a pointed top, or no
    for r in [15.001, 18.0] {
        // height under the two arcs, twice the half-width (u = r - y runs from r - 15 to r)
        let kept = 2.0 * ((C - r) * (B / 2.0) + disc_part(r, r) - disc_part(r, r - B / 2.0));
        c.add(
            G,
            format!("two facing edges r={r} crossing on a 30 face"),
            Want::RefuseOr(vec![A * kept]),
            move || fil(block(), &[TOP_FRONT, TOP_BACK], r),
        );
    }
    // three edges in a corner: each cylinder runs for its length less r, the corner is a cube
    // r^3 less an eighth of a ball
    let corner =
        |r: f64| BLOCK - spandrel(r) * (A + B + C - 3.0 * r) - r * r * r * (1.0 - PI / 6.0);
    for r in [1.0, 5.0, 12.0, 19.999, 20.0] {
        let case = c.add(
            G,
            format!("three edges in a corner r={r}"),
            v(corner(r)),
            move || fil(block(), &CORNER, r),
        );
        if r == 5.0 {
            case.quick();
        }
    }
    for r in [1.0, 5.0, 9.0, 9.999, 10.0] {
        let case = c.add(
            G,
            format!("all twelve edges r={r}"),
            v(rounded_box(A, B, C, r)),
            move || fil(block(), &box_edges(A, B, C), r),
        );
        if r == 5.0 {
            case.quick();
        }
    }
    c.add(
        G,
        "all twelve edges r=10.5 (over half the height)",
        Want::Refuse,
        || fil(block(), &box_edges(A, B, C), 10.5),
    )
    .quick();
    for r in [3.0, 14.999, 15.0] {
        c.add(
            G,
            format!("four uprights r={r}"),
            v(C * rounded_rect(A, B, r)),
            move || fil(block(), &UPRIGHTS, r),
        );
    }
    c.add(G, "four uprights r=15.5", Want::Refuse, || {
        fil(block(), &UPRIGHTS, 15.5)
    });
    // a tangent chain: round the uprights with R, then pick one top edge; the round runs on
    // round the loop. Removed: the area along the straight runs, and turned about each corner
    // axis at the radius of its centroid (Pappus).
    let chain = |big: f64, r: f64| {
        let straight = 2.0 * (A - 2.0 * big) + 2.0 * (B - 2.0 * big);
        C * rounded_rect(A, B, big)
            - spandrel(r) * (straight + 2.0 * PI * (big - spandrel_centre(r)))
    };
    for (big, r) in [
        (8.0, 0.5),
        (8.0, 3.0),
        (8.0, 7.999),
        (8.0, 8.0),
        (12.0, 5.0),
    ] {
        let case = c.add(
            G,
            format!("tangent chain: corners {big}, top r={r}"),
            v(chain(big, r)),
            move || fil(fil(block(), &UPRIGHTS, big), &[TOP_FRONT], r),
        );
        if r == 3.0 {
            case.quick();
        }
    }
    // cylinder rim
    let rim = |r: f64| PI * CR * CR * CH - spandrel(r) * 2.0 * PI * (CR - spandrel_centre(r));
    for r in [0.01, 2.0, 9.0, 9.999, 10.0] {
        let case = c.add(G, format!("cylinder rim r={r}"), v(rim(r)), move || {
            fil(can(), &[[0.0, 0.0, CH]], r)
        });
        if r == 2.0 {
            case.quick();
        }
    }
    c.add(
        G,
        "cylinder rim r=10.5 (over the radius)",
        Want::Refuse,
        || fil(can(), &[[0.0, 0.0, CH]], 10.5),
    );
    // the rim of a hole: the centroid lies outside the hole
    let lip = |hr: f64, r: f64| {
        BLOCK - PI * hr * hr * C - spandrel(r) * 2.0 * PI * (hr + spandrel_centre(r))
    };
    for r in [1.0, 5.0, 9.999] {
        c.add(
            G,
            format!("hole rim (hole 5) r={r}"),
            v(lip(5.0, r)),
            move || fil(holed(5.0), &[[20.0, 15.0, C]], r),
        );
    }
    // an inside edge gains material
    for r in [1.0, 5.0, 9.999, 10.0] {
        let case = c.add(
            G,
            format!("inside edge of an L r={r}"),
            v(20.0 * (ELL_AREA + spandrel(r))),
            move || fil(prism(&ELL, 20.0), &[[10.0, 10.0, 10.0]], r),
        );
        if r == 5.0 {
            case.quick();
        }
    }
    // corners that are not square: area taken off an edge of inside angle t is
    // r^2 (cot(t/2) - (pi - t)/2)
    let wedge = |deg: f64, r: f64| {
        let t = deg.to_radians();
        r * r * (1.0 / (t / 2.0).tan() - (PI - t) / 2.0)
    };
    for (deg, r) in [
        (10.0, 0.5),
        (30.0, 2.0),
        (60.0, 2.0),
        (120.0, 5.0),
        (170.0, 20.0),
    ] {
        // an isosceles triangle with the angle `deg` at the origin and legs of 40
        let h = f64::to_radians(deg);
        let tip = [40.0 * h.cos(), 40.0 * h.sin()];
        let area = 0.5 * 40.0 * tip[1];
        c.add(
            G,
            format!("edge of {deg} degrees r={r}"),
            v(20.0 * (area - wedge(deg, r))),
            move || {
                fil(
                    prism(&[[0.0, 0.0], [40.0, 0.0], tip], 20.0),
                    &[[0.0, 0.0, 10.0]],
                    r,
                )
            },
        );
    }
    // thin and large
    for t in [0.1, 0.001] {
        c.add(
            G,
            format!("uprights of a plate {t} thick, r=5"),
            v(t * rounded_rect(A, B, 5.0)),
            move || {
                let up: Vec<[f64; 3]> = UPRIGHTS.iter().map(|p| [p[0], p[1], t / 2.0]).collect();
                fil(box_shape(A, B, t, [0.0; 3], false), &up, 5.0)
            },
        );
    }
    for t in [1.0, 0.01] {
        c.add(
            G,
            format!("top edge of a plate {t} thick, r={t}"),
            v(A * B * t - A * spandrel(t)),
            move || fil(box_shape(A, B, t, [0.0; 3], false), &[[20.0, 0.0, t]], t),
        );
    }
    for (s, r) in [(0.01, 0.002), (10000.0, 100.0), (10000.0, 0.01)] {
        c.add(
            G,
            format!("edge of a cube {s}, r={r}"),
            v(s * s * s - s * spandrel(r)),
            move || fil(cube(s), &[[s / 2.0, 0.0, s]], r),
        );
    }
}

// ------------------------------------------------------------------ chamfer, equal

fn chamfers(c: &mut Cases) {
    const G: &str = "chamfer-equal";
    let one = |d: f64| BLOCK - A * d * d / 2.0;
    for d in [0.001, 1.0, 5.0, 19.999, 20.0] {
        let case = c.add(G, format!("one edge d={d}"), v(one(d)), move || {
            cham(block(), &[TOP_FRONT], d)
        });
        if d == 5.0 {
            case.quick();
        }
    }
    // past the face the cutting plane leaves through the bottom: a trapezium is left, or no
    let d = 20.5;
    c.add(
        G,
        "one edge d=20.5 (more than the face)",
        Want::RefuseOr(vec![BLOCK - A * (d * d - 0.5 * 0.5) / 2.0]),
        move || cham(block(), &[TOP_FRONT], d),
    );
    c.add(G, "one edge d=300 (nonsense)", Want::Refuse, || {
        cham(block(), &[TOP_FRONT], 300.0)
    });
    for d in [5.0, 14.999, 15.0] {
        c.add(
            G,
            format!("two facing edges d={d} on a 30 face"),
            v(BLOCK - A * d * d),
            move || cham(block(), &[TOP_FRONT, TOP_BACK], d),
        );
    }
    // crossing: the two triangles overlap in a triangle of base 2d-30 and half that height
    let d = 17.0;
    c.add(
        G,
        "two facing edges d=17 crossing on a 30 face",
        Want::RefuseOr(vec![
            BLOCK - A * (d * d - (2.0 * d - B) * (2.0 * d - B) / 4.0),
        ]),
        move || cham(block(), &[TOP_FRONT, TOP_BACK], d),
    );
    // three edges in a corner. Mitred: three wedges, each pair shares d^3/3, all three d^3/4.
    // With a flat corner face through (d,d,0), (d,0,d), (0,d,d) a further d^3/12 goes.
    let corner = |d: f64| {
        let mitre = BLOCK - d * d / 2.0 * (A + B + C) + 3.0 * d * d * d / 4.0;
        vec![mitre, mitre - d * d * d / 12.0]
    };
    for d in [1.0, 5.0, 12.0, 19.0] {
        let case = c.add(
            G,
            format!("three edges in a corner d={d}"),
            Want::Volume(corner(d)),
            move || cham(block(), &CORNER, d),
        );
        if d == 5.0 {
            case.quick();
        }
    }
    // all twelve: the same at eight corners
    let all = |d: f64| {
        let mitre = BLOCK - 2.0 * d * d * (A + B + C) + 6.0 * d * d * d;
        vec![mitre, mitre - 8.0 * d * d * d / 12.0]
    };
    for d in [1.0, 5.0, 9.999, 10.0] {
        c.add(
            G,
            format!("all twelve edges d={d}"),
            Want::Volume(all(d)),
            move || cham(block(), &box_edges(A, B, C), d),
        );
    }
    for d in [3.0, 15.0] {
        c.add(
            G,
            format!("four uprights d={d}"),
            v(BLOCK - C * 2.0 * d * d),
            move || cham(block(), &UPRIGHTS, d),
        );
    }
    // four top edges: the section at depth h is (A - 2s)(B - 2s), s = d - h
    for d in [2.0, 15.0] {
        c.add(
            G,
            format!("top loop of the block d={d}"),
            v(BLOCK - (d * d * (A + B) - 4.0 * d * d * d / 3.0)),
            move || cham(block(), &TOP_LOOP, d),
        );
    }
    // tangent chain: a triangle d x d whose centroid is d/3 in from each face
    let chain = |big: f64, d: f64| {
        let straight = 2.0 * (A - 2.0 * big) + 2.0 * (B - 2.0 * big);
        C * rounded_rect(A, B, big) - d * d / 2.0 * (straight + 2.0 * PI * (big - d / 3.0))
    };
    for d in [2.0, 8.0] {
        let case = c.add(
            G,
            format!("tangent chain: corners 8, top d={d}"),
            v(chain(8.0, d)),
            move || cham(fil(block(), &UPRIGHTS, 8.0), &[TOP_FRONT], d),
        );
        if d == 2.0 {
            case.quick();
        }
    }
    let rim = |d: f64| PI * CR * CR * CH - d * d / 2.0 * 2.0 * PI * (CR - d / 3.0);
    for d in [1.0, 9.999, 10.0] {
        c.add(G, format!("cylinder rim d={d}"), v(rim(d)), move || {
            cham(can(), &[[0.0, 0.0, CH]], d)
        });
    }
    c.add(G, "cylinder rim d=10.5", Want::Refuse, || {
        cham(can(), &[[0.0, 0.0, CH]], 10.5)
    })
    .quick();
    for d in [1.0, 9.999] {
        c.add(
            G,
            format!("hole rim (hole 5) d={d}"),
            v(BLOCK - PI * 25.0 * C - d * d / 2.0 * 2.0 * PI * (5.0 + d / 3.0)),
            move || cham(holed(5.0), &[[20.0, 15.0, C]], d),
        );
    }
    c.add(
        G,
        "inside edge of an L d=5",
        v(20.0 * (ELL_AREA + 12.5)),
        || cham(prism(&ELL, 20.0), &[[10.0, 10.0, 10.0]], 5.0),
    );
}

// ------------------------------------------------------------------ chamfer, two distances

fn chamfer_two(c: &mut Cases) {
    const G: &str = "chamfer-two";
    // the reference face of a top edge is the top: `first` goes along y, `second` down
    let one = |d1: f64, d2: f64| BLOCK - A * d1 * d2 / 2.0;
    let pairs = [
        (1.0, 2.0),
        (5.0, 10.0),
        (10.0, 5.0),
        (0.001, 19.0),
        (29.0, 0.001),
        (29.999, 19.999),
        (30.0, 20.0),
    ];
    for (d1, d2) in pairs {
        for flip in [false, true] {
            // flipped, `first` is measured down the front face (20) and `second` along the top
            let (down, along) = if flip { (d1, d2) } else { (d2, d1) };
            if flip && (down > C || along > B) {
                continue;
            }
            let case = c.add(
                G,
                format!("one edge {d1} x {d2} flip={flip}"),
                v(one(d1, d2)),
                move || {
                    sides(
                        block(),
                        &[TOP_FRONT],
                        ChamferSides::TwoDistances {
                            first: d1,
                            second: d2,
                        },
                        flip,
                    )
                },
            );
            if d1 == 5.0 {
                // just inside the corner that was cut, and just under the cut on the other side
                case.quick()
                    .probe([20.0, along * 0.3, C - down * 0.3], false)
                    .probe([20.0, along * 0.7, C - down * 0.7], true);
            }
        }
    }
    for (d1, d2) in [(31.0, 5.0), (5.0, 21.0)] {
        // the cut leaves through the far face: a trapezium in place of the triangle, or no
        let removed = if d1 > B {
            d1 * d2 / 2.0 - (d1 - B) * (d2 * (d1 - B) / d1) / 2.0
        } else {
            d1 * d2 / 2.0 - (d2 - C) * (d1 * (d2 - C) / d2) / 2.0
        };
        c.add(
            G,
            format!("one edge {d1} x {d2} (past the face)"),
            Want::RefuseOr(vec![BLOCK - A * removed]),
            move || {
                sides(
                    block(),
                    &[TOP_FRONT],
                    ChamferSides::TwoDistances {
                        first: d1,
                        second: d2,
                    },
                    false,
                )
            },
        );
    }
    // four top edges, inset d1 (1 - h/d2) at depth h: removed d2 ((A+B) d1 - 4 d1^2 / 3)
    for (d1, d2) in [(3.0, 6.0), (6.0, 3.0), (15.0, 19.0)] {
        c.add(
            G,
            format!("top loop {d1} x {d2}"),
            v(BLOCK - d2 * ((A + B) * d1 - 4.0 * d1 * d1 / 3.0)),
            move || {
                sides(
                    block(),
                    &TOP_LOOP,
                    ChamferSides::TwoDistances {
                        first: d1,
                        second: d2,
                    },
                    false,
                )
            },
        );
    }
    // round a cylinder rim: d1 across the top, d2 down the side; centroid d1/3 in from the rim
    for (d1, d2) in [(2.0, 5.0), (10.0, 5.0)] {
        c.add(
            G,
            format!("cylinder rim {d1} x {d2}"),
            v(PI * CR * CR * CH - d1 * d2 / 2.0 * 2.0 * PI * (CR - d1 / 3.0)),
            move || {
                sides(
                    can(),
                    &[[0.0, 0.0, CH]],
                    ChamferSides::TwoDistances {
                        first: d1,
                        second: d2,
                    },
                    false,
                )
            },
        );
    }
}

// ------------------------------------------------------------------ chamfer, angle

fn chamfer_angle(c: &mut Cases) {
    const G: &str = "chamfer-angle";
    let cut = |d: f64, deg: f64| {
        move || {
            sides(
                block(),
                &[TOP_FRONT],
                ChamferSides::DistanceAngle {
                    distance: d,
                    angle_deg: deg,
                },
                false,
            )
        }
    };
    // along the top d, down the front d tan(angle)
    for (d, deg) in [
        (10.0, 0.01),
        (10.0, 1.0),
        (10.0, 15.0),
        (10.0, 30.0),
        (10.0, 45.0),
        (10.0, 60.0),
        (5.0, 75.0),
        (0.3, 89.0),
        (19.999, 45.0),
        (20.0, 45.0),
        (30.0, 30.0),
    ] {
        let t = f64::to_radians(deg).tan();
        let case = c.add(
            G,
            format!("one edge {d} at {deg} degrees"),
            v(BLOCK - A * d * d * t / 2.0),
            cut(d, deg),
        );
        if deg == 30.0 && d == 10.0 {
            case.quick().probe([20.0, 2.0, 19.0], false);
        }
    }
    // the plane leaves through the bottom: removed C d - C^2 / (2 tan)
    for (d, deg) in [(10.0, 75.0), (25.0, 45.0)] {
        let t = f64::to_radians(deg).tan();
        c.add(
            G,
            format!("one edge {d} at {deg} degrees (past the face)"),
            Want::RefuseOr(vec![BLOCK - A * (C * d - C * C / (2.0 * t))]),
            cut(d, deg),
        );
    }
    c.add(G, "one edge at 90 degrees", Want::Refuse, cut(5.0, 90.0));
    for (d, deg) in [(3.0, 30.0), (2.0, 70.0)] {
        let t = f64::to_radians(deg).tan();
        c.add(
            G,
            format!("cylinder rim {d} at {deg} degrees"),
            v(PI * CR * CR * CH - d * d * t / 2.0 * 2.0 * PI * (CR - d / 3.0)),
            move || {
                sides(
                    can(),
                    &[[0.0, 0.0, CH]],
                    ChamferSides::DistanceAngle {
                        distance: d,
                        angle_deg: deg,
                    },
                    false,
                )
            },
        );
    }
}

// ------------------------------------------------------------------ shell

const TOP: [f64; 3] = [20.0, 15.0, 20.0];
const BOTTOM: [f64; 3] = [20.0, 15.0, 0.0];
const FRONT: [f64; 3] = [20.0, 0.0, 10.0];
const RIGHT: [f64; 3] = [40.0, 15.0, 10.0];
const LEFT: [f64; 3] = [0.0, 15.0, 10.0];

fn hollow(body: Made, open: &[[f64; 3]], t: f64) -> Made {
    let body = body?;
    shell(&body, &picks(&body, true, open)?, t)
}

fn hollow_to(body: Made, open: &[[f64; 3]], t: f64, side: ShellSide) -> Made {
    let body = body?;
    shell_sided(&body, &picks(&body, true, open)?, t, side, &[], 0.0)
}

fn shells(c: &mut Cases) {
    const G: &str = "shell";
    let cup = |t: f64| BLOCK - (A - 2.0 * t) * (B - 2.0 * t) * (C - t);
    for t in [0.001, 0.01, 1.0, 5.0, 14.0, 14.999] {
        let case = c.add(G, format!("open box, wall {t}"), v(cup(t)), move || {
            hollow(block(), &[TOP], t)
        });
        if t == 1.0 {
            case.quick()
                .probe([20.0, 15.0, 10.0], false)
                .probe([0.5, 15.0, 10.0], true);
        }
    }
    c.add(
        G,
        "open box, wall 15 (no room left)",
        Want::RefuseOr(vec![BLOCK]),
        || hollow(block(), &[TOP], 15.0),
    );
    c.add(G, "open box, wall 16", Want::Refuse, || {
        hollow(block(), &[TOP], 16.0)
    })
    .quick();
    for t in [1.0, 5.0] {
        c.add(
            G,
            format!("closed box, wall {t}"),
            v(BLOCK - (A - 2.0 * t) * (B - 2.0 * t) * (C - 2.0 * t)),
            move || hollow(block(), &[], t),
        )
        .quick();
        c.add(
            G,
            format!("tube (top and bottom open), wall {t}"),
            v(BLOCK - (A - 2.0 * t) * (B - 2.0 * t) * C),
            move || hollow(block(), &[TOP, BOTTOM], t),
        );
        c.add(
            G,
            format!("three faces open at a corner, wall {t}"),
            v(BLOCK - (A - t) * (B - t) * (C - t)),
            move || hollow(block(), &[TOP, FRONT, RIGHT], t),
        );
        c.add(
            G,
            format!("two facing walls and the top open, wall {t}"),
            v(BLOCK - A * (B - 2.0 * t) * (C - t)),
            move || hollow(block(), &[TOP, LEFT, RIGHT], t),
        );
    }
    // outward: rounded join (the boxes grown by a ball, cut off at the rim) or sharp
    for t in [1.0, 10.0] {
        let round = t * (2.0 * (A * C + B * C) + A * B)
            + PI * t * t / 4.0 * (4.0 * C + 2.0 * A + 2.0 * B)
            + 4.0 * PI * t * t * t / 6.0;
        let sharp = (A + 2.0 * t) * (B + 2.0 * t) * (C + t) - BLOCK;
        c.add(
            G,
            format!("open box, wall {t} outward"),
            Want::Volume(vec![sharp, round]),
            move || hollow_to(block(), &[TOP], t, ShellSide::Outward),
        );
        let (h, o) = (t / 2.0, t / 2.0);
        let inner = BLOCK - (A - 2.0 * h) * (B - 2.0 * h) * (C - h);
        let outer_sharp = (A + 2.0 * o) * (B + 2.0 * o) * (C + o) - BLOCK;
        let outer_round = o * (2.0 * (A * C + B * C) + A * B)
            + PI * o * o / 4.0 * (4.0 * C + 2.0 * A + 2.0 * B)
            + 4.0 * PI * o * o * o / 6.0;
        c.add(
            G,
            format!("open box, wall {t} both ways"),
            Want::Volume(vec![inner + outer_sharp, inner + outer_round]),
            move || hollow_to(block(), &[TOP], t, ShellSide::Both),
        );
    }
    // round things
    for t in [1.0, 9.0, 9.999] {
        c.add(
            G,
            format!("open cylinder, wall {t}"),
            v(PI * CR * CR * CH - PI * (CR - t) * (CR - t) * (CH - t)),
            move || hollow(can(), &[[0.0, 0.0, CH]], t),
        );
    }
    c.add(G, "open cylinder, wall 10.5", Want::Refuse, || {
        hollow(can(), &[[0.0, 0.0, CH]], 10.5)
    })
    .quick();
    for t in [1.0, 9.0] {
        c.add(
            G,
            format!("ball of radius 10, closed wall {t}"),
            v(4.0 / 3.0 * PI * (1000.0 - f64::powi(10.0 - t, 3))),
            move || hollow(sphere(10.0, [0.0; 3]), &[], t),
        );
    }
    // the L: the inner outline is the offset of the outline; at the inside corner it is an arc
    // (true offset, more cavity by t^2 (1 - pi/4)) or sharp
    for t in [1.0, 4.0] {
        let sharp = (40.0 - 2.0 * t) * (10.0 - 2.0 * t) + (10.0 - 2.0 * t) * 20.0;
        let want = [sharp, sharp + spandrel(t)]
            .map(|inner| 20.0 * ELL_AREA - inner * (20.0 - t))
            .to_vec();
        let case = c.add(
            G,
            format!("open L, wall {t}"),
            Want::Volume(want),
            move || hollow(prism(&ELL, 20.0), &[[20.0, 15.0, 20.0]], t),
        );
        if t == 1.0 {
            case.quick();
        }
    }
    c.add(
        G,
        "open L, wall 5.5 (the legs are 10 wide)",
        Want::Refuse,
        || hollow(prism(&ELL, 20.0), &[[20.0, 15.0, 20.0]], 5.5),
    );
    // a tangent chain round the walls; the inner corner radius is R - t, sharp once t >= R
    for (big, t) in [(8.0, 1.0), (8.0, 7.999), (8.0, 8.0), (3.0, 5.0)] {
        let (a, b) = (A - 2.0 * t, B - 2.0 * t);
        let inner = rounded_rect(a, b, f64::max(big - t, 0.0));
        let case = c.add(
            G,
            format!("rounded box (corners {big}), wall {t}"),
            v(C * rounded_rect(A, B, big) - (C - t) * inner),
            move || hollow(fil(block(), &UPRIGHTS, big), &[TOP], t),
        );
        if t == 1.0 {
            case.quick();
        }
    }
    // all edges round: the cavity has the radius R - t
    for t in [1.0, 2.0] {
        let big = 4.0;
        let outer = rounded_box(A, B, C, big);
        let inner = rounded_box(A - 2.0 * t, B - 2.0 * t, C - 2.0 * t, big - t);
        c.add(
            G,
            format!("all edges rounded 4, closed wall {t}"),
            v(outer - inner),
            move || hollow(fil(block(), &box_edges(A, B, C), big), &[], t),
        );
    }
    // a hole through the floor leaves a round boss with its own wall
    for t in [1.0, 3.0] {
        let cavity = ((A - 2.0 * t) * (B - 2.0 * t) - PI * (5.0 + t) * (5.0 + t)) * (C - t);
        c.add(
            G,
            format!("holed box open top, wall {t}"),
            v(BLOCK - PI * 25.0 * C - cavity),
            move || hollow(holed(5.0), &[TOP], t),
        );
    }
}

// ------------------------------------------------------------------ face offset

fn offset(body: Made, faces: &[[f64; 3]], by: &[f64]) -> Made {
    let body = body?;
    surface::offset_faces(&body, &picks(&body, true, faces)?, by)
}

fn offsets(c: &mut Cases) {
    const G: &str = "face-offset";
    for d in [5.0, 0.001, 1000.0, -0.001, -10.0, -19.999] {
        let case = c.add(
            G,
            format!("top of the box by {d}"),
            v(A * B * (C + d)),
            move || offset(block(), &[TOP], &[d]),
        );
        if d == 5.0 {
            case.quick();
        }
    }
    for d in [-20.0, -25.0] {
        c.add(
            G,
            format!("top of the box by {d} (through the floor)"),
            Want::Refuse,
            move || offset(block(), &[TOP], &[d]),
        );
    }
    for (p, q) in [(5.0, 5.0), (-5.0, 8.0), (-19.0, -20.0)] {
        c.add(
            G,
            format!("two facing walls by {p} and {q}"),
            v((A + p + q) * B * C),
            move || offset(block(), &[LEFT, RIGHT], &[p, q]),
        );
    }
    c.add(
        G,
        "top, front and right by 3",
        v(43.0 * 33.0 * 23.0),
        || offset(block(), &[TOP, FRONT, RIGHT], &[3.0, 3.0, 3.0]),
    )
    .quick();
    for d in [2.0, -2.0, -9.999, 30.0] {
        let case = c.add(
            G,
            format!("cylinder side by {d}"),
            v(PI * (CR + d) * (CR + d) * CH),
            move || offset(can(), &[[0.0, 0.0, CH / 2.0]], &[d]),
        );
        if d == 2.0 {
            case.quick();
        }
    }
    // the face of a hole: positive goes into the hole (out of the material)
    for d in [2.0, -5.0, 4.999] {
        c.add(
            G,
            format!("hole of radius 5 by {d}"),
            v(BLOCK - PI * (5.0 - d) * (5.0 - d) * C),
            move || offset(holed(5.0), &[[20.0, 15.0, 10.0]], &[d]),
        );
    }
    c.add(
        G,
        "hole of radius 5 by -15 (breaks the walls)",
        Want::RefuseOr(vec![]),
        || offset(holed(5.0), &[[20.0, 15.0, 10.0]], &[-15.0]),
    );
    c.add(
        G,
        "hole of radius 5 by 5 (closed)",
        Want::RefuseOr(vec![BLOCK]),
        || offset(holed(5.0), &[[20.0, 15.0, 10.0]], &[5.0]),
    );
    // a sloping wall moved d along its normal adds a parallelogram d / sin(slope) wide
    let trap = [[0.0, 0.0], [40.0, 0.0], [30.0, 20.0], [0.0, 20.0]];
    for d in [3.0, -3.0] {
        let sin = 20.0 / 500.0_f64.sqrt();
        c.add(
            G,
            format!("sloping wall by {d}"),
            v(10.0 * (700.0 + d / sin * 20.0)),
            move || offset(prism(&trap, 10.0), &[[35.0, 10.0, 5.0]], &[d]),
        );
    }
    c.add(
        G,
        "top of a box with rounded uprights by 5",
        v(25.0 * rounded_rect(A, B, 8.0)),
        || offset(fil(block(), &UPRIGHTS, 8.0), &[TOP], &[5.0]),
    );
    c.add(
        G,
        "cylinder top by -24.999",
        v(PI * CR * CR * 0.001),
        || offset(can(), &[[0.0, 0.0, CH]], &[-24.999]),
    );
}

// ------------------------------------------------------------------ draft

fn tilt(body: Made, faces: &[[f64; 3]], deg: f64, height: f64) -> Made {
    let body = body?;
    draft(
        &body,
        &picks(&body, true, faces)?,
        [0.0, 0.0, 1.0],
        deg,
        [0.0, 0.0, height],
        [0.0, 0.0, 1.0],
    )
}

fn drafts(c: &mut Cases) {
    const G: &str = "draft";
    const WALLS: [[f64; 3]; 4] = [LEFT, RIGHT, FRONT, [20.0, 30.0, 10.0]];
    for deg in [0.001, 0.01, 0.1, 5.0, 45.0, -30.0] {
        let t = f64::to_radians(deg).tan();
        let exact = BLOCK - B * C * C * t / 2.0;
        // 0.001 degrees is below what the kernel tilts: a refusal that says so is right
        let want = if deg == 0.001 {
            Want::RefuseOr(vec![exact])
        } else {
            v(exact)
        };
        let case = c.add(G, format!("one wall by {deg} degrees"), want, move || {
            tilt(block(), &[RIGHT], deg, 0.0)
        });
        if deg == 5.0 {
            case.quick().probe([39.9, 15.0, 19.0], false);
        }
    }
    // four walls, neutral at the floor: the integral of (A - 2ht)(B - 2ht) over 0..C
    let four = |t: f64| BLOCK - (A + B) * C * C * t + 4.0 * C * C * C * t * t / 3.0;
    for deg in [0.1, 1.0, 5.0, 15.0, 30.0, 36.0, -5.0, -45.0] {
        let t = f64::to_radians(deg).tan();
        let case = c.add(
            G,
            format!("four walls by {deg} degrees"),
            v(four(t)),
            move || tilt(block(), &WALLS, deg, 0.0),
        );
        if deg == 5.0 {
            case.quick();
        }
    }
    // past B / (2 C t) the walls meet in a ridge at h = B / (2t): the integral to h
    for deg in [45.0, 80.0] {
        let t = f64::to_radians(deg).tan();
        let h = B / (2.0 * t);
        let ridge = A * B * h - (A + B) * h * h * t + 4.0 * h * h * h * t * t / 3.0;
        c.add(
            G,
            format!("four walls by {deg} degrees (they meet)"),
            Want::RefuseOr(vec![ridge]),
            move || tilt(block(), &WALLS, deg, 0.0),
        );
    }
    for deg in [5.0, 20.0] {
        let t = f64::to_radians(deg).tan();
        c.add(
            G,
            format!("four walls by {deg}, neutral half way up"),
            v(BLOCK + t * t * C * C * C / 3.0),
            move || tilt(block(), &WALLS, deg, C / 2.0),
        );
        c.add(
            G,
            format!("four walls by {deg}, neutral at the top"),
            v(BLOCK + (A + B) * C * C * t + 4.0 * C * C * C * t * t / 3.0),
            move || tilt(block(), &WALLS, deg, C),
        );
    }
    // a cylinder becomes a cone: pi h (R^2 + R r + r^2) / 3
    for deg in [1.0, 10.0, 21.0, -10.0] {
        let r = CR - CH * f64::to_radians(deg).tan();
        c.add(
            G,
            format!("cylinder side by {deg} degrees"),
            v(PI * CH * (CR * CR + CR * r + r * r) / 3.0),
            move || tilt(can(), &[[0.0, 0.0, CH / 2.0]], deg, 0.0),
        );
    }
    // a hole opens along the pull
    for deg in [2.0, 15.0, -10.0] {
        let r = 5.0 + C * f64::to_radians(deg).tan();
        c.add(
            G,
            format!("hole wall by {deg} degrees"),
            v(BLOCK - PI * C * (25.0 + 5.0 * r + r * r) / 3.0),
            move || tilt(holed(5.0), &[[20.0, 15.0, 10.0]], deg, 0.0),
        );
    }
    // tangent chain: all eight walls; at height h the outline is inset by s = h t
    for deg in [3.0, 15.0] {
        let t = f64::to_radians(deg).tan();
        let big = 8.0;
        let straight = four(t);
        let corners = (4.0 - PI) * (big * big * C - big * t * C * C + t * t * C * C * C / 3.0);
        c.add(
            G,
            format!("tangent chain (corners 8) by {deg} degrees"),
            v(straight - corners),
            move || {
                let body = fil(block(), &UPRIGHTS, big)?;
                let mut walls = Vec::new();
                for (i, f) in body.faces()?.iter().enumerate() {
                    let b = f
                        .bounding_box()?
                        .ok_or_else(|| KernelError("HARNESS".into()))?;
                    if b.max[2] - b.min[2] > 1.0 {
                        walls.push(i);
                    }
                }
                draft(
                    &body,
                    &walls,
                    [0.0, 0.0, 1.0],
                    deg,
                    [0.0; 3],
                    [0.0, 0.0, 1.0],
                )
            },
        );
    }
    c.add(G, "top face (square to the pull)", Want::Refuse, || {
        tilt(block(), &[TOP], 5.0, 0.0)
    });
}

// ------------------------------------------------------------------ boolean, touching

fn booleans(c: &mut Cases) {
    const G: &str = "boolean-tangent";
    // join, cut and intersect of two bodies whose common volume is known
    fn three(
        c: &mut Cases,
        what: &str,
        a: fn() -> Made,
        b: fn() -> Made,
        va: f64,
        vb: f64,
        common: f64,
    ) {
        for (op, label, want) in [
            (BoolOp::Join, "join", va + vb - common),
            (BoolOp::Cut, "cut", va - common),
            (BoolOp::Intersect, "intersect", common),
        ] {
            let want = if want == 0.0 {
                Want::RefuseOr(vec![0.0])
            } else {
                v(want)
            };
            c.add(
                "boolean-tangent",
                format!("{what}: {label}"),
                want,
                move || boolean(&a()?, &b()?, op),
            );
        }
    }
    // a cylinder lying on a plate touches along a line
    three(
        c,
        "cylinder lying on a plate",
        block,
        || cylinder(5.0, 40.0, [0.0, 15.0, 25.0], [1.0, 0.0, 0.0]),
        BLOCK,
        PI * 25.0 * 40.0,
        0.0,
    );
    three(
        c,
        "ball resting on a plate",
        block,
        || sphere(5.0, [20.0, 15.0, 25.0]),
        BLOCK,
        4.0 / 3.0 * PI * 125.0,
        0.0,
    );
    three(
        c,
        "two balls touching",
        || sphere(10.0, [0.0; 3]),
        || sphere(5.0, [15.0, 0.0, 0.0]),
        4.0 / 3.0 * PI * 1000.0,
        4.0 / 3.0 * PI * 125.0,
        0.0,
    );
    three(
        c,
        "two cylinders side by side",
        can,
        || cylinder(5.0, 25.0, [15.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        PI * 100.0 * 25.0,
        PI * 25.0 * 25.0,
        0.0,
    );
    three(
        c,
        "boxes sharing an edge",
        block,
        || box_shape(10.0, 10.0, 20.0, [40.0, 30.0, 0.0], false),
        BLOCK,
        2000.0,
        0.0,
    );
    three(
        c,
        "boxes sharing a corner",
        block,
        || box_shape(10.0, 10.0, 10.0, [40.0, 30.0, 20.0], false),
        BLOCK,
        1000.0,
        0.0,
    );
    three(
        c,
        "boxes sharing part of a face",
        block,
        || box_shape(10.0, 10.0, 10.0, [40.0, 5.0, 5.0], false),
        BLOCK,
        1000.0,
        0.0,
    );
    three(c, "the same box twice", block, block, BLOCK, BLOCK, BLOCK);
    three(
        c,
        "peg filling its hole exactly",
        || holed(5.0),
        || cylinder(5.0, 20.0, [20.0, 15.0, 0.0], [0.0, 0.0, 1.0]),
        BLOCK - PI * 25.0 * 20.0,
        PI * 25.0 * 20.0,
        0.0,
    );
    // the peg touches the wall of the hole along a line from inside
    three(
        c,
        "peg touching the side of a hole",
        || holed(10.0),
        || cylinder(4.0, 20.0, [26.0, 15.0, 0.0], [0.0, 0.0, 1.0]),
        BLOCK - PI * 100.0 * 20.0,
        PI * 16.0 * 20.0,
        0.0,
    );
    // two equal cylinders crossing: their faces are tangent at two points; common 16 r^3 / 3
    three(
        c,
        "equal cylinders crossing",
        || cylinder(10.0, 60.0, [0.0, 0.0, -30.0], [0.0, 0.0, 1.0]),
        || cylinder(10.0, 60.0, [-30.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
        PI * 100.0 * 60.0,
        PI * 100.0 * 60.0,
        16000.0 / 3.0,
    );
    // a ball that just touches floor and ceiling inside the block
    three(
        c,
        "ball touching floor and ceiling",
        block,
        || sphere(10.0, [20.0, 15.0, 10.0]),
        BLOCK,
        4000.0 / 3.0 * PI,
        4000.0 / 3.0 * PI,
    );
    // a ring resting on the plate: 2 pi^2 R r^2
    three(
        c,
        "ring resting on a plate",
        block,
        || torus(10.0, 3.0, [20.0, 15.0, 23.0], [0.0, 0.0, 1.0]),
        BLOCK,
        2.0 * PI * PI * 10.0 * 9.0,
        0.0,
    );
    // holes that leave a wall of nothing, next to nothing, or break through by a hair
    let hole_at = |x: f64, y: f64, r: f64| {
        move || -> Made {
            boolean(
                &block()?,
                &cylinder(r, 30.0, [x, y, -5.0], [0.0, 0.0, 1.0])?,
                BoolOp::Cut,
            )
        }
    };
    let bore = |r: f64| BLOCK - PI * r * r * C;
    c.add(
        G,
        "hole touching one side",
        v(bore(5.0)),
        hole_at(20.0, 5.0, 5.0),
    )
    .quick();
    c.add(
        G,
        "hole touching two sides",
        v(bore(5.0)),
        hole_at(5.0, 5.0, 5.0),
    )
    .quick();
    c.add(
        G,
        "hole touching three sides",
        v(bore(15.0)),
        hole_at(15.0, 15.0, 15.0),
    );
    for wall in [0.001, 1e-6] {
        c.add(
            G,
            format!("hole leaving a wall of {wall}"),
            v(bore(5.0)),
            hole_at(20.0, 5.0 + wall, 5.0),
        );
    }
    // breaking through by `e`: the disc loses a circular segment of height e
    for e in [0.001, 1e-6] {
        let r: f64 = 5.0;
        let half = (1.0 - e / r).acos();
        let segment = r * r * (half - half.sin() * half.cos());
        c.add(
            G,
            format!("hole breaking a side by {e}"),
            v(BLOCK - C * (PI * r * r - segment)),
            hole_at(20.0, 5.0 - e, 5.0),
        );
    }
    c.add(
        G,
        "two holes touching each other",
        v(BLOCK - 2.0 * PI * 25.0 * C),
        || {
            let first = holed(5.0)?;
            let tool = cylinder(5.0, 30.0, [30.0, 15.0, -5.0], [0.0, 0.0, 1.0])?;
            boolean(&first, &tool, BoolOp::Cut)
        },
    )
    .quick();
    // flush faces
    c.add(
        G,
        "boss flush with a side, joined",
        v(BLOCK + PI * 25.0 * 10.0),
        || {
            boolean(
                &block()?,
                &cylinder(5.0, 10.0, [20.0, 5.0, 20.0], [0.0, 0.0, 1.0])?,
                BoolOp::Join,
            )
        },
    )
    .quick();
    c.add(G, "boxes 1e-7 apart, joined", v(BLOCK + 1000.0), || {
        boolean(
            &block()?,
            &box_shape(10.0, 10.0, 10.0, [40.0 + 1e-7, 5.0, 5.0], false)?,
            BoolOp::Join,
        )
    });
    c.add(
        G,
        "boxes overlapping by 0.001, joined",
        v(BLOCK + 1000.0 - 0.1),
        || {
            boolean(
                &block()?,
                &box_shape(10.0, 10.0, 10.0, [39.999, 5.0, 5.0], false)?,
                BoolOp::Join,
            )
        },
    )
    .quick();
}

// ------------------------------------------------------------------ sweep

fn disc(r: f64) -> Made {
    circle_face([0.0; 3], [0.0, 0.0, 1.0], r)
}

/// A square of side `s` in the plane z = 0, centred at (x, 0).
fn square_at(x: f64, s: f64) -> Made {
    let h = s / 2.0;
    polygon_face(&[
        [x - h, -h, 0.0],
        [x + h, -h, 0.0],
        [x + h, h, 0.0],
        [x - h, h, 0.0],
    ])
}

fn straight(len: f64) -> Made {
    wire_of(&[&line_edge([0.0; 3], [0.0, 0.0, len])?])
}

/// The point `deg` round an arc of radius `r` that leaves the origin upwards and bends to +x.
fn on_arc(r: f64, deg: f64) -> [f64; 3] {
    let a = deg.to_radians();
    [r - r * a.cos(), 0.0, r * a.sin()]
}

fn bend(r: f64, deg: f64) -> Made {
    wire_of(&[&arc_edge([0.0; 3], on_arc(r, deg / 2.0), on_arc(r, deg))?])
}

fn sweeps(c: &mut Cases) {
    const G: &str = "sweep";
    c.add(G, "disc along a line", v(PI * 25.0 * 100.0), || {
        sweep(&disc(5.0)?, &straight(100.0)?)
    })
    .quick();
    c.add(
        G,
        "disc along a line 0.001 long",
        v(PI * 25.0 * 0.001),
        || sweep(&disc(5.0)?, &straight(0.001)?),
    );
    c.add(
        G,
        "annulus-square along a line",
        v((100.0 - 64.0) * 50.0),
        || {
            let q = |s: f64| [[-s, -s, 0.0], [s, -s, 0.0], [s, s, 0.0], [-s, s, 0.0]];
            let face = polygon_face_with_holes(&q(5.0), &[&q(4.0)])?;
            sweep(&face, &straight(50.0)?)
        },
    )
    .quick();
    // Pappus: area times the way the centroid goes
    for (r, big, deg) in [
        (2.0, 20.0, 90.0),
        (5.0, 20.0, 180.0),
        (5.0, 5.001, 180.0),
        (5.0, 500.0, 10.0),
    ] {
        c.add(
            G,
            format!("disc {r} round a bend of radius {big}, {deg} degrees"),
            v(PI * r * r * big * f64::to_radians(deg)),
            move || sweep(&disc(r)?, &bend(big, deg)?),
        );
    }
    c.add(
        G,
        "disc 5 round a bend of radius 3 (folds into itself)",
        Want::Refuse,
        || sweep(&disc(5.0)?, &bend(3.0, 180.0)?),
    )
    .quick();
    c.add(
        G,
        "square off the path round a bend",
        v(16.0 * (20.0 - 6.0) * PI / 2.0),
        || sweep(&square_at(6.0, 4.0)?, &bend(20.0, 90.0)?),
    );
    for r in [1.0, 9.999] {
        c.add(
            G,
            format!("disc {r} round a whole circle of radius 10"),
            v(2.0 * PI * PI * 10.0 * r * r),
            move || {
                let path = wire_of(&[&circle_edge(
                    [0.0; 3],
                    [0.0, 0.0, 1.0],
                    [1.0, 0.0, 0.0],
                    10.0,
                )?])?;
                sweep(&circle_face([10.0, 0.0, 0.0], [0.0, 1.0, 0.0], r)?, &path)
            },
        );
    }
    // line, quarter bend, line: all tangent
    c.add(
        G,
        "disc along line, bend, line (tangent chain)",
        v(PI * 4.0 * (30.0 + 20.0 * PI / 2.0 + 30.0)),
        || {
            let path = wire_of(&[
                &line_edge([0.0; 3], [0.0, 0.0, 30.0])?,
                &arc_edge(
                    [0.0, 0.0, 30.0],
                    [
                        20.0 - 20.0 * (PI / 4.0).cos(),
                        0.0,
                        30.0 + 20.0 * (PI / 4.0).sin(),
                    ],
                    [20.0, 0.0, 50.0],
                )?,
                &line_edge([20.0, 0.0, 50.0], [50.0, 0.0, 50.0])?,
            ])?;
            sweep(&disc(2.0)?, &path)
        },
    )
    .quick();
    // two bends the opposite ways, the second out of the first one's plane
    c.add(
        G,
        "disc along two bends in two planes",
        v(PI * 4.0 * (20.0 * PI / 2.0) * 2.0),
        || {
            let h = 20.0 * (PI / 4.0).cos();
            let path = wire_of(&[
                &arc_edge([0.0; 3], [20.0 - h, 0.0, h], [20.0, 0.0, 20.0])?,
                &arc_edge(
                    [20.0, 0.0, 20.0],
                    [20.0 + h, 20.0 - h, 20.0],
                    [40.0, 20.0, 20.0],
                )?,
            ])?;
            sweep(&disc(2.0)?, &path)
        },
    );
    // a mitred corner: the centre of the section goes the whole way
    c.add(
        G,
        "square along a square-cornered path (mitre)",
        v(16.0 * (30.0 + 40.0)),
        || {
            let path = polyline_wire(&[[0.0; 3], [0.0, 0.0, 30.0], [40.0, 0.0, 30.0]], false)?;
            sweep(&square_at(0.0, 4.0)?, &path)
        },
    );
    c.add(
        G,
        "disc along a corner of 150 degrees turn",
        v(PI * 4.0 * (30.0 + 30.0)),
        || {
            let a = 150.0_f64.to_radians();
            let path = polyline_wire(
                &[
                    [0.0; 3],
                    [0.0, 0.0, 30.0],
                    [30.0 * a.sin(), 0.0, 30.0 + 30.0 * a.cos()],
                ],
                false,
            )?;
            sweep(&disc(2.0)?, &path)
        },
    );
    // a helix: the tube round a curve has volume area times length
    for (big, pitch, turns, r) in [
        (10.0, 8.0, 3.0, 1.0),
        (10.0, 2.001, 5.0, 1.0),
        (50.0, 100.0, 1.0, 5.0),
    ] {
        let len = turns * f64::hypot(2.0 * PI * big, pitch);
        c.add(
            G,
            format!("coil of wire {r} on radius {big}, pitch {pitch}, {turns} turns"),
            v(PI * r * r * len),
            move || {
                let k = f64::hypot(2.0 * PI * big, pitch);
                let ring = circle_wire([big, 0.0, 0.0], [0.0, 2.0 * PI * big / k, pitch / k], r)?;
                sweep_pipe(&ring, &helix_wire(big, pitch, pitch * turns)?)
            },
        )
        .tol(1e-4);
    }
    // a twisted bar keeps its volume (Cavalieri)
    for deg in [90.0, 360.0, 1800.0] {
        c.add(
            G,
            format!("square twisted {deg} degrees over 50"),
            v(100.0 * 50.0),
            move || {
                guided_sweep(
                    &square_at(0.0, 10.0)?,
                    &straight(50.0)?,
                    SweepGuide::Twist(f64::to_radians(deg)),
                )
            },
        )
        .tol(1e-4);
    }
}

// ------------------------------------------------------------------ loft

fn ring(r: f64, x: f64, z: f64) -> Made {
    circle_wire([x, 0.0, z], [0.0, 0.0, 1.0], r)
}

/// A square wire of side `s`, centred on the z axis at height `z`, turned by `deg`.
fn frame(s: f64, z: f64, deg: f64) -> Made {
    let (sin, cos) = deg.to_radians().sin_cos();
    let h = s / 2.0;
    let pts = [[-h, -h], [h, -h], [h, h], [-h, h]]
        .map(|p| [p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos, z]);
    polyline_wire(&pts, true)
}

fn through(sections: &[Made], ruled: bool) -> Made {
    let mut held = Vec::new();
    for s in sections {
        match s {
            Ok(s) => held.push(s.clone()),
            Err(e) => return Err(KernelError(e.0.clone())),
        }
    }
    loft(&held.iter().collect::<Vec<_>>(), true, ruled)
}

fn lofts(c: &mut Cases) {
    const G: &str = "loft";
    for ruled in [true, false] {
        // h (R^2 + R r + r^2) pi / 3
        for (r0, r1, h) in [
            (10.0, 5.0, 30.0),
            (10.0, 0.001, 30.0),
            (10.0, 10.0, 0.001),
            (1.0, 100.0, 1.0),
        ] {
            let case = c.add(
                G,
                format!("circles {r0} to {r1} over {h}, ruled={ruled}"),
                v(PI * h * (r0 * r0 + r0 * r1 + r1 * r1) / 3.0),
                move || through(&[ring(r0, 0.0, 0.0), ring(r1, 0.0, h)], ruled),
            );
            if r1 == 5.0 {
                case.quick();
            }
        }
        // the same moved sideways has the same sections (Cavalieri)
        c.add(
            G,
            format!("circles 10 to 5, moved 40 aside, ruled={ruled}"),
            v(PI * 30.0 * 175.0 / 3.0),
            move || through(&[ring(10.0, 0.0, 0.0), ring(5.0, 40.0, 30.0)], ruled),
        );
        // frustum of a pyramid: h (A1 + A2 + sqrt(A1 A2)) / 3
        c.add(
            G,
            format!("square 20 to square 10, ruled={ruled}"),
            v(30.0 * (400.0 + 100.0 + 200.0) / 3.0),
            move || through(&[frame(20.0, 0.0, 0.0), frame(10.0, 30.0, 0.0)], ruled),
        );
        // three circles on one cone
        c.add(
            G,
            format!("three circles on one cone, ruled={ruled}"),
            v(PI * 40.0 * (400.0 + 200.0 + 100.0) / 3.0),
            move || {
                through(
                    &[
                        ring(20.0, 0.0, 0.0),
                        ring(15.0, 0.0, 20.0),
                        ring(10.0, 0.0, 40.0),
                    ],
                    ruled,
                )
            },
        );
    }
    // ruled between a square and the same turned: the corners go straight, so the section at u
    // is a square of area A ((1-u)^2 + u^2 + 2u(1-u) cos t); integrated: A h (2 + cos t) / 3
    for deg in [15.0, 30.0, 45.0] {
        c.add(
            G,
            format!("square to square turned {deg}"),
            v(100.0 * 30.0 * (2.0 + f64::to_radians(deg).cos()) / 3.0),
            move || through(&[frame(10.0, 0.0, 0.0), frame(10.0, 30.0, deg)], true),
        );
    }
    // ruled through three circles: two frustums
    c.add(
        G,
        "circles 10, 20, 10, ruled",
        v(2.0 * PI * 20.0 * (100.0 + 200.0 + 400.0) / 3.0),
        || {
            through(
                &[
                    ring(10.0, 0.0, 0.0),
                    ring(20.0, 0.0, 20.0),
                    ring(10.0, 0.0, 40.0),
                ],
                true,
            )
        },
    )
    .quick();
    // many sections of one prism
    c.add(
        G,
        "eleven equal circles, smooth",
        v(PI * 25.0 * 100.0),
        || {
            let all: Vec<Made> = (0..=10)
                .map(|i| ring(5.0, 0.0, f64::from(i) * 10.0))
                .collect();
            through(&all, false)
        },
    )
    .quick();
    // a sphere's meridian sampled: the smooth skin only comes close (0.1 % allowed)
    c.add(
        G,
        "nine circles of a ball between -8 and 8",
        v(2.0 * PI * (100.0 * 8.0 - 512.0 / 3.0)),
        || {
            let all: Vec<Made> = (-4..=4)
                .map(|i| {
                    let z = f64::from(i) * 2.0;
                    ring((100.0 - z * z).sqrt(), 0.0, z)
                })
                .collect();
            through(&all, false)
        },
    )
    .tol(1e-3);
    // sections in planes that cross
    c.add(G, "two sections in the same plane", Want::Refuse, || {
        through(&[ring(5.0, 0.0, 0.0), ring(5.0, 0.0, 0.0)], false)
    })
    .quick();
    c.add(G, "one section", Want::Refuse, || {
        through(&[ring(5.0, 0.0, 0.0)], false)
    });
}

pub fn all() -> Vec<Case> {
    let mut c = Cases::default();
    fillets(&mut c);
    chamfers(&mut c);
    chamfer_two(&mut c);
    chamfer_angle(&mut c);
    shells(&mut c);
    offsets(&mut c);
    drafts(&mut c);
    booleans(&mut c);
    sweeps(&mut c);
    lofts(&mut c);
    c.0
}
