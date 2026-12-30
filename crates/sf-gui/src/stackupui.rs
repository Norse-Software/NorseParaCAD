//! The Tolerance Stack window (wave 6): a one-dimensional tolerance stack-up typed as a chain of
//! dimensions (name, nominal size, upper and lower deviation, whether it adds to the closing
//! dimension or takes from it, and its spread), worked out by `analysis.stackup` in
//! `sf-analysis`: worst case, root sum of squares and, when asked, a Monte Carlo run with a fixed
//! seed whose histogram is drawn in the window with the limits over it. Save report writes it all
//! as a text file.
//!
//! Nothing is worked out here except where the bars go: the numbers are the command's, the same an
//! agent gets. Every result is indicative, not a certification, and the window says so.

use eframe::egui::{self, Color32, Pos2, Rect, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::analysisui::{DISCLAIMER, sig};
use crate::shell::Shell;

/// The id of the window, for tests.
pub const WINDOW: &str = "stackup_window";

/// The title of the window and the name of its ribbon button.
pub const TITLE: &str = "Tolerance Stack";

/// How wide the inside of the window is.
pub const WIDTH: f32 = 440.0;

/// How tall the histogram is.
pub const HISTOGRAM_HEIGHT: f32 = 90.0;

/// About how tall the window is when it opens.
const WINDOW_GUESS: f32 = 560.0;

/// The Monte Carlo choices: what the person reads and the number of samples (0: none).
pub const SAMPLES: &[(&str, usize)] = &[
    ("Off", 0),
    ("10 000 samples", 10_000),
    ("100 000 samples", 100_000),
    ("1 000 000 samples", 1_000_000),
];

/// The spreads a dimension can have: what the person reads and the word the command takes.
pub const DISTRIBUTIONS: &[(&str, &str)] = &[("Normal", "normal"), ("Uniform", "uniform")];

/// The ways a dimension counts: what the person reads and the word the command takes.
pub const DIRECTIONS: &[(&str, &str)] = &[("Adds (+)", "+"), ("Takes away (-)", "-")];

/// The seed of the Monte Carlo run: the same numbers every time.
pub const SEED: u64 = 1;

/// One dimension of the chain as typed.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DimRow {
    pub name: String,
    pub nominal: String,
    pub upper: String,
    pub lower: String,
    /// It takes from the closing dimension.
    pub minus: bool,
    pub uniform: bool,
}

/// The state of the window.
#[derive(Debug, Clone)]
pub struct StackupUi {
    pub open: bool,
    pub rows: Vec<DimRow>,
    pub lower_limit: String,
    pub upper_limit: String,
    /// The Monte Carlo choice (index into [`SAMPLES`]).
    pub samples: usize,
    /// The last answer of `analysis.stackup`.
    pub result: Option<Value>,
    /// The arguments the result was worked out for: other ones make it old.
    pub made_for: Option<Value>,
    pub error: Option<String>,
    pub busy: bool,
    /// Answers to `analysis.stackup`, for tests.
    pub answers: u64,
    /// The last command sent and its arguments, for tests.
    pub last: Option<(String, Value)>,
    /// The text file of the last report saved.
    pub report: Option<String>,
    /// The bars of the histogram drawn last time and whether each is outside the limits, for
    /// tests.
    pub bars: Vec<(Rect, bool)>,
    /// The window as it was drawn last time.
    pub window_rect: Option<Rect>,
}

impl Default for StackupUi {
    fn default() -> Self {
        StackupUi {
            open: false,
            rows: vec![
                DimRow {
                    name: "D1".into(),
                    ..DimRow::default()
                },
                DimRow {
                    name: "D2".into(),
                    minus: true,
                    ..DimRow::default()
                },
            ],
            lower_limit: String::new(),
            upper_limit: String::new(),
            samples: 2,
            result: None,
            made_for: None,
            error: None,
            busy: false,
            answers: 0,
            last: None,
            report: None,
            bars: Vec::new(),
            window_rect: None,
        }
    }
}

/// A number typed in a field: `Ok(None)` for an empty field, the number, or what is wrong.
fn number(text: &str, what: &str) -> Result<Option<f64>, String> {
    let t = text.trim().replace(',', ".");
    if t.is_empty() {
        return Ok(None);
    }
    match t.parse::<f64>() {
        Ok(x) if x.is_finite() => Ok(Some(x)),
        _ => Err(format!("{what}: type a number of mm.")),
    }
}

