//! Flattening edges of the model onto a sketch plane.

use sf_kernel::{EdgeKind, Shape};
use sf_sketch::Plane;

/// A piece of a model edge as it lies on a plane, as sketch geometry.
#[derive(Debug, Clone, PartialEq)]
pub enum Projected {
    Line([f64; 2], [f64; 2]),
    Circle {
        centre: [f64; 2],
        radius: f64,
    },
    Arc {
        centre: [f64; 2],
        radius: f64,
        start: f64,
        end: f64,
    },
    Polyline(Vec<[f64; 2]>),
}

fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Flatten every edge of a shape onto a plane. Straight edges stay lines;
/// circles stay circles (or arcs) when they are parallel to the plane; anything
/// else is approximated by a polyline. A circle seen edge-on collapses to a
/// line, which is the honest answer.
pub fn project_to_plane(shape: &Shape, plane: &Plane) -> Vec<Projected> {
    cast(shape, plane, false)
}

/// Like [`project_to_plane`], for geometry that is going into a sketch, where an arc runs
/// counter-clockwise from its start to its end. The old program gave an arc the angles
/// of its edge's own direction, so an edge whose axis points against the plane's normal
/// came out as the other, longer way round; here its ends are swapped to make it the
/// same arc.
pub fn project_for_sketch(shape: &Shape, plane: &Plane) -> Vec<Projected> {
    cast(shape, plane, true)
}

fn cast(shape: &Shape, plane: &Plane, ccw_in_sketch: bool) -> Vec<Projected> {
    let flat = |p: [f64; 3]| plane.to_2d(p);
    let mut out = Vec::new();
    for edge in shape.edges().unwrap_or_default() {
        let Ok(g) = edge.edge_geometry() else {
            continue;
        };
        match g.kind {
            EdgeKind::Line => {
                let (a, b) = (flat(g.first), flat(g.last));
                if distance(a, b) > 1e-9 {
                    out.push(Projected::Line(a, b));
                }
                continue;
            }
            EdgeKind::Circle => {
                let n = plane.normal;
                let alignment = (g.axis[0] * n[0] + g.axis[1] * n[1] + g.axis[2] * n[2]).abs();
                if (alignment - 1.0).abs() < 1e-6 {
                    let centre = flat(g.centre);
                    if ((g.last_parameter - g.first_parameter) - 2.0 * std::f64::consts::PI).abs()
                        < 1e-6
                    {
                        out.push(Projected::Circle {
                            centre,
                            radius: g.radius,
                        });
                    } else {
                        let (mut start, mut end) = (flat(g.first), flat(g.last));
                        if ccw_in_sketch
                            && g.axis[0] * n[0] + g.axis[1] * n[1] + g.axis[2] * n[2] < 0.0
                        {
                            std::mem::swap(&mut start, &mut end);
                        }
                        out.push(Projected::Arc {
                            centre,
                            radius: g.radius,
                            start: (start[1] - centre[1]).atan2(start[0] - centre[0]),
                            end: (end[1] - centre[1]).atan2(end[0] - centre[0]),
                        });
                    }
                    continue;
                }
            }
            EdgeKind::Other => {}
        }
        if g.samples.len() >= 2 {
            out.push(Projected::Polyline(
                g.samples.iter().map(|&p| flat(p)).collect(),
            ));
            continue;
        }
        let (a, b) = (flat(g.first), flat(g.last));
        if distance(a, b) > 1e-9 {
            out.push(Projected::Line(a, b));
        }
    }
    out
}
