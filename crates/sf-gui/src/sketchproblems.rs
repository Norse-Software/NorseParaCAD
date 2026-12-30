//! The sketch's problems list (P1 error UX, `docs/RESEARCH-ERROR-UX.md` item 2), behind the
//! badge over the canvas: the constraints that conflict (the sketch does not solve), those that
//! repeat the others, and the loose ends of the outline with the gap to the nearest other end.
//! A click on a row selects what it is about and brings it to the middle of the canvas;
//! Previous and Next step through the rows. A row goes when the sketch no longer has it (the
//! list is read from every new `sketch.info`). Nothing here is new to the solver: the conflicts
//! are its own, the repeats and the loose ends are `sketch.info`'s `status.redundant` and
//! `open_ends`.

use eframe::egui::{self, Color32, Context, CornerRadius, Frame, Margin, RichText, Sense, Ui};
use eframe::egui::{WidgetInfo, WidgetType, vec2};

use crate::messages::{Severity, mark, mark_side};
use crate::shell::Shell;
use crate::sketchedit::{Pick, SketchView, V2};
use crate::theme::{self, radius, space};

/// The tip keys of this module's controls (for `tests/tips.rs`).
pub const TIP_KEYS: [&str; 4] = [
    "sketch:Problems",
    "sketch:Previous problem",
    "sketch:Next problem",
    "sketch:Problem row",
];

/// The id of the window.
pub const WINDOW_ID: &str = "norse-sketch-problems";

/// What a row is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Conflict,
    Redundant,
    OpenEnd,
}

/// One row of the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub kind: Kind,
    pub severity: Severity,
    pub title: String,
    pub text: String,
    /// What a click selects.
    pub select: Vec<Pick>,
    /// Where it is in the sketch (the canvas is brought there).
    pub at: Option<V2>,
}

/// A number as the sketch shows it (three decimals at most, no trailing zeros).
fn num(v: f64) -> String {
    crate::params::trim_number((v * 1000.0).round() / 1000.0)
}

fn place(at: V2) -> String {
    format!("({}, {})", num(at[0]), num(at[1]))
}

/// The rows for a sketch: the conflicts first, then the repeats, then the loose ends.
pub fn items(v: &SketchView) -> Vec<Item> {
    let mut out = Vec::new();
    let of_constraint = |id: u64| -> (Vec<Pick>, Option<V2>) {
        let Some(c) = v.constraints.iter().find(|c| c.id == id) else {
            return (vec![], None);
        };
        let mut picks: Vec<Pick> = c.entities.iter().map(|e| Pick::Entity(*e)).collect();
        picks.extend(c.points.iter().map(|p| Pick::Point(*p)));
        let mut pts: Vec<V2> = c
            .points
            .iter()
            .filter_map(|p| v.point(*p).map(|p| p.at))
            .collect();
        for e in &c.entities {
            if let Some(e) = v.entities.iter().find(|x| x.id == *e) {
                pts.extend(e.points.iter().filter_map(|p| v.point(*p).map(|p| p.at)));
            }
        }
        let at = (!pts.is_empty()).then(|| {
            let n = pts.len() as f64;
            [
                pts.iter().map(|p| p[0]).sum::<f64>() / n,
                pts.iter().map(|p| p[1]).sum::<f64>() / n,
            ]
        });
        (picks, at)
    };
    let name = |c: &crate::sketchedit::Conflict| -> String {
        if !c.name.is_empty() {
            c.name.clone()
        } else if c.description.is_empty() {
            "A constraint".to_owned()
        } else {
            c.description.clone()
        }
    };
    for c in &v.conflicts {
        let (select, at) = of_constraint(c.constraint);
        out.push(Item {
            kind: Kind::Conflict,
            severity: Severity::Warning,
            title: format!("{} conflicts with the others", name(c)),
            text: format!(
                "{}. The sketch cannot hold it with the rest: delete it or another of the \
                 marked ones.",
                c.description
            ),
            select,
            at,
        });
    }
    for c in &v.redundant {
        let (select, at) = of_constraint(c.constraint);
        out.push(Item {
            kind: Kind::Redundant,
            severity: Severity::Info,
            title: format!("{} repeats the others", name(c)),
            text: format!(
                "{}. The others already hold what it holds; it can be deleted.",
                c.description
            ),
            select,
            at,
        });
    }
    for e in &v.open_ends {
        let text = match (e.gap, e.nearest.and_then(|p| v.point(p))) {
            (Some(g), Some(p)) => format!(
                "Nothing meets this end. The nearest other loose end is {} mm away, at {}.",
                num(g),
                place(p.at)
            ),
            _ => "Nothing meets this end, so the outline is not closed here.".to_owned(),
        };
        out.push(Item {
            kind: Kind::OpenEnd,
            severity: Severity::Info,
            title: format!("Loose end at {}", place(e.at)),
            text,
            select: vec![Pick::Point(e.point)],
            at: Some(e.at),
        });
    }
    out
}

