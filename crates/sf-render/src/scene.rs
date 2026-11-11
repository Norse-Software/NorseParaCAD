//! What is drawn.

pub type V3 = [f64; 3];

/// A triangle with a normal at each corner (so curved surfaces shade smoothly).
#[derive(Debug, Clone, PartialEq)]
pub struct Triangle {
    pub p: [V3; 3],
    pub n: [V3; 3],
    pub colour: [u8; 3],
}

/// A line through points, a few pixels wide, hidden where something is in front of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Polyline {
    pub points: Vec<V3>,
    pub colour: [u8; 3],
    /// Width in pixels of the finished image.
    pub width: f64,
}

/// A dot.
#[derive(Debug, Clone, PartialEq)]
pub struct Marker {
    pub at: V3,
    pub colour: [u8; 3],
    /// Radius in pixels of the finished image.
    pub radius: f64,
}

/// A number written beside a point.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub at: V3,
    pub text: String,
    pub colour: [u8; 3],
    /// Leave it out when something is in front of the point it names, so a number
    /// never seems to name what cannot be seen. Without it the number is drawn on
    /// top of everything.
    pub depth_test: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scene {
    pub triangles: Vec<Triangle>,
    pub lines: Vec<Polyline>,
    pub markers: Vec<Marker>,
    pub labels: Vec<Label>,
}

impl Scene {
    /// The box round the triangles and lines, or `None` for an empty scene.
    pub fn bounds(&self) -> Option<(V3, V3)> {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        let mut any = false;
        let mut take = |p: &V3| {
            any = true;
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        };
        self.triangles
            .iter()
            .flat_map(|t| t.p.iter())
            .for_each(&mut take);
        self.lines
            .iter()
            .flat_map(|l| l.points.iter())
            .for_each(&mut take);
        self.markers.iter().for_each(|m| take(&m.at));
        any.then_some((lo, hi))
    }
}
