//! Printing a drawing: which sheets, on what paper, at what scale, and the PDF that comes out.
//!
//! A sheet is laid on a page at a scale: `fit` (as large as the page allows inside the margins),
//! `1:1` (the sheet's own size, so a 100 mm dimension is 100 mm on the paper) or a number the
//! person gives. The sheet is centred in the printable area and cut off at its edge when it does
//! not fit; there is no tiling over several pages. The PDF is the one the export writes (same
//! lines, same fonts), each page with a matrix that carries the scale and the place.

use crate::layout::SHEET_SIZES;
use crate::pdf::{PT_PER_MM, content, write_pdf};
use crate::scene::{Item, Pen, Scene};

/// How the sheet is scaled onto the paper.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PrintScale {
    /// As large as the printable area allows.
    Fit,
    /// A factor: 1.0 is true size, 0.5 is 1:2.
    Factor(f64),
}

/// Portrait, landscape, or whichever suits the sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    Auto,
    Portrait,
    Landscape,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PrintSetup {
    /// The paper, width and height in millimetres, the long side first.
    pub paper: (f64, f64),
    pub turn: Turn,
    /// Room kept free all round, in millimetres.
    pub margin: f64,
    pub scale: PrintScale,
    /// A bar of 100 mm drawn on the page at true size, to hold a ruler against.
    pub check_mark: bool,
}

/// Where one sheet goes on its page, in millimetres.
#[derive(Debug, Clone, PartialEq)]
pub struct PagePlan {
    pub page: (f64, f64),
    pub scale: f64,
    /// Where the sheet's lower left corner lands on the page.
    pub offset: (f64, f64),
    /// The printable area, left, bottom, right, top.
    pub area: [f64; 4],
    /// The scaled sheet is larger than the printable area: its edges are cut off.
    pub cropped: bool,
    pub check_mark: bool,
}

impl PagePlan {
    /// How long a length on the sheet is on the paper.
    pub fn printed(&self, mm: f64) -> f64 {
        mm * self.scale
    }
}

/// The paper by name (case does not matter), long side first.
pub fn paper_named(name: &str) -> Option<(f64, f64)> {
    SHEET_SIZES
        .iter()
        .find(|(n, _, _)| n.eq_ignore_ascii_case(name.trim()))
        .map(|&(_, w, h)| (w, h))
}

/// Scale text: `fit`, `1:1`, `1:2`, `2:1`, `50%`, or a plain factor like `0.5`.
pub fn parse_scale(text: &str) -> Result<PrintScale, String> {
    let t = text.trim().to_ascii_lowercase();
    let bad = || format!("`{text}` is not a print scale. Use fit, 1:1, 1:2, 2:1, 50% or a number.");
    let factor = if t == "fit" || t.is_empty() {
        return Ok(PrintScale::Fit);
    } else if let Some((a, b)) = t.split_once(':') {
        let (a, b): (f64, f64) = (
            a.trim().parse().map_err(|_| bad())?,
            b.trim().parse().map_err(|_| bad())?,
        );
        if b == 0.0 {
            return Err(bad());
        }
        a / b
    } else if let Some(p) = t.strip_suffix('%') {
        p.trim().parse::<f64>().map_err(|_| bad())? / 100.0
    } else {
        t.replace(',', ".").parse().map_err(|_| bad())?
    };
    if !(0.01..=100.0).contains(&factor) {
        return Err("The print scale is from 1 % to 10000 % (1:100 to 100:1).".into());
    }
    Ok(PrintScale::Factor(factor))
}

/// `1-3,5` as sheet numbers counted from 1, in the order written, each once. The count is how
/// many sheets there are.
pub fn parse_range(text: &str, count: usize) -> Result<Vec<usize>, String> {
    let mut out: Vec<usize> = Vec::new();
    for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let bad = || format!("`{part}` is not a sheet number or a range like 2-4.");
        let (a, b) = match part.split_once('-') {
            Some((a, b)) => (
                a.trim().parse::<usize>().map_err(|_| bad())?,
                b.trim().parse::<usize>().map_err(|_| bad())?,
            ),
            None => {
                let n = part.parse::<usize>().map_err(|_| bad())?;
                (n, n)
            }
        };
        if a == 0 || b < a || b > count {
            return Err(format!(
                "`{part}` is outside the sheets: this drawing has {count}."
            ));
        }
        for n in a..=b {
            if !out.contains(&(n - 1)) {
                out.push(n - 1);
            }
        }
    }
    if out.is_empty() {
        return Err("Name at least one sheet, like 1-3,5.".into());
    }
    Ok(out)
}