/// The button beside the sketch's badge that opens the list: "Problems (3)". Nothing when the
/// sketch has none.
pub fn badge_button(ui: &mut Ui, v: &SketchView, shell_msgs: &mut crate::messages::Messages) {
    let n = items(v).len();
    if n == 0 {
        return;
    }
    let open = shell_msgs.sketch_list == Some(v.feature);
    let label = format!("Problems ({n})");
    let b = ui.add(egui::Button::selectable(open, label.as_str()));
    b.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, open, "Sketch problems"));
    if crate::tips::on(b, TIP_KEYS[0], "Sketch problems", None).clicked() {
        shell_msgs.sketch_list = if open { None } else { Some(v.feature) };
        shell_msgs.sketch_at = 0;
    }
}

/// Select row `at` of the list and bring it to the middle of the canvas.
fn go_to(shell: &mut Shell, item: &Item) {
    if let Some(e) = shell.sketch.as_mut() {
        e.selection = item.select.clone();
        if let Some(at) = item.at {
            e.cam.centre = at;
        }
    }
    // said as information: the words of a row must not raise a card of their own
    shell.notify(Severity::Info, item.title.clone());
}

/// The list's window, while it is open for the sketch being edited.
pub fn list_ui(ctx: &Context, shell: &mut Shell) {
    let Some(id) = shell.msgs.sketch_list else {
        return;
    };
    let Some(v) = shell
        .sketch
        .as_ref()
        .filter(|e| e.feature == id)
        .and_then(|e| e.view.clone())
    else {
        // the sketch was left: the list goes with it
        shell.msgs.sketch_list = None;
        return;
    };
    let rows = items(&v);
    if rows.is_empty() {
        // nothing left to show: the list closes by itself
        shell.msgs.sketch_list = None;
        return;
    }
    let at = shell.msgs.sketch_at.min(rows.len() - 1);
    let t = theme::tokens(ctx);
    let room = shell.side_room().0;
    let head = crate::dialogshell::Head::new("Sketch problems")
        .purpose(Some("What keeps the sketch from solving or closing."))
        .closable();
    let width = 380.0_f32.min(room.width() - 2.0 * space::MD).max(200.0);
    let w = egui::Window::new("Sketch problems")
        .fixed_pos(room.left_top() + vec2(space::MD, space::MD))
        .constrain_to(ctx.content_rect())
        .resizable(false)
        .fixed_size(vec2(width, 0.0));
    let mut pick: Option<usize> = None;
    let mut close = false;
    let shown = crate::dialogshell::show(ctx, egui::Id::new(WINDOW_ID), w, &head, |ui| {
        egui::ScrollArea::vertical()
            .max_height((ctx.content_rect().height() * 0.5).clamp(160.0, 420.0))
            .min_scrolled_height((ctx.content_rect().height() * 0.5).clamp(160.0, 420.0))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for (i, it) in rows.iter().enumerate() {
                    let chosen = i == at;
                    let r = Frame::new()
                        .fill(if chosen {
                            t.accent_soft
                        } else {
                            Color32::TRANSPARENT
                        })
                        .corner_radius(CornerRadius::same(radius::MD.round() as u8))
                        .inner_margin(Margin::same(space::XS as i8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_top(|ui| {
                                mark(ui, it.severity, mark_side(ui));
                                ui.vertical(|ui| {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&it.title).strong().color(t.text),
                                        )
                                        .selectable(false),
                                    );
                                    ui.add(
                                        egui::Label::new(RichText::new(&it.text).color(t.text))
                                            .selectable(false)
                                            .wrap(),
                                    );
                                });
                            });
                        });
                    let r = ui.interact(
                        r.response.rect,
                        egui::Id::new(WINDOW_ID).with(("row", i)),
                        Sense::click(),
                    );
                    let said = format!("{}: {}. {}", it.severity.label(), it.title, it.text);
                    r.widget_info(|| {
                        WidgetInfo::selected(WidgetType::SelectableLabel, true, chosen, &said)
                    });
                    if r.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if crate::tips::on(r, TIP_KEYS[3], "Select it", None).clicked() {
                        pick = Some(i);
                    }
                }
            });
        crate::dialogshell::footer(ui, Some(&format!("{} of {}", at + 1, rows.len())), |ui| {
            let c = crate::dialogshell::primary_button(ui, "Close", true);
            if crate::tips::on(c, crate::messages::TIP_KEYS[1], "Close", None).clicked() {
                close = true;
            }
            let n = crate::dialogshell::secondary_button(ui, "Next", rows.len() > 1);
            if crate::tips::on(n, TIP_KEYS[2], "Next", None).clicked() {
                pick = Some((at + 1) % rows.len());
            }
            let p = crate::dialogshell::secondary_button(ui, "Previous", rows.len() > 1);
            if crate::tips::on(p, TIP_KEYS[1], "Previous", None).clicked() {
                pick = Some((at + rows.len() - 1) % rows.len());
            }
        });
    });
    if let Some(i) = pick {
        shell.msgs.sketch_at = i;
        go_to(shell, &rows[i]);
    } else {
        shell.msgs.sketch_at = at;
    }
    if close || shown.closed {
        shell.msgs.sketch_list = None;
    }
}
