//! The buttons round the cube: four triangles that turn the view a step, two curved arrows that
//! roll it, and three round buttons for home, the far side and a menu. Their outlines were taken
//! from the old program's own drawing (see `tools/gen-nav-overlay.py`).

use crate::cube::{CORNER_OFFSET, inside};

include!("overlay_data.rs");

/// What a button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Button {
    PitchUp,
    PitchDown,
    YawLeft,
    YawRight,
    RollCcw,
    RollCw,
    Home,
    Reverse,
    Menu,
}

pub const BUTTONS: [Button; 9] = [
    Button::PitchUp,
    Button::PitchDown,
    Button::YawLeft,
    Button::YawRight,
    Button::RollCcw,
    Button::RollCw,
    Button::Home,
    Button::Reverse,
    Button::Menu,
];

/// The radius of the round buttons.
pub const ROUND_RADIUS: f64 = 9.0;

/// What one press of an arrow turns the view by.
pub const STEP_DEG: f64 = 45.0;
/// Dragging the cube turns the view this many times faster than the same drag turns it
/// by the view's own trackball.
pub const CUBE_DRAG_GAIN: f64 = 4.0;
/// How long an arrow's turn takes to settle.
pub const STEP_MS: f64 = 260.0;
/// How long a move to a standard view takes.
pub const MOVE_MS: f64 = 320.0;

impl Button {
    pub fn key(self) -> &'static str {
        match self {
            Button::PitchUp => "pitch_up",
            Button::PitchDown => "pitch_down",
            Button::YawLeft => "yaw_left",
            Button::YawRight => "yaw_right",
            Button::RollCcw => "roll_ccw",
            Button::RollCw => "roll_cw",
            Button::Home => "home",
            Button::Reverse => "reverse",
            Button::Menu => "menu",
        }
    }

    pub fn tip(self) -> &'static str {
        TIPS.iter()
            .find(|(k, _)| *k == self.key())
            .map_or("", |t| t.1)
    }

    /// The outline in the square's own coordinates (y down, SIZE across, the cube's centre in the
    /// middle).
    pub fn outline(self) -> &'static [[f64; 2]] {
        OUTLINES
            .iter()
            .find(|(k, _)| *k == self.key())
            .map_or(&[][..], |t| t.1)
    }

    pub fn is_round(self) -> bool {
        matches!(self, Button::Home | Button::Reverse | Button::Menu)
    }

    /// Is the point on the button, in the square's own coordinates? The round buttons are true
    /// circles (the outline is only their polygon), as the old program's hit test has them.
    pub fn contains_local(self, x: f64, y: f64) -> bool {
        let outline = self.outline();
        if self.is_round() {
            let n = outline.len() as f64;
            let cx = outline.iter().map(|p| p[0]).sum::<f64>() / n;
            let cy = outline.iter().map(|p| p[1]).sum::<f64>() / n;
            return (x - cx).powi(2) + (y - cy).powi(2) <= ROUND_RADIUS * ROUND_RADIUS;
        }
        inside(outline, x, y)
    }

    /// The outline on the screen of a picture `width` wide: the square's middle on the cube's
    /// centre.
    pub fn on_screen(self, width: f64) -> Vec<[f64; 2]> {
        let (dx, dy) = origin(width);
        self.outline()
            .iter()
            .map(|p| [p[0] + dx, p[1] + dy])
            .collect()
    }

    /// A point on the button, in the picture's coordinates, to anchor a tip or a menu to: the
    /// middle of its box, or for a curved arrow, whose box middle is the hole in the curve, the
    /// nearest whole-pixel point that is on it.
    pub fn anchor(self, width: f64) -> [f64; 2] {
        let (dx, dy) = origin(width);
        let o = self.outline();
        let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for p in o {
            x0 = x0.min(p[0]);
            x1 = x1.max(p[0]);
            y0 = y0.min(p[1]);
            y1 = y1.max(p[1]);
        }
        let mid = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
        if self.contains_local(mid[0], mid[1]) {
            return [mid[0] + dx, mid[1] + dy];
        }
        let mut best = (f64::MAX, mid);
        let mut y = y0.floor();
        while y <= y1 {
            let mut x = x0.floor();
            while x <= x1 {
                let d = (x - mid[0]).powi(2) + (y - mid[1]).powi(2);
                if d < best.0 && self.contains_local(x, y) {
                    best = (d, [x, y]);
                }
                x += 1.0;
            }
            y += 1.0;
        }
        [best.1[0] + dx, best.1[1] + dy]
    }
}