/// The arguments of `analysis.stackup` for what is typed, or the words that say what to fix.
pub fn stack_args(
    rows: &[DimRow],
    lower_limit: &str,
    upper_limit: &str,
    samples: usize,
) -> Result<Value, String> {
    if rows.is_empty() {
        return Err("Add a dimension first.".to_owned());
    }
    let mut dims = Vec::with_capacity(rows.len());
    for (k, r) in rows.iter().enumerate() {
        let name = if r.name.trim().is_empty() {
            format!("D{}", k + 1)
        } else {
            r.name.trim().to_owned()
        };
        let nominal = number(&r.nominal, &format!("{name} nominal"))?
            .ok_or_else(|| format!("{name}: type its nominal size."))?;
        let upper = number(&r.upper, &format!("{name} upper"))?.unwrap_or(0.0);
        let lower = number(&r.lower, &format!("{name} lower"))?.unwrap_or(0.0);
        if upper < lower {
            return Err(format!(
                "{name}: the upper deviation is below the lower one."
            ));
        }
        dims.push(json!({
            "name": name,
            "nominal": nominal,
            "upper": upper,
            "lower": lower,
            "direction": DIRECTIONS[usize::from(r.minus)].1,
            "distribution": DISTRIBUTIONS[usize::from(r.uniform)].1,
        }));
    }
    let mut args = json!({"dimensions": dims});
    let lo = number(lower_limit, "Lower limit")?;
    let hi = number(upper_limit, "Upper limit")?;
    if let (Some(a), Some(b)) = (lo, hi)
        && b < a
    {
        return Err("The upper limit is below the lower limit.".to_owned());
    }
    if let Some(a) = lo {
        args["lower_limit"] = json!(a);
    }
    if let Some(b) = hi {
        args["upper_limit"] = json!(b);
    }
    let n = SAMPLES.get(samples).map_or(0, |s| s.1);
    if n > 0 {
        args["samples"] = json!(n);
        args["seed"] = json!(SEED);
    }
    Ok(args)
}

/// The bars of a histogram of `counts` over `min..max` in `rect`, the x axis running over `lo..hi`
/// (the histogram's range widened to take in the limits). Each bar is as wide as its bin, as high
/// as its count over the highest, and is outside when its bin's middle is below `lower` or above
/// `upper`.
pub fn histogram_bars(
    min: f64,
    max: f64,
    counts: &[u64],
    limits: (Option<f64>, Option<f64>),
    rect: Rect,
) -> Vec<(Rect, bool)> {
    let n = counts.len();
    let top = counts.iter().copied().max().unwrap_or(0);
    if n == 0 || top == 0 || max.partial_cmp(&min) != Some(std::cmp::Ordering::Greater) {
        return Vec::new();
    }
    let (lo, hi) = axis_range(min, max, limits);
    let x = |v: f64| rect.min.x + ((v - lo) / (hi - lo)) as f32 * rect.width();
    let w = (max - min) / n as f64;
    counts
        .iter()
        .enumerate()
        .filter(|(_, c)| **c > 0)
        .map(|(k, c)| {
            let (a, b) = (min + k as f64 * w, min + (k + 1) as f64 * w);
            let mid = 0.5 * (a + b);
            let h = (*c as f64 / top as f64) as f32 * rect.height();
            let outside = limits.0.is_some_and(|l| mid < l) || limits.1.is_some_and(|u| mid > u);
            (
                Rect::from_min_max(Pos2::new(x(a), rect.max.y - h), Pos2::new(x(b), rect.max.y)),
                outside,
            )
        })
        .collect()
}

/// The range of the histogram's x axis: the histogram's, widened to the limits and by a twentieth
/// at each side.
pub fn axis_range(min: f64, max: f64, limits: (Option<f64>, Option<f64>)) -> (f64, f64) {
    let mut lo = min;
    let mut hi = max;
    for l in [limits.0, limits.1].into_iter().flatten() {
        lo = lo.min(l);
        hi = hi.max(l);
    }
    let pad = 0.05 * (hi - lo);
    (lo - pad, hi + pad)
}

/// `0.1 to 0.35 mm`, and whether it keeps within the limits.
pub fn range_text(r: &Value) -> String {
    let within = match r["within_limits"].as_bool() {
        Some(true) => ", within the limits",
        Some(false) => ", outside the limits",
        None => "",
    };
    format!(
        "{} to {} mm{within}",
        sig(r["min"].as_f64().unwrap_or(f64::NAN), 4),
        sig(r["max"].as_f64().unwrap_or(f64::NAN), 4)
    )
}

