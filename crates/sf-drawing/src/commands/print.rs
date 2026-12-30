//! Printing a drawing: `drawing.print_plan` says what would come out (which sheets, on what
//! paper, at what scale, how long a 100 mm dimension is on the paper), `drawing.print` writes it as
//! a PDF through the same writer as `drawing.export_pdf`. There is no driver for a printer: the
//! PDF is what is handed to one.

use super::*;
use crate::printlayout::{
    PagePlan, PrintSetup, Turn, paper_named, parse_range, parse_scale, plan_page, to_pdf_printed,
};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PrintInput {
    doc: Option<String>,
    /// Where to write the PDF, inside the project folder (`drawing.print` only).
    path: Option<String>,
    /// Replace the file if it exists.
    #[serde(default)]
    overwrite: bool,
    /// `all` (default), `current` (the active sheet) or `range`.
    sheets: Option<String>,
    /// With `sheets: range`: sheet numbers counted from 1, like `1-3,5`.
    range: Option<String>,
    /// `fit` (default), `1:1`, `1:2`, `2:1`, `50%` or a factor like `0.5`.
    scale: Option<String>,
    /// A paper by name: A4 (default), A3, A2, A1, A0, Letter, Legal, Tabloid, ANSI C, ANSI D, ANSI E.
    paper: Option<String>,
    /// A paper of your own, in millimetres (both, instead of `paper`).
    paper_width: Option<f64>,
    paper_height: Option<f64>,
    /// `auto` (default: landscape for a wide sheet), `portrait` or `landscape`.
    orientation: Option<String>,
    /// Room kept free all round, millimetres, 0 to 50 (10 when left out).
    margin: Option<f64>,
    /// Draw a bar of 100 mm at true size on each page, to hold a ruler against.
    #[serde(default)]
    check_mark: bool,
}

struct Plan {
    sheets: Vec<usize>,
    plans: Vec<PagePlan>,
    setup: PrintSetup,
}