/// Where the square's corner is on the screen of a picture `width` wide.
fn origin(width: f64) -> (f64, f64) {
    (
        width - CORNER_OFFSET - SIZE / 2.0,
        CORNER_OFFSET - SIZE / 2.0,
    )
}

/// The button under a point of the picture (pixels, y down), if any.
pub fn button_at(width: f64, x: f64, y: f64) -> Option<Button> {
    let (dx, dy) = origin(width);
    BUTTONS
        .iter()
        .copied()
        .find(|b| b.contains_local(x - dx, y - dy))
}

/// The little pictures on the three round buttons, as open or closed lines, drawn about the
/// button's middle `(cx, cy)`, which is `Button::anchor`.
pub fn glyph(button: Button, cx: f64, cy: f64) -> Vec<Vec<[f64; 2]>> {
    match button {
        Button::Home => vec![vec![
            [cx, cy - 5.0],
            [cx - 5.0, cy],
            [cx - 3.0, cy],
            [cx - 3.0, cy + 4.0],
            [cx + 3.0, cy + 4.0],
            [cx + 3.0, cy],
            [cx + 5.0, cy],
            [cx, cy - 5.0],
        ]],
        Button::Reverse => vec![
            (0..25)
                .map(|i| {
                    let a = (30.0 + 300.0 * f64::from(i) / 24.0).to_radians();
                    [cx + 5.0 * a.cos(), cy - 5.0 * a.sin()]
                })
                .collect(),
        ],
        Button::Menu => [-4.0, 0.0, 4.0]
            .iter()
            .map(|dy| vec![[cx - 4.0, cy + dy], [cx + 4.0, cy + dy]])
            .collect(),
        _ => Vec::new(),
    }
}

/// A simple polygon cut into triangles by clipping its ears, for a painter that fills only convex
/// shapes. Indices into `poly`.
pub fn triangulate(poly: &[[f64; 2]]) -> Vec<[usize; 3]> {
    let n = poly.len();
    if n < 3 {
        return Vec::new();
    }
    let area: f64 = (0..n)
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    let sign = if area >= 0.0 { 1.0 } else { -1.0 };
    let cross = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let mut rest: Vec<usize> = (0..n).collect();
    let mut out = Vec::new();
    let mut guard = 0;
    while rest.len() > 3 && guard < n * n {
        guard += 1;
        let m = rest.len();
        let mut cut = None;
        for k in 0..m {
            let (i, j, l) = (rest[(k + m - 1) % m], rest[k], rest[(k + 1) % m]);
            let (a, b, c) = (poly[i], poly[j], poly[l]);
            if cross(a, b, c) * sign <= 1e-12 {
                continue; // a reflex or flat corner
            }
            let blocked = rest.iter().any(|&p| {
                if p == i || p == j || p == l {
                    return false;
                }
                let q = poly[p];
                cross(a, b, q) * sign >= 0.0
                    && cross(b, c, q) * sign >= 0.0
                    && cross(c, a, q) * sign >= 0.0
            });
            if !blocked {
                cut = Some(k);
                break;
            }
        }
        // a polygon that has no ear (a degenerate one) is cut anyhow, so the loop ends
        let k = cut.unwrap_or(0);
        let (i, j, l) = (rest[(k + m - 1) % m], rest[k], rest[(k + 1) % m]);
        out.push([i, j, l]);
        rest.remove(k);
    }
    if rest.len() == 3 {
        out.push([rest[0], rest[1], rest[2]]);
    }
    out
}