/// The lines of a result, as the window shows them and the report writes them.
pub fn result_lines(r: &Value) -> Vec<String> {
    let mut out = vec![
        format!(
            "Nominal closing dimension: {} mm",
            sig(r["nominal"].as_f64().unwrap_or(f64::NAN), 4)
        ),
        format!("Worst case: {}", range_text(&r["worst_case"])),
        format!("Root sum of squares: {}", range_text(&r["rss"])),
    ];
    let st = &r["statistical"];
    let mut stat = format!(
        "Statistical: mean {} mm, standard deviation {} mm",
        sig(st["mean"].as_f64().unwrap_or(f64::NAN), 4),
        sig(st["std_dev"].as_f64().unwrap_or(f64::NAN), 3)
    );
    if let Some(c) = st["cpk"].as_f64() {
        stat.push_str(&format!(", Cpk {c:.2}"));
    }
    if let Some(o) = st["estimated_outside"].as_f64() {
        stat.push_str(&format!(", about {} % outside", sig(100.0 * o, 2)));
    }
    out.push(stat);
    let mc = &r["monte_carlo"];
    if mc.is_object() {
        let mut line = format!(
            "Monte Carlo ({} samples, seed {}): mean {} mm, standard deviation {} mm, 99.73 % between {} and {} mm",
            mc["samples"],
            mc["seed"],
            sig(mc["mean"].as_f64().unwrap_or(f64::NAN), 4),
            sig(mc["std_dev"].as_f64().unwrap_or(f64::NAN), 3),
            sig(mc["p_low"].as_f64().unwrap_or(f64::NAN), 4),
            sig(mc["p_high"].as_f64().unwrap_or(f64::NAN), 4),
        );
        if let Some(o) = mc["outside"].as_f64() {
            line.push_str(&format!(", {} % outside", sig(100.0 * o, 2)));
        }
        out.push(line);
    }
    out
}

/// The share lines: `Housing: 80 % of the worst case, 94 % of the variance`.
pub fn share_lines(r: &Value) -> Vec<String> {
    r["shares"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| {
            format!(
                "{}: {:.0} % of the worst case, {:.0} % of the variance",
                s["name"].as_str().unwrap_or("?"),
                100.0 * s["worst_case"].as_f64().unwrap_or(0.0),
                100.0 * s["variance"].as_f64().unwrap_or(0.0)
            )
        })
        .collect()
}

/// The text of Save report: the chain, the results, the shares, the histogram as a column of
/// counts, the warnings and the disclaimer.
pub fn report_text(r: &Value) -> String {
    let mut out = String::new();
    out.push_str("Tolerance stack-up\n");
    out.push_str(&format!("{DISCLAIMER}.\n\n"));
    out.push_str("Dimension             Nominal     Upper     Lower  Sign  Spread\n");
    for d in r["dimensions"].as_array().into_iter().flatten() {
        let s = d["sensitivity"].as_f64().unwrap_or(1.0);
        out.push_str(&format!(
            "{:<20}  {:>8}  {:>8}  {:>8}  {:>4}  {}\n",
            d["name"].as_str().unwrap_or("?"),
            sig(d["nominal"].as_f64().unwrap_or(f64::NAN), 5),
            sig(d["upper"].as_f64().unwrap_or(0.0), 3),
            sig(d["lower"].as_f64().unwrap_or(0.0), 3),
            if s < 0.0 { "-" } else { "+" },
            d["distribution"].as_str().unwrap_or("?"),
        ));
    }
    let limits = &r["limits"];
    out.push_str(&format!(
        "\nLimits: lower {}, upper {}\n\n",
        limits["lower"]
            .as_f64()
            .map_or("none".to_owned(), |v| format!("{v} mm")),
        limits["upper"]
            .as_f64()
            .map_or("none".to_owned(), |v| format!("{v} mm")),
    ));
    for l in result_lines(r) {
        out.push_str(&l);
        out.push('\n');
    }
    out.push_str("\nShares:\n");
    for l in share_lines(r) {
        out.push_str(&format!("- {l}\n"));
    }
    let h = &r["monte_carlo"]["histogram"];
    if let (Some(min), Some(max), Some(counts)) =
        (h["min"].as_f64(), h["max"].as_f64(), h["counts"].as_array())
        && !counts.is_empty()
    {
        out.push_str("\nHistogram (bin from, count):\n");
        let w = (max - min) / counts.len() as f64;
        for (k, c) in counts.iter().enumerate() {
            out.push_str(&format!(
                "{:>10}  {}\n",
                sig(min + k as f64 * w, 4),
                c.as_u64().unwrap_or(0)
            ));
        }
    }
    let warnings: Vec<&str> = r["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    if !warnings.is_empty() {
        out.push_str("\nWarnings:\n");
        for w in warnings {
            out.push_str(&format!("- {w}\n"));
        }
    }
    if let Some(n) = r["note"].as_str() {
        out.push_str(&format!("\n{n}\n"));
    }
    out
}

