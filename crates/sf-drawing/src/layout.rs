//! Paper sizes, scales and where the first views go.

use sf_core::format::g3;

/// Width and height in millimetres, the long side first: a sheet is landscape unless it is asked
/// to be otherwise.
pub const SHEET_SIZES: [(&str, f64, f64); 11] = [
    ("A0", 1189.0, 841.0),
    ("A1", 841.0, 594.0),
    ("A2", 594.0, 420.0),
    ("A3", 420.0, 297.0),
    ("A4", 297.0, 210.0),
    ("Letter", 279.4, 215.9),
    ("Legal", 355.6, 215.9),
    ("Tabloid", 431.8, 279.4),
    ("ANSI C", 558.8, 431.8),
    ("ANSI D", 863.6, 558.8),
    ("ANSI E", 1117.6, 863.6),
];

/// The order sizes are offered in.
pub const SHEET_ORDER: [&str; 11] = [
    "A4", "A3", "A2", "A1", "A0", "Letter", "Legal", "Tabloid", "ANSI C", "ANSI D", "ANSI E",
];

/// The scales people recognise: a scale nobody recognises makes a drawing harder to read.
pub const SCALES: [f64; 10] = [10.0, 5.0, 2.0, 1.0, 0.5, 0.2, 0.1, 0.05, 0.02, 0.01];

/// A scale the way it is written on a drawing: 1:2, not 0.5.
pub fn scale_text(value: f64) -> String {
    if value <= 0.0 {
        return "1:1".into();
    }
    if (value - value.round()).abs() < 1e-9 && value >= 1.0 {
        return format!("{}:1", py_round(value));
    }
    let inverse = 1.0 / value;
    if (inverse - inverse.round()).abs() < 1e-6 {
        return format!("1:{}", py_round(inverse));
    }
    format!("{}:1", g3(value))
}

/// Python's `round()` to an integer: halves go to the even one.
fn py_round(x: f64) -> i64 {
    let r = x.round();
    if (x - x.trunc()).abs() == 0.5 && r % 2.0 != 0.0 {
        (r - x.signum()) as i64
    } else {
        r as i64
    }
}

/// The largest standard scale at which something this size still fits.
pub fn fit_scale(avail_w: f64, avail_h: f64, model_w: f64, model_h: f64, fraction: f64) -> f64 {
    if model_w <= 1e-9 || model_h <= 1e-9 {
        return 1.0;
    }
    let room_w = (avail_w * fraction).max(1e-6);
    let room_h = (avail_h * fraction).max(1e-6);
    for s in SCALES {
        if model_w * s <= room_w && model_h * s <= room_h {
            return s;
        }
    }
    SCALES[SCALES.len() - 1]
}

/// A view's label and scale sit under it, and want their own room.
pub const LABEL_ROOM: f64 = 11.0;
pub const VIEW_GAP: f64 = 16.0;

/// Where to put a base view and its two projections, and at what scale: the centre of each in
/// sheet millimetres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThreeViews {
    pub scale: f64,
    pub iso_scale: f64,
    pub base: (f64, f64),
    pub below: (f64, f64),
    pub side: (f64, f64),
    pub iso: (f64, f64),
}

/// The classic arrangement: the base view top left, one projection under it and one beside it,
/// with the isometric in the corner the other two leave empty. `span` is the model's own size
/// along x, y and z, and `reserve` is room that must be left clear at the bottom right (the
/// title block, usually).
pub fn three_view_layout(
    frame: (f64, f64, f64, f64),
    span: (f64, f64, f64),
    reserve: (f64, f64),
    gap: f64,
) -> ThreeViews {
    let (x0, y0, x1, y1) = frame;
    let (sx, sy, sz) = (span.0.max(1e-6), span.1.max(1e-6), span.2.max(1e-6));
    let (room_w, room_h) = (x1 - x0, y1 - y0);

    let (raw_w, raw_h) = (sx + sy, sy + sz);
    let scale = fit_scale(
        room_w - gap - 6.0,
        room_h - gap - LABEL_ROOM * 2.0 - 6.0,
        raw_w,
        raw_h,
        0.92,
    );

    let width = sx * scale + gap + sy * scale;
    let height = sy * scale + gap + LABEL_ROOM + sz * scale;

    let left = x0 + 6.0_f64.max((room_w - reserve.0 - width) / 2.0);
    let bottom = y0 + (reserve.1 + 6.0).max((room_h - height) / 2.0) + LABEL_ROOM;

    let base_cx = left + sx * scale / 2.0;
    let base_cy = bottom + sz * scale + gap + LABEL_ROOM + sy * scale / 2.0;
    let below_cy = bottom + sz * scale / 2.0;
    let side_cx = left + sx * scale + gap + sy * scale / 2.0;

    // The isometric goes in the corner the orthographic views leave, and that corner is only as
    // wide as the side view. At the main scale it would spill across them, so it takes the next
    // standard scale down.
    let iso_room = (sy * scale).min(sz * scale + gap + sy * scale);
    let iso_scale = fit_scale(
        sy * scale + gap,
        iso_room,
        (sx + sy) * 0.72,
        (sy + sz) * 0.72,
        1.0,
    );

    ThreeViews {
        scale,
        iso_scale: scale.min(iso_scale.max(SCALES[SCALES.len() - 1])),
        base: (base_cx, base_cy),
        below: (base_cx, below_cy),
        side: (side_cx, base_cy),
        iso: (side_cx, below_cy),
    }
}

/// The paper, in millimetres.
pub fn sheet_extent(size: &str, orientation: &str, custom: Option<&[f64]>) -> (f64, f64) {
    let (mut w, mut h) = match custom {
        Some(c) if size == "Custom" && c.len() >= 2 => (c[0], c[1]),
        _ => SHEET_SIZES
            .iter()
            .find(|(n, _, _)| *n == size)
            .map_or((420.0, 297.0), |(_, w, h)| (*w, *h)),
    };
    if orientation == crate::model::PORTRAIT {
        std::mem::swap(&mut w, &mut h);
    }
    (w, h)
}