/// The page for a sheet this size.
pub fn plan_page(sheet: (f64, f64), setup: &PrintSetup) -> PagePlan {
    let (long, short) = (
        setup.paper.0.max(setup.paper.1),
        setup.paper.0.min(setup.paper.1),
    );
    let landscape = match setup.turn {
        Turn::Landscape => true,
        Turn::Portrait => false,
        Turn::Auto => sheet.0 >= sheet.1,
    };
    let page = if landscape {
        (long, short)
    } else {
        (short, long)
    };
    let m = setup.margin.max(0.0);
    let (aw, ah) = ((page.0 - 2.0 * m).max(1.0), (page.1 - 2.0 * m).max(1.0));
    let scale = match setup.scale {
        PrintScale::Fit => (aw / sheet.0.max(1e-9)).min(ah / sheet.1.max(1e-9)),
        PrintScale::Factor(f) => f,
    };
    let (w, h) = (sheet.0 * scale, sheet.1 * scale);
    PagePlan {
        page,
        scale,
        offset: ((page.0 - w) / 2.0, (page.1 - h) / 2.0),
        area: [m, m, page.0 - m, page.1 - m],
        cropped: w > aw + 1e-6 || h > ah + 1e-6,
        check_mark: setup.check_mark,
    }
}

/// The bar that is 100 mm on the paper whatever the scale.
fn check_scene(plan: &PagePlan) -> Scene {
    let y = (plan.area[1] / 2.0).clamp(3.0, 8.0);
    let x = plan.area[0].max(5.0);
    let pen = Pen {
        colour: "#000000".into(),
        width: 0.25,
        dash: vec![],
    };
    let line = |a, b| Item::Line {
        a,
        b,
        pen: pen.clone(),
    };
    Scene {
        width: plan.page.0,
        height: plan.page.1,
        items: vec![
            line((x, y), (x + 100.0, y)),
            line((x, y - 1.5), (x, y + 1.5)),
            line((x + 100.0, y - 1.5), (x + 100.0, y + 1.5)),
            Item::Text {
                text: "100 mm".into(),
                at: (x + 104.0, y - 1.0),
                height: 2.5,
                bold: false,
                align: "left".into(),
                colour: "#000000".into(),
            },
        ],
    }
}

/// The scenes as a PDF, one page each, laid out by the plans.
pub fn to_pdf_printed(scenes: &[Scene], plans: &[PagePlan], title: &str) -> Vec<u8> {
    let pages: Vec<(f64, f64, Vec<u8>)> = scenes
        .iter()
        .zip(plans)
        .map(|(scene, p)| {
            let clip = p.area;
            let mut s = format!(
                "q {} {} {} {} re W n {} 0 0 {} {} {} cm\n",
                fmt(clip[0] * PT_PER_MM),
                fmt(clip[1] * PT_PER_MM),
                fmt((clip[2] - clip[0]) * PT_PER_MM),
                fmt((clip[3] - clip[1]) * PT_PER_MM),
                fmt(p.scale),
                fmt(p.scale),
                fmt(p.offset.0 * PT_PER_MM),
                fmt(p.offset.1 * PT_PER_MM),
            )
            .into_bytes();
            s.extend(content(scene));
            s.extend_from_slice(b"Q\n");
            if p.check_mark {
                s.extend(content(&check_scene(p)));
            }
            (p.page.0 * PT_PER_MM, p.page.1 * PT_PER_MM, s)
        })
        .collect();
    write_pdf(&pages, title)
}

fn fmt(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" {
        "0".to_owned()
    } else {
        s.to_owned()
    }
}