fn button(ui: &mut egui::Ui, label: &str, tip: &str, enabled: bool, why: Option<&str>) -> bool {
    let b = ui.add_enabled(enabled, egui::Button::new(label));
    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
    crate::tips::on(b, tip, label, if enabled { None } else { why }).clicked()
}

fn labelled(ui: &mut egui::Ui, text: &str, rich: RichText) {
    let l = ui.label(rich);
    l.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
}

/// A text field with a name (for screen readers and tests) and a tip.
fn field(ui: &mut egui::Ui, text: &mut String, width: f32, hint: &str, name: &str, key: &str) {
    let t = crate::theme::paint::field(
        ui,
        egui::TextEdit::singleline(text)
            .desired_width(width)
            .hint_text(hint),
        "",
    );
    t.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, name));
    crate::tips::on(t, key, name, None);
}

/// A combo box with a name and a tip, choosing among `items`.
fn combo(ui: &mut egui::Ui, name: &str, key: &str, chosen: &mut usize, items: &[&str]) {
    let r = egui::ComboBox::from_id_salt(("stackup", name))
        .selected_text(items.get(*chosen).copied().unwrap_or("?"))
        .show_ui(ui, |ui| {
            for (i, it) in items.iter().enumerate() {
                ui.selectable_value(chosen, i, *it);
            }
        });
    r.response
        .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, name));
    crate::tips::on(r.response, key, name, None);
}

impl Shell {
    /// The Tolerance Stack button: open the window (it needs no document of its own).
    pub fn stackup_open(&mut self) {
        if self.live.is_none() {
            self.status = "Tolerance Stack: the session is not running".into();
            return;
        }
        self.stress.stack.open = true;
        self.status = format!("Tolerance Stack: {DISCLAIMER}");
    }

    /// Close the window (its Close button, Esc).
    pub fn stackup_close(&mut self) {
        self.stress.stack.open = false;
        if self.status.starts_with("Tolerance Stack:") {
            self.status.clear();
        }
    }

    /// The answer of `analysis.stackup`.
    pub fn stackup_answered(&mut self, result: &Value) {
        let s = &mut self.stress.stack;
        s.busy = false;
        s.answers += 1;
        if result["ok"] == json!(true) {
            s.result = Some(result["result"].clone());
            s.error = None;
            self.status = format!(
                "Tolerance Stack: worst case {} ({DISCLAIMER})",
                range_text(&result["result"]["worst_case"])
            );
        } else {
            s.result = None;
            let m = result["error"]["message"]
                .as_str()
                .unwrap_or("The command failed.");
            s.error = Some(
                match result["error"]["hint"].as_str().filter(|h| !h.is_empty()) {
                    Some(h) => format!("{m} {h}"),
                    None => m.to_owned(),
                },
            );
        }
    }

