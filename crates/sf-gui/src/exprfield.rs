//! Putting the name of a parameter into a number field without typing it: the field that was
//! last typed in (a dimension, a Distance of a feature) takes the name that is clicked in the
//! Parameters table, or chosen in the field's own "fx" list. The name goes in place of what is
//! selected, or after an operator typed before the cursor; else it replaces the field.

use eframe::egui::{self, Id, WidgetInfo, WidgetType};

/// The tip key of the "fx" list beside a number field.
pub const TIP_KEY: &str = "params:Insert";

#[derive(Clone, Default)]
struct Target {
    /// The number field last typed in.
    field: Option<Id>,
    /// The pass it was last drawn in: a field that is gone takes nothing.
    seen: u64,
    /// What was selected (or where the cursor stood) while it had the focus.
    selected: Option<(usize, usize)>,
    /// A name waiting to go into the field.
    pending: Option<String>,
}

fn store() -> Id {
    Id::new("expression-field-target")
}

fn target(ctx: &egui::Context) -> Target {
    ctx.data(|d| d.get_temp(store())).unwrap_or_default()
}

fn keep(ctx: &egui::Context, t: Target) {
    ctx.data_mut(|d| d.insert_temp(store(), t));
}

/// Put `name` into the number field that was typed in last. `false`: there is none.
pub fn offer(ctx: &egui::Context, name: &str) -> bool {
    let mut t = target(ctx);
    if t.field.is_none() || t.seen + 1 < ctx.cumulative_pass_nr() {
        return false;
    }
    t.pending = Some(name.to_owned());
    keep(ctx, t);
    ctx.request_repaint();
    true
}

/// A name is waiting to go into the field `id`.
pub fn pending_for(ctx: &egui::Context, id: Id) -> bool {
    let t = target(ctx);
    t.field == Some(id) && t.pending.is_some()
}

/// `name` put into `text`: in place of the selected characters `from..to`; with nothing
/// selected, at the caret where an operator (or a bracket, or nothing) stands on both sides;
/// else in place of the whole text. Where the cursor goes after it. No operator is ever added.
fn splice(text: &mut String, from: usize, to: usize, name: &str) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let (from, to) = (from.min(chars.len()), to.min(chars.len()));
    let head: String = chars[..from].iter().collect();
    let tail: String = chars[to..].iter().collect();
    let joins = |c: Option<char>, also: char| c.is_none_or(|c| "+-*/^,".contains(c) || c == also);
    if from == to
        && !(joins(head.trim_end().chars().last(), '(')
            && joins(tail.trim_start().chars().next(), ')'))
    {
        *text = name.to_owned();
        return name.chars().count();
    }
    *text = format!("{head}{name}{tail}");
    from + name.chars().count()
}

/// Call after a number field is drawn, with its response and its text. `true`: the text was
/// changed here.
pub fn track(ui: &egui::Ui, r: &egui::Response, text: &mut String) -> bool {
    let ctx = ui.ctx();
    let mut t = target(ctx);
    if r.has_focus() || r.gained_focus() {
        if t.field != Some(r.id) {
            t.selected = None;
        }
        t.field = Some(r.id);
    }
    if t.field != Some(r.id) {
        return false;
    }
    t.seen = ctx.cumulative_pass_nr();
    let mut st = egui::text_edit::TextEditState::load(ctx, r.id).unwrap_or_default();
    let name = t.pending.take();
    if r.has_focus()
        && name.is_none()
        && let Some(c) = st.cursor.char_range()
    {
        let (a, b) = (c.primary.index.0, c.secondary.index.0);
        t.selected = Some((a.min(b), a.max(b)));
    }
    let selected = t.selected;
    keep(ctx, t);
    let Some(name) = name else {
        return false;
    };
    let all = text.chars().count();
    let (from, to) = selected.unwrap_or((all, all));
    let at = splice(text, from, to, &name);
    st.cursor.set_char_range(Some(egui::text::CCursorRange::one(
        egui::text::CCursor::new(at),
    )));
    st.store(ctx, r.id);
    r.request_focus();
    ctx.request_repaint();
    true
}

/// The "fx" button beside a number field: the parameters to choose from. Not drawn for a
/// document with none.
pub fn list(ui: &mut egui::Ui, field: &egui::Response, label: &str, names: &[(String, String)]) {
    if names.is_empty() {
        return;
    }
    let b = ui.button("fx");
    let name = format!("Parameters for {label}");
    b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name.clone()));
    let b = crate::tips::on(b, TIP_KEY, "Insert a parameter", None);
    let id = field.id;
    egui::Popup::menu(&b).show(|ui| {
        for (n, value) in names {
            let r = ui.button(format!("{n}  ({value})"));
            r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("Insert {n}")));
            let r = crate::tips::on(r, TIP_KEY, "Insert a parameter", None);
            if r.clicked() {
                let mut t = target(ui.ctx());
                t.field = Some(id);
                t.seen = ui.ctx().cumulative_pass_nr();
                t.pending = Some(n.clone());
                keep(ui.ctx(), t);
                ui.ctx().request_repaint();
                ui.close();
            }
        }
    });
}