fn make_plan(b: &Built, i: &PrintInput) -> Result<Plan, CommandError> {
    let count = b.drawing.sheets.len();
    let sheets: Vec<usize> = match i.sheets.as_deref().unwrap_or("all") {
        "all" => (0..count).collect(),
        "current" => vec![sheet_index(&b.drawing, None)?],
        "range" => parse_range(i.range.as_deref().unwrap_or(""), count).map_err(invalid)?,
        other => {
            return Err(invalid(format!(
                "`sheets` is all, current or range, not `{other}`."
            )));
        }
    };
    let paper = match (i.paper_width, i.paper_height) {
        (Some(w), Some(h)) => {
            if !(50.0..=5000.0).contains(&w) || !(50.0..=5000.0).contains(&h) {
                return Err(invalid("A paper is 50 to 5000 mm each way."));
            }
            (w, h)
        }
        (None, None) => {
            let name = i.paper.as_deref().unwrap_or("A4");
            paper_named(name).ok_or_else(|| {
                invalid(format!(
                    "There is no paper `{name}`. Use A4, A3, A2, A1, A0, Letter, Legal, Tabloid, ANSI C, ANSI D or ANSI E, or give paper_width and paper_height."
                ))
            })?
        }
        _ => {
            return Err(invalid(
                "Give both paper_width and paper_height, or neither.",
            ));
        }
    };
    let turn = match i.orientation.as_deref().unwrap_or("auto") {
        "auto" => Turn::Auto,
        "portrait" => Turn::Portrait,
        "landscape" => Turn::Landscape,
        other => {
            return Err(invalid(format!(
                "`orientation` is auto, portrait or landscape, not `{other}`."
            )));
        }
    };
    let margin = i.margin.unwrap_or(10.0);
    if !(0.0..=50.0).contains(&margin) {
        return Err(invalid("`margin` is 0 to 50 mm."));
    }
    let scale = parse_scale(i.scale.as_deref().unwrap_or("fit")).map_err(invalid)?;
    let setup = PrintSetup {
        paper,
        turn,
        margin,
        scale,
        check_mark: i.check_mark,
    };
    let mut plans = Vec::new();
    for &s in &sheets {
        let sc = scene_of(b, &b.drawing.sheets[s], vec![]);
        plans.push(plan_page(((sc.width), (sc.height)), &setup));
    }
    Ok(Plan {
        sheets,
        plans,
        setup,
    })
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn plan_json(b: &Built, p: &Plan) -> Value {
    let pages: Vec<Value> = p
        .sheets
        .iter()
        .zip(&p.plans)
        .enumerate()
        .map(|(n, (&s, pl))| {
            let sheet = &b.drawing.sheets[s];
            json!({
                "page": n + 1,
                "sheet": sheet.name,
                "sheet_number": s + 1,
                "paper_mm": [round3(pl.page.0), round3(pl.page.1)],
                "scale": round3(pl.scale),
                "percent": round3(pl.scale * 100.0),
                "printed_100mm": round3(pl.printed(100.0)),
                "offset_mm": [round3(pl.offset.0), round3(pl.offset.1)],
                "cropped": pl.cropped,
                "true_size": (pl.scale - 1.0).abs() < 1e-9,
            })
        })
        .collect();
    json!({
        "pages": pages,
        "paper_mm": [round3(p.setup.paper.0), round3(p.setup.paper.1)],
        "margin": p.setup.margin,
        "check_mark": p.setup.check_mark,
    })
}

fn plan_warnings(mut o: Output, p: &Plan, b: &Built) -> Output {
    for (&s, pl) in p.sheets.iter().zip(&p.plans) {
        let name = &b.drawing.sheets[s].name;
        if pl.cropped {
            o = o.with_warning(format!(
                "Sheet {name} is larger than the printable area at {:.1} %: its edges are cut off. Use a larger paper, a smaller scale or fit.",
                pl.scale * 100.0
            ));
        }
        if (pl.scale - 1.0).abs() > 1e-9 {
            o = o.with_warning(format!(
                "Sheet {name} prints at {:.1} %: a length of 100 mm on the sheet is {:.1} mm on the paper. Use 1:1 for true size.",
                pl.scale * 100.0,
                pl.printed(100.0)
            ));
        }
    }
    o
}

fn print_plan(session: &mut Session, i: PrintInput) -> CommandResult {
    let (doc, b) = built(session, i.doc.as_deref())?;
    let p = make_plan(&b, &i)?;
    let mut out = plan_json(&b, &p);
    out["doc"] = json!(doc);
    Ok(plan_warnings(warnings(Output::new(out), &b), &p, &b))
}

fn print(session: &mut Session, i: PrintInput) -> CommandResult {
    let Some(path) = i.path.as_deref() else {
        return Err(invalid("`path` says where to write the PDF."));
    };
    let path = target(session, path, "pdf", i.overwrite)?;
    let (doc, b) = built(session, i.doc.as_deref())?;
    let p = make_plan(&b, &i)?;
    let scenes: Vec<Scene> = p
        .sheets
        .iter()
        .map(|&s| scene_of(&b, &b.drawing.sheets[s], vec![]))
        .collect();
    let title = match b.drawing.properties.get("Title").filter(|t| !t.is_empty()) {
        Some(t) => t.clone(),
        None => b.ctx.title(),
    };
    let bytes = to_pdf_printed(&scenes, &p.plans, &title);
    write(&path, &bytes)?;
    let mut out = plan_json(&b, &p);
    out["doc"] = json!(doc);
    out["path"] = json!(path.display().to_string());
    out["bytes"] = json!(bytes.len());
    Ok(plan_warnings(warnings(Output::new(out), &b), &p, &b))
}

pub(super) fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "drawing.print_plan", CommandKind::Read,
        "Say what printing the drawing would give: the sheets chosen (all, current or a range), the paper and its direction, the scale (fit, 1:1 or your own), the margin, and for every page how long 100 mm on the sheet is on the paper. Writes nothing. Example: {\"sheets\": \"all\", \"paper\": \"A4\", \"scale\": \"fit\", \"margin\": 10}.",
        print_plan);
    r.add(MODULE, "drawing.print", CommandKind::Session,
        "Print the drawing to a PDF inside the project folder: all sheets, the active one or a range, on a paper (A4 to A0, Letter, ANSI or your own size) in portrait or landscape, with a margin, at fit, 1:1 (true size) or your own scale. A real printer is not driven: the PDF is what goes to it. Example: {\"path\": \"plate-print\", \"sheets\": \"range\", \"range\": \"1-2\", \"paper\": \"A3\", \"scale\": \"1:1\", \"orientation\": \"landscape\", \"margin\": 10, \"check_mark\": true}.",
        print);
    r.mark_writes_files("drawing.print");
}