    /// The histogram of a Monte Carlo run with the limits over it.
    fn stackup_histogram(ui: &mut egui::Ui, r: &Value, bars_out: &mut Vec<(Rect, bool)>) {
        let h = &r["monte_carlo"]["histogram"];
        let (Some(min), Some(max)) = (h["min"].as_f64(), h["max"].as_f64()) else {
            return;
        };
        let counts: Vec<u64> = h["counts"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|c| c.as_u64().unwrap_or(0))
            .collect();
        let limits = (r["limits"]["lower"].as_f64(), r["limits"]["upper"].as_f64());
        let w = ui.available_width();
        let (rect, resp) =
            ui.allocate_exact_size(egui::vec2(w, HISTOGRAM_HEIGHT), egui::Sense::hover());
        let k = crate::theme::tokens_of(ui);
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, k.well);
        let bars = histogram_bars(min, max, &counts, limits, rect);
        for (b, outside) in &bars {
            let fill: Color32 = if *outside { k.danger } else { k.accent };
            painter.rect_filled(b.shrink2(egui::vec2(0.25, 0.0)), 0.0, fill);
        }
        let (lo, hi) = axis_range(min, max, limits);
        let x = |v: f64| rect.min.x + ((v - lo) / (hi - lo)) as f32 * rect.width();
        for l in [limits.0, limits.1].into_iter().flatten() {
            painter.line_segment(
                [Pos2::new(x(l), rect.min.y), Pos2::new(x(l), rect.max.y)],
                egui::Stroke::new(1.5, k.warning),
            );
        }
        let words = format!(
            "Histogram of {} Monte Carlo samples from {} to {} mm",
            r["monte_carlo"]["samples"],
            sig(min, 4),
            sig(max, 4)
        );
        resp.widget_info(|| WidgetInfo::labeled(WidgetType::Image, true, &words));
        crate::tips::on(resp, "stack:Histogram", "Histogram", None);
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} mm", sig(lo, 4))).small());
            ui.add_space((w - 140.0).max(0.0));
            ui.label(RichText::new(format!("{} mm", sig(hi, 4))).small());
        });
        *bars_out = bars;
    }

    /// The window. It needs no document: it stays while any document (or Home) is in front.
    pub fn stackup_ui(&mut self, ctx: &egui::Context) {
        if !self.stress.stack.open {
            self.stress.stack.window_rect = None;
            self.stress.stack.bars.clear();
            return;
        }
        let mut close = false;
        let mut save = false;
        let mut run: Option<Value> = None;
        let keep = self.view_window_keep();
        let opening = self.stress.stack.window_rect.is_none();
        let guess = self
            .stress
            .stack
            .window_rect
            .map_or(WINDOW_GUESS, |r| r.height())
            .min(keep.height());
        let (window, _) = self.at_view_right_fitting(
            ctx,
            egui::Window::new(TITLE),
            egui::Id::new(WINDOW),
            guess,
            opening,
        );
        let window = window.resizable(false).default_width(WIDTH);
        let purpose = crate::dialogshell::purpose_of(TITLE).filter(|_| keep.height() >= 420.0);
        let head = crate::dialogshell::Head::new(TITLE).purpose(purpose);
        let s = &mut self.stress.stack;
        let busy = s.busy;
        let args = stack_args(&s.rows, &s.lower_limit, &s.upper_limit, s.samples);
        let shown = crate::dialogshell::show(ctx, egui::Id::new(WINDOW), window, &head, |ui| {
            ui.set_width(WIDTH);
            let line = ui.spacing().interact_size.y;
            let gap = ui.spacing().item_spacing.y;
            let below = crate::dialogshell::footer_height(ui)
                + ui.spacing().window_margin.sum().y
                + 2.0 * crate::theme::stroke::HAIRLINE
                + gap;
            let room =
                (keep.height() - crate::dialogshell::title_height(ui, purpose.is_some()) - below)
                    .max(3.0 * line);
            let mut bars = Vec::new();
            egui::ScrollArea::vertical()
                .id_salt("stackup-window-scroll")
                .max_height(room)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_width(WIDTH - ui.spacing().scroll.allocated_width());
                    let k = crate::theme::tokens_of(ui);
                    labelled(ui, DISCLAIMER, RichText::new(DISCLAIMER).strong().color(k.warning));
                    let how = "A chain of dimensions along one line: each adds to the closing dimension or takes from it.";
                    labelled(ui, how, RichText::new(how).weak().small());
                    ui.separator();
                    let mut remove = None;
                    let many = s.rows.len() > 1;
                    for (n, row) in s.rows.iter_mut().enumerate() {
                        let i = n + 1;
                        ui.horizontal(|ui| {
                            field(ui, &mut row.name, 70.0, "name", &format!("Name {i}"), "stack:Name");
                            field(ui, &mut row.nominal, 60.0, "nominal", &format!("Nominal {i}"), "stack:Nominal");
                            field(ui, &mut row.upper, 50.0, "+0.1", &format!("Upper {i}"), "stack:Upper");
                            field(ui, &mut row.lower, 50.0, "-0.1", &format!("Lower {i}"), "stack:Lower");
                            let name = format!("Remove {i}");
                            let why = (!many).then_some("The chain needs one dimension at least.");
                            if crate::dialogshell::remove_button_for(ui, &name, "stack:Remove", why)
                                .clicked()
                                && many
                            {
                                remove = Some(n);
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.add_space(crate::theme::space::LG);
                            let mut d = usize::from(row.minus);
                            let names: Vec<&str> = DIRECTIONS.iter().map(|x| x.0).collect();
                            combo(ui, &format!("Direction {i}"), "stack:Direction", &mut d, &names);
                            row.minus = d == 1;
                            let mut u = usize::from(row.uniform);
                            let names: Vec<&str> = DISTRIBUTIONS.iter().map(|x| x.0).collect();
                            combo(ui, &format!("Spread {i}"), "stack:Distribution", &mut u, &names);
                            row.uniform = u == 1;
                        });
                    }
                    if let Some(n) = remove {
                        s.rows.remove(n);
                    }
                    if button(ui, "Add dimension", "stack:Add dimension", !busy, None) {
                        let n = s.rows.len() + 1;
                        s.rows.push(DimRow {
                            name: format!("D{n}"),
                            ..DimRow::default()
                        });
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label("Limits");
                        field(ui, &mut s.lower_limit, 60.0, "none", "Lower limit", "stack:Lower limit");
                        ui.label("to");
                        field(ui, &mut s.upper_limit, 60.0, "none", "Upper limit", "stack:Upper limit");
                        ui.label("mm");
                    });
                    ui.horizontal(|ui| {
                        ui.label("Monte Carlo");
                        let names: Vec<&str> = SAMPLES.iter().map(|x| x.0).collect();
                        combo(ui, "Monte Carlo", "stack:Monte Carlo", &mut s.samples, &names);
                    });
                    if let Err(e) = &args {
                        labelled(ui, e, RichText::new(e.as_str()).weak().small());
                    }
                    if let Some(e) = &s.error {
                        labelled(ui, e, RichText::new(e.as_str()).color(k.danger));
                    }
                    let Some(r) = s.result.clone() else {
                        return;
                    };
                    ui.separator();
                    for (n, l) in result_lines(&r).into_iter().enumerate() {
                        let colour = match (n, r["worst_case"]["within_limits"].as_bool()) {
                            (1, Some(true)) => k.success,
                            (1, Some(false)) => k.danger,
                            _ => k.text,
                        };
                        labelled(ui, &l, RichText::new(l.as_str()).color(colour));
                    }
                    for l in share_lines(&r) {
                        labelled(ui, &l, RichText::new(l.as_str()).small());
                    }
                    Self::stackup_histogram(ui, &r, &mut bars);
                    for w in r["warnings"].as_array().into_iter().flatten() {
                        if let Some(w) = w.as_str() {
                            labelled(ui, w, RichText::new(w).weak().small());
                        }
                    }
                    if s.made_for.as_ref() != args.as_ref().ok() {
                        let t = "The chain has changed since: press Run again.";
                        labelled(ui, t, RichText::new(t).color(k.warning));
                    }
                    if let Some(p) = &s.report {
                        let t = format!("Report saved: {p}");
                        labelled(ui, &t, RichText::new(t.as_str()).weak().small());
                    }
                });
            s.bars = bars;
            crate::dialogshell::footer(ui, None, |ui| {
                let label = if busy { "Working..." } else { "Run" };
                let can = !busy && args.is_ok();
                let r = crate::dialogshell::primary_button(ui, label, can);
                let why = args.as_ref().err().map(String::as_str);
                if crate::tips::on(r, "stack:Run", label, if can { None } else { why }).clicked()
                    && can
                {
                    run = args.as_ref().ok().cloned();
                }
                if button(ui, "Close", "stack:Close", true, None) {
                    close = true;
                }
                if button(
                    ui,
                    "Save report",
                    "stack:Save report",
                    !busy && s.result.is_some(),
                    Some("Run first."),
                ) {
                    save = true;
                }
            });
        });
        self.stress.stack.window_rect = shown.rect;
        if let Some(a) = run
            && let Some(l) = &self.live
        {
            l.command("analysis.stackup", a.clone());
            let s = &mut self.stress.stack;
            s.busy = true;
            s.made_for = Some(a.clone());
            s.last = Some(("analysis.stackup".to_owned(), a));
        }
        if save {
            self.stress.report_for = crate::analysisui::ReportFor::Stackup;
            self.ask_file(crate::files::Purpose::ExportAnalysis);
        }
        if close {
            self.stackup_close();
        }
    }
}