/// The word being typed just before the caret (letters, digits and `_`, not starting with a
/// digit) and the parameter names that begin with it (not the exact name alone), at most six.
/// Returns where the word starts (in characters) and the names; `None` when nothing fits.
pub fn completions(
    text: &str,
    caret: usize,
    names: &[(String, String)],
) -> Option<(usize, Vec<String>)> {
    let chars: Vec<char> = text.chars().collect();
    let caret = caret.min(chars.len());
    let mut start = caret;
    while start > 0 && (chars[start - 1].is_alphanumeric() || chars[start - 1] == '_') {
        start -= 1;
    }
    if start == caret || chars[start].is_ascii_digit() {
        return None;
    }
    let word: String = chars[start..caret].iter().collect();
    let low = word.to_lowercase();
    let found: Vec<String> = names
        .iter()
        .map(|(n, _)| n)
        .filter(|n| n.to_lowercase().starts_with(&low) && **n != word)
        .take(6)
        .cloned()
        .collect();
    (!found.is_empty()).then_some((start, found))
}

/// Suggestions under a number field while a parameter name is being typed: a click puts the
/// whole name in place of the typed beginning. `true`: the text was changed here.
pub fn complete(
    ui: &mut egui::Ui,
    field: &egui::Response,
    text: &mut String,
    names: &[(String, String)],
) -> bool {
    let ctx = ui.ctx().clone();
    let key = Id::new("expression-field-suggest").with(field.id);
    let shown: Option<egui::Rect> = ctx.data(|d| d.get_temp(key));
    let over = shown.is_some_and(|r| {
        ctx.input(|i| {
            i.pointer
                .hover_pos()
                .is_some_and(|p| r.expand(3.0).contains(p))
        })
    });
    if names.is_empty() || !(field.has_focus() || over) {
        ctx.data_mut(|d| d.remove::<egui::Rect>(key));
        return false;
    }
    let mut st = egui::text_edit::TextEditState::load(&ctx, field.id).unwrap_or_default();
    let caret = st
        .cursor
        .char_range()
        .map_or_else(|| text.chars().count(), |c| c.primary.index.0);
    let Some((start, found)) = completions(text, caret, names) else {
        ctx.data_mut(|d| d.remove::<egui::Rect>(key));
        return false;
    };
    let mut picked = None;
    let area = egui::Area::new(key)
        .order(egui::Order::Foreground)
        .fixed_pos(field.rect.left_bottom() + egui::vec2(0.0, 2.0))
        .show(&ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width(field.rect.width().min(200.0));
                for n in &found {
                    let r = ui.add(egui::Button::new(n.as_str()).frame(false));
                    r.widget_info(|| {
                        WidgetInfo::labeled(WidgetType::Button, true, format!("Complete {n}"))
                    });
                    let r = crate::tips::on(r, TIP_KEY, "Insert a parameter", None);
                    if r.clicked() {
                        picked = Some(n.clone());
                    }
                }
            });
        });
    ctx.data_mut(|d| d.insert_temp(key, area.response.rect));
    let Some(name) = picked else {
        return false;
    };
    let chars: Vec<char> = text.chars().collect();
    let head: String = chars[..start].iter().collect();
    let tail: String = chars[caret.min(chars.len())..].iter().collect();
    *text = format!("{head}{name}{tail}");
    let at = start + name.chars().count();
    st.cursor.set_char_range(Some(egui::text::CCursorRange::one(
        egui::text::CCursor::new(at),
    )));
    st.store(&ctx, field.id);
    field.request_focus();
    ctx.data_mut(|d| d.remove::<egui::Rect>(key));
    ctx.request_repaint();
    true
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_word_before_the_caret_is_completed_from_the_names() {
        let n = |l: &[&str]| -> Vec<(String, String)> {
            l.iter()
                .map(|x| ((*x).to_owned(), "1".to_owned()))
                .collect()
        };
        let names = n(&["outer_radius", "outer_wall", "inner", "Outside"]);
        let c = |t: &str, k| super::completions(t, k, &names);
        assert_eq!(
            c("2*out", 5),
            Some((
                2,
                vec!["outer_radius".into(), "outer_wall".into(), "Outside".into()]
            ))
        );
        // only the word before the caret counts
        assert_eq!(c("inn + 3", 3), Some((0, vec!["inner".into()])));
        assert_eq!(c("outer_wall", 10), None, "the whole name needs no help");
        assert_eq!(c("12", 2), None, "a number is not a name");
        assert_eq!(c("2*", 2), None);
        assert_eq!(c("zzz", 3), None);
    }

    #[test]
    fn a_name_replaces_or_goes_after_an_operator_and_nothing_is_joined() {
        let put = |text: &str, from, to, name| {
            let mut t = text.to_owned();
            super::splice(&mut t, from, to, name);
            t
        };
        assert_eq!(put("30", 0, 2, "width"), "width");
        assert_eq!(put("30", 2, 2, "width"), "width");
        assert_eq!(put("width", 5, 5, "depth"), "depth");
        assert_eq!(put("width", 0, 0, "depth"), "depth");
        assert_eq!(put("2 + ", 4, 4, "r"), "2 + r");
        assert_eq!(put("width/2", 6, 6, "h"), "h");
        assert_eq!(put("width/", 6, 6, "h"), "width/h");
        assert_eq!(put("(a+b)", 1, 2, "w"), "(w+b)");
    }
}
