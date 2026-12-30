#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The binding rule of the tooltips, tested as a whole: every button, tool and drop-down entry of
//! the ribbon (every tab the shell has, in every kind of document, in a window wide enough to show
//! every strip, and again in a narrow window through the "More buttons" menu), the quick-access
//! bar and the status bar buttons have a short tip and a long one, and a real press of the middle
//! mouse button on the control shows the long one. Greyed-out buttons are included.
//!
//! The headings of the ribbon tabs and the sectors of the radial quick menu (painted, not widgets)
//! are walked too: the menu is put up by hand with the right button held, and every sector of
//! every set (part, assembly and Print tab in the 3D view, the open sketch) and the circle in the
//! middle get a real middle press.
//!
//! The tab list comes from the code (`ribbon::tabs_now`, the Print tab), and so does the list of
//! buttons each tab must show (`ribbon::edition_groups`); what the walker sees in the window is
//! checked against it. Every offender is collected, with tab and label, and reported in one
//! failure message.

use std::collections::{BTreeMap, HashSet};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::quickmenu;
use sf_gui::ribbon;
use sf_gui::shell::Shell;
use sf_gui::tips::TIPS;

const ROLES: [Role; 5] = [
    Role::Button,
    Role::ComboBox,
    Role::CheckBox,
    Role::TextInput,
    Role::RadioButton,
];

/// The most a long tip may be.
const LONG_MAX: usize = 330;

/// A control of the window: its name, where it is, and whether it is grey.
#[derive(Clone, Debug)]
struct Ctl {
    label: String,
    at: egui::Pos2,
    rect: egui::Rect,
    grey: bool,
}

fn window(kind: Kind, sketching: bool, width: f32, height: f32) -> Harness<'static, App> {
    let d = Doc::new("Doc1.sforge", kind, vec![], vec![]);
    let mut shell = Shell::new(vec![d]);
    shell.show_print = kind != Kind::Assembly;
    if sketching {
        shell.sketch = Some(sf_gui::sketchui::SketchEdit::new(0, 1));
    }
    let mut h = Harness::builder()
        .with_size(egui::vec2(width, height))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    // a tip shows at once in a test: nobody is waiting for it
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(5);
    h
}

/// The tabs of this window, from the code: those of the kind of document, the Sketch tab while a
/// sketch is open, and the Print tab when it is switched on (as the window builds its list).
fn tabs(kind: Kind, sketching: bool) -> Vec<&'static str> {
    let mut tabs = ribbon::tabs_now(kind == Kind::Assembly, sketching);
    if kind != Kind::Assembly {
        tabs.push(sf_gui::printui::TAB);
    }
    tabs
}

/// Every control now in the window, in reading order.
fn controls(h: &Harness<'static, App>) -> Vec<Ctl> {
    let mut out: Vec<Ctl> = Vec::new();
    for role in ROLES {
        for n in h.query_all_by_role(role) {
            let Some(label) = n.accesskit_node().label() else {
                continue;
            };
            let rect = n.rect();
            if rect.width() < 1.0 || rect.max.y < 0.0 || rect.min.y > 4000.0 {
                continue;
            }
            out.push(Ctl {
                label,
                at: rect.center(),
                rect,
                grey: n.accesskit_node().is_disabled(),
            });
        }
    }
    out.sort_by(|a, b| {
        (a.rect.min.y, a.rect.min.x)
            .partial_cmp(&(b.rect.min.y, b.rect.min.x))
            .unwrap()
    });
    out.dedup_by(|a, b| a.label == b.label && a.rect == b.rect);
    out
}

fn same(a: &Ctl, b: &Ctl) -> bool {
    a.label == b.label && (a.at - b.at).length() < 2.0
}

fn flat(s: &str) -> String {
    s.replace('\n', " ")
}

/// Words that mean nobody wrote a text.
fn placeholder(text: &str) -> bool {
    let t = text.to_lowercase();
    ["todo", "tbd", "fixme", "lorem", "placeholder", "xxx", "..."]
        .iter()
        .any(|p| t.contains(p))
        || text.split_whitespace().count() < 4
}

fn norm(s: &str) -> String {
    s.trim()
        .trim_end_matches('.')
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// What is wrong with a pair of tip lines, in words.
fn tip_problems(key: &str, short: &str, long: &str) -> Vec<String> {
    let mut p = Vec::new();
    if short.trim().is_empty() {
        p.push("the short tip is empty".to_owned());
    }
    if long.trim().is_empty() {
        p.push("the long tip is empty".to_owned());
    }
    if long.chars().count() > LONG_MAX {
        p.push(format!(
            "the long tip is {} characters (at most {LONG_MAX})",
            long.chars().count()
        ));
    }
    if norm(long) == norm(short) {
        p.push("the long tip is the same as the short one".to_owned());
    }
    if norm(long) == norm(key) || placeholder(long) {
        p.push(format!("the long tip is a placeholder: {long:?}"));
    }
    p
}

/// The state of a walk: what was visited and what was wrong.
#[derive(Default)]
struct Report {
    offenders: Vec<String>,
    /// (context, tab) -> (visited, of them grey)
    count: BTreeMap<String, (usize, usize)>,
    /// Keys of tips whose lines were already checked
    checked: HashSet<String>,
}

fn neutral(h: &mut Harness<'static, App>) {
    let size = h.ctx.content_rect().size();
    h.hover_at(egui::pos2(size.x * 0.5, size.y * 0.6));
    h.run_steps(2);
}

fn middle(h: &mut Harness<'static, App>, at: egui::Pos2) {
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(2);
}

/// A press and release of the left button at a place, as a person clicks.
fn click_at(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

fn shows(h: &Harness<'static, App>, text: &str) -> bool {
    h.query_all_by_label(text).next().is_some()
}

/// A real middle press on `c`. `keys` are the tip keys the control may have (empty when the key
/// cannot be known from outside: then any long tip of the table counts).
fn visit(
    h: &mut Harness<'static, App>,
    rep: &mut Report,
    scope: &str,
    c: &Ctl,
    keys: &[String],
    reopen: Option<egui::Pos2>,
) {
    {
        let e = rep.count.entry(scope.to_owned()).or_default();
        e.0 += 1;
        e.1 += usize::from(c.grey);
    }
    let name = format!(
        "[{scope}] {:?}{}",
        c.label,
        if c.grey { " (grey)" } else { "" }
    );
    let cands: Vec<(&str, &str, &str)> = if keys.is_empty() {
        TIPS.to_vec()
    } else {
        TIPS.iter()
            .filter(|t| keys.iter().any(|k| k == t.0))
            .copied()
            .collect()
    };
    if cands.is_empty() {
        rep.offenders
            .push(format!("{name}: no tip in the table for {keys:?}"));
        return;
    }
    for (k, s, l) in &cands {
        if keys.is_empty() || !rep.checked.insert((*k).to_owned()) {
            continue;
        }
        for p in tip_problems(k, s, l) {
            rep.offenders.push(format!("{name}: tip {k:?}: {p}"));
        }
    }
    neutral(h);
    // (a menu may have closed when the pointer left it)
    if let Some(opener) = reopen
        && !controls(h).iter().any(|x| same(x, c))
    {
        click_at(h, opener);
    }
    h.hover_at(c.at);
    h.run_steps(3);
    let before: HashSet<&str> = cands
        .iter()
        .filter(|t| shows(h, t.2))
        .map(|t| t.2)
        .collect();
    middle(h, c.at);
    h.run_steps(2);
    let now: Vec<&(&str, &str, &str)> = cands
        .iter()
        .filter(|t| shows(h, t.2) && !before.contains(t.2))
        .collect();
    if now.is_empty() {
        rep.offenders.push(if before.is_empty() {
            format!("{name}: the middle button shows no long tip (keys {keys:?})")
        } else {
            format!("{name}: the long tip was there before the middle press (same as the short?)")
        });
    } else if keys.is_empty() {
        for (k, s, l) in now {
            if rep.checked.insert((*k).to_owned()) {
                for p in tip_problems(k, s, l) {
                    rep.offenders.push(format!("{name}: tip {k:?}: {p}"));
                }
            }
        }
    }
    // put the long tip away: the pointer leaves
    neutral(h);
}

/// The keys a control of a tab may have.
fn keys_of(tab: &str, label: &str) -> Vec<String> {
    let l = flat(label);
    let mut keys: Vec<String> = Vec::new();
    for g in ribbon::groups(tab) {
        for it in g.items {
            if flat(it.label) == l {
                keys.push(it.key.to_owned());
            }
        }
    }
    if let Some(base) = l.strip_suffix(" menu") {
        for tabname in [
            "File", "3D Model", "Assembly", "Inspect", "Manage", "View", "Sketch", "Sculpt",
            "Surface", "Design", "Print", "Look",
        ] {
            for g in ribbon::groups(tabname) {
                for it in g.items {
                    // (by the item: the Sketch tab's Dimension has an arrow, a drawing's has not)
                    if it.label == base && !ribbon::drops(&it).is_empty() {
                        keys.push(ribbon::drop_key(base).to_owned());
                    }
                }
            }
        }
    }
    // the entries under the arrows of this tab only: Radius under the Sketch tab's Dimension is
    // not the Radius button of a drawing in the Manage tab
    for tabname in ["3D Model", "Sketch", "Manage", "Design", "Inspect"] {
        if tabname != tab {
            continue;
        }
        for g in ribbon::groups(tabname) {
            for it in g.items {
                for (e, _) in ribbon::drops(&it) {
                    if *e == l {
                        keys.push(ribbon::drop_entry_key(e).to_owned());
                    }
                }
            }
        }
    }
    keys.sort();
    keys.dedup();
    keys
}

/// Whether a control is one of the quick-access bar (the top row of the ribbon panel).
fn in_quick_bar(h: &Harness<'static, App>, c: &Ctl) -> bool {
    c.rect.center().y < h.state().shell.ribbon_rect.top() + 34.0
}

fn in_status_bar(h: &Harness<'static, App>, c: &Ctl) -> bool {
    c.rect.center().y > h.ctx.content_rect().height() - 40.0
}

fn in_ribbon(h: &Harness<'static, App>, c: &Ctl) -> bool {
    c.rect.center().y <= h.state().shell.ribbon_rect.bottom()
        && !in_quick_bar(h, c)
        && !is_tab(h, c)
}

/// A tab of the strip (they are buttons to the screen reader, but they are the page headings of
/// the ribbon, not tools).
fn is_tab(h: &Harness<'static, App>, c: &Ctl) -> bool {
    let top = h.state().shell.ribbon_rect.top();
    [
        "File", "3D Model", "Assembly", "Inspect", "Manage", "View", "Sculpt", "Surface", "Design",
        "Sketch", "Print", "Look",
    ]
    .contains(&c.label.as_str())
        && c.rect.center().y > top + 30.0
        && c.rect.center().y < top + 70.0
        && c.rect.height() < 30.0
}

fn open_tab(h: &mut Harness<'static, App>, tabs: &[&str], tab: &str) {
    let i = tabs.iter().position(|t| *t == tab).unwrap();
    h.state_mut().shell.ribbon_tab = i;
    h.run_steps(4);
}

/// Open the pop-up of the arrow `arrow`, visit its entries, close it again.
fn walk_popup(
    h: &mut Harness<'static, App>,
    rep: &mut Report,
    scope: &str,
    tab: &str,
    opener: &Ctl,
    seen: &mut HashSet<String>,
) {
    let before = controls(h);
    click_at(h, opener.at);
    let entries: Vec<Ctl> = controls(h)
        .into_iter()
        .filter(|c| !before.iter().any(|b| same(b, c)))
        .collect();
    if entries.is_empty() {
        rep.offenders.push(format!(
            "[{scope}] {:?}: its menu did not open",
            opener.label
        ));
        return;
    }
    for e in &entries {
        // (the menu must still be open: a press of the middle button is not a click)
        if !controls(h).iter().any(|c| same(c, e)) {
            click_at(h, opener.at);
        }
        if !controls(h).iter().any(|c| same(c, e)) {
            rep.offenders.push(format!(
                "[{scope}] {:?}: could not be reached in the menu of {:?}",
                e.label, opener.label
            ));
            continue;
        }
        let mut keys = keys_of(tab, &e.label);
        if keys.is_empty() {
            keys.push(e.label.clone());
        }
        seen.insert(flat(&e.label));
        visit(h, rep, scope, e, &keys, Some(opener.at));
    }
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    if controls(h)
        .iter()
        .any(|c| entries.iter().any(|e| same(c, e)))
    {
        // a click on nothing in particular closes it
        let size = h.ctx.content_rect().size();
        click_at(h, egui::pos2(size.x * 0.5, size.y * 0.6));
    }
}

/// What a tab must show (every label of its groups and the entries under the arrows).
fn expected_labels(tab: &str) -> Vec<String> {
    let mut out = Vec::new();
    for g in ribbon::edition_groups(tab, ribbon::Edition::Full) {
        for it in g.items {
            out.push(flat(it.label));
            for (e, _) in ribbon::drops(&it) {
                out.push(flat(e));
            }
            if !ribbon::drops(&it).is_empty() {
                out.push(format!("{} menu", it.label));
            }
        }
    }
    out
}

fn walk_context(rep: &mut Report, ctx_name: &str, kind: Kind, sketching: bool) {
    let mut h = window(kind, sketching, 3600.0, 1400.0);
    let tabs = tabs(kind, sketching);
    // the headings of the tabs (a middle press does not switch the tab)
    for tab in &tabs {
        let scope = format!("{ctx_name} / tab headings");
        match controls(&h)
            .into_iter()
            .find(|c| c.label == *tab && is_tab(&h, c))
        {
            Some(c) => visit(&mut h, rep, &scope, &c, &[format!("tab:{tab}")], None),
            None => rep
                .offenders
                .push(format!("[{scope}] {tab:?}: the heading was not found")),
        }
    }
    for tab in &tabs {
        // (the walk of a part visits every tab; the sketch only the Sketch tab, whose buttons
        // are not there otherwise)
        if sketching && *tab != "Sketch" {
            continue;
        }
        open_tab(&mut h, &tabs, tab);
        let scope = format!("{ctx_name} / {tab}");
        let all = controls(&h);
        let mut seen: HashSet<String> = HashSet::new();
        if all.iter().any(|c| c.label == "More buttons") {
            rep.offenders.push(format!(
                "[{scope}] the window is not wide enough: the menu More buttons is there"
            ));
        }
        let strip: Vec<Ctl> = all.iter().filter(|c| in_ribbon(&h, c)).cloned().collect();
        for c in &strip {
            if !controls(&h).iter().any(|x| same(x, c)) {
                rep.offenders
                    .push(format!("[{scope}] {:?}: vanished while walking", c.label));
                continue;
            }
            let mut keys = keys_of(tab, &c.label);
            if keys.is_empty() {
                keys.push(c.label.clone());
            }
            seen.insert(flat(&c.label));
            visit(&mut h, rep, &scope, c, &keys, None);
        }
        // the arrows: open each one and walk its entries
        for c in strip.iter().filter(|c| c.label.ends_with(" menu")) {
            walk_popup(&mut h, rep, &scope, tab, c, &mut seen);
        }
        for want in expected_labels(tab) {
            if !seen.contains(&want) {
                rep.offenders.push(format!(
                    "[{scope}] {want:?}: in the code but not reached by the walker"
                ));
            }
        }
    }
}

fn walk_quick_and_status(rep: &mut Report) {
    let mut h = window(Kind::Part, false, 3600.0, 1400.0);
    let tabs = tabs(Kind::Part, false);
    open_tab(&mut h, &tabs, "3D Model");
    let all = controls(&h);
    let quick: Vec<Ctl> = all
        .iter()
        .filter(|c| in_quick_bar(&h, c))
        .cloned()
        .collect();
    let status: Vec<Ctl> = all
        .iter()
        .filter(|c| in_status_bar(&h, c))
        .cloned()
        .collect();
    for c in &quick {
        let known = matches!(
            c.label.as_str(),
            "New"
                | "Open"
                | "Save"
                | "Undo"
                | "Redo"
                | "Fit"
                | "Iso"
                | "Orthographic"
                | "Grid"
                | "Measure"
                | "Selection filter"
                | "Material"
                | "Appearance"
        );
        let keys: Vec<String> = match c.label.as_str() {
            "Selection filter" => vec!["view:Selection filter".to_owned()],
            _ if known => vec![c.label.clone()],
            // the boxes that show the material and the colour in words
            _ => vec![],
        };
        visit(&mut h, rep, "quick-access bar", c, &keys, None);
    }
    for c in &status {
        visit(
            &mut h,
            rep,
            "status bar",
            c,
            std::slice::from_ref(&c.label),
            None,
        );
    }
    for want in [
        "New",
        "Open",
        "Save",
        "Undo",
        "Redo",
        "Fit",
        "Iso",
        "Orthographic",
        "Grid",
        "Measure",
        "Selection filter",
        "Material",
        "Appearance",
        "Bigger interface",
        "Smaller interface",
        "What is this?",
    ] {
        if !all.iter().any(|c| c.label == want) {
            rep.offenders.push(format!(
                "[quick-access bar] {want:?}: not found by the walker"
            ));
        }
    }
}

/// The narrow window: whatever does not fit is in the menu "More buttons"; its entries get the
/// same press.
fn walk_more_menus(rep: &mut Report) {
    for (name, kind) in [("Part", Kind::Part), ("Assembly", Kind::Assembly)] {
        let mut h = window(kind, false, 760.0, 1400.0);
        let tabs = tabs(kind, false);
        for tab in &tabs {
            open_tab(&mut h, &tabs, tab);
            let scope = format!("{name} narrow / {tab} / More buttons");
            let all = controls(&h);
            let Some(more) = all.iter().find(|c| c.label == "More buttons").cloned() else {
                continue;
            };
            visit(
                &mut h,
                rep,
                &scope,
                &more,
                &["More buttons".to_owned()],
                None,
            );
            let before = controls(&h);
            click_at(&mut h, more.at);
            let entries: Vec<Ctl> = controls(&h)
                .into_iter()
                .filter(|c| !before.iter().any(|b| same(b, c)))
                .collect();
            if entries.is_empty() {
                rep.offenders
                    .push(format!("[{scope}] the menu did not open"));
                continue;
            }
            // every hidden button of the tab is in the menu
            let labels: HashSet<String> = entries.iter().map(|e| flat(&e.label)).collect();
            let strip: HashSet<String> = before.iter().map(|e| flat(&e.label)).collect();
            for g in ribbon::edition_groups(tab, ribbon::Edition::Full) {
                for it in g.items {
                    let l = flat(it.label);
                    if !labels.contains(&l) && !strip.contains(&l) {
                        rep.offenders.push(format!(
                            "[{scope}] {l:?} is neither in the strip nor in the menu"
                        ));
                    }
                }
            }
            for e in &entries {
                if !controls(&h).iter().any(|c| same(c, e)) {
                    click_at(&mut h, more.at);
                }
                if !controls(&h).iter().any(|c| same(c, e)) {
                    rep.offenders
                        .push(format!("[{scope}] {:?}: could not be reached", e.label));
                    continue;
                }
                let mut keys = keys_of(tab, &e.label);
                if keys.is_empty() {
                    keys.push(e.label.clone());
                }
                visit(&mut h, rep, &scope, e, &keys, Some(more.at));
            }
            h.key_press(egui::Key::Escape);
            h.run_steps(3);
            if controls(&h)
                .iter()
                .any(|c| entries.iter().any(|e| same(c, e)))
            {
                let size = h.ctx.content_rect().size();
                click_at(&mut h, egui::pos2(size.x * 0.5, size.y * 0.6));
            }
        }
    }
}

/// Put the radial menu of `set` up with the right button held (pressed at a place with nothing to
/// click), as a person holds it, and give every sector and the middle a real middle press.
fn walk_radial_set(
    h: &mut Harness<'static, App>,
    rep: &mut Report,
    scope: &str,
    set: quickmenu::Context,
    sketch_scope: bool,
) {
    let size = h.ctx.content_rect().size();
    let press = egui::pos2(size.x * 0.5, size.y * 0.6);
    // the right button goes down over the empty end of the ribbon's title row
    let held = egui::pos2(size.x - 6.0, 4.0);
    h.hover_at(held);
    h.step();
    h.event(egui::Event::PointerButton {
        pos: held,
        button: egui::PointerButton::Secondary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    // (the menu is put up once the button is down: a menu without a button held is put away)
    let now = h.ctx.input(|i| i.time);
    h.state_mut().shell.quick = Some(quickmenu::Quick {
        scope: if sketch_scope {
            quickmenu::Scope::Sketch
        } else {
            quickmenu::Scope::View3d(0)
        },
        ctx: set,
        press,
        t0: now - 1.0,
        shown: true,
        cancelled: false,
        hot: None,
    });
    h.hover_at(press);
    h.run_steps(3);
    let scope = format!("{scope} / radial {}", set.name());
    let want: Vec<&'static str> = quickmenu::row(set)
        .iter()
        .flatten()
        .map(|s| s.label)
        .collect();
    let mut found = 0;
    for label in &want {
        let name = format!("Quick menu sector {label}");
        let Some(c) = controls(h).into_iter().find(|c| c.label == name) else {
            rep.offenders.push(format!(
                "[{scope}] {label:?}: the sector is not in the window"
            ));
            continue;
        };
        found += 1;
        let c = Ctl {
            label: (*label).to_owned(),
            ..c
        };
        visit(h, rep, &scope, &c, &[quickmenu::tip_key(set, label)], None);
    }
    if found > 0 {
        let centre = Ctl {
            label: "centre".to_owned(),
            at: press,
            rect: egui::Rect::from_center_size(press, egui::vec2(20.0, 20.0)),
            grey: false,
        };
        visit(
            h,
            rep,
            &scope,
            &centre,
            &[quickmenu::CENTRE_TIP.to_owned()],
            None,
        );
    }
    // let go without anything running, then put away whatever a right click opened
    h.state_mut().shell.quick = None;
    h.event(egui::Event::PointerButton {
        pos: held,
        button: egui::PointerButton::Secondary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(3);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
}

fn walk_radial(rep: &mut Report) {
    use quickmenu::Context;
    let flat_sets = [Context::Face, Context::Edge, Context::Body, Context::Empty];
    for (name, kind, tab) in [
        ("Part", Kind::Part, "3D Model"),
        ("Assembly", Kind::Assembly, "Assembly"),
        ("Print tab", Kind::Part, "Print"),
    ] {
        let mut h = window(kind, false, 3600.0, 1400.0);
        let t = tabs(kind, false);
        open_tab(&mut h, &t, tab);
        for set in flat_sets {
            walk_radial_set(&mut h, rep, name, set, false);
        }
    }
    let mut h = window(Kind::Part, true, 3600.0, 1400.0);
    for set in [Context::Sketch, Context::SketchEntity] {
        walk_radial_set(&mut h, rep, "Open sketch", set, true);
    }
}

#[test]
fn the_middle_button_shows_a_long_tip_on_every_button_of_the_ribbon() {
    let mut rep = Report::default();
    walk_context(&mut rep, "Part", Kind::Part, false);
    walk_context(&mut rep, "Assembly", Kind::Assembly, false);
    walk_context(&mut rep, "Part with a sketch open", Kind::Part, true);
    walk_quick_and_status(&mut rep);
    walk_more_menus(&mut rep);
    walk_radial(&mut rep);
    let mut total = 0;
    for (scope, (n, grey)) in &rep.count {
        println!("visited {n:4} ({grey:3} grey)  {scope}");
        total += n;
    }
    println!("visited {total} controls in all");
    rep.offenders.sort();
    rep.offenders.dedup();
    assert!(
        rep.offenders.is_empty(),
        "{} offenders:\n{}",
        rep.offenders.len(),
        rep.offenders.join("\n")
    );
    assert!(total > 300, "the walker saw only {total} controls");
}

/// The floating layout (phase 7) has controls of its own: the tabs as a segmented control and the
/// tools in the top bar, the command search and its results, a card's fold button and the pill of
/// a folded card, and the Layout choice in Settings. Each gets a real middle press.
#[test]
fn the_middle_button_shows_a_long_tip_on_the_controls_of_the_floating_layout() {
    use sf_gui::floating;
    use sf_gui::shell::Tab;
    let mut rep = Report::default();
    let d = Doc::new("Doc1.sforge", Kind::Part, vec![], vec![]);
    let mut shell = Shell::new(vec![d]);
    shell.layout = sf_gui::theme::Layout::Floating;
    shell.show_print = true;
    let mut h = Harness::builder()
        .with_size(egui::vec2(3600.0, 1400.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(6);
    let top = h.state().shell.ribbon_rect.top();
    let bar = |c: &Ctl| c.rect.center().y < top + sf_gui::topbar::ROW + 4.0;
    let scope = "floating top bar";
    for tab in tabs(Kind::Part, false) {
        match controls(&h).into_iter().find(|c| c.label == tab && bar(c)) {
            Some(c) => visit(&mut h, &mut rep, scope, &c, &[format!("tab:{tab}")], None),
            None => rep
                .offenders
                .push(format!("[{scope}] the tab {tab:?} was not found")),
        }
    }
    let wanted: Vec<(String, String)> = [
        ("New", "New"),
        ("Open", "Open"),
        ("Save", "Save"),
        ("Undo", "Undo"),
        ("Redo", "Redo"),
        ("Fit", "Fit"),
        ("Iso", "Iso"),
        ("Orthographic", "Orthographic"),
        ("Grid", "Grid"),
        ("Measure", "Measure"),
        ("Material", "Material"),
        ("Appearance", "Appearance"),
        ("Selection filter", "view:Selection filter"),
        (sf_gui::cmdsearch::FIELD, "topbar:Search commands"),
    ]
    .iter()
    .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
    .chain([(
        floating::collapse_label(Tab::Model),
        "floating:Collapse card".to_owned(),
    )])
    .collect();
    for (label, key) in &wanted {
        // (the first in reading order: the top bar is above the ribbon's groups)
        let found = controls(&h).into_iter().find(|c| c.label == *label);
        match found {
            Some(c) => visit(&mut h, &mut rep, scope, &c, std::slice::from_ref(key), None),
            None => rep
                .offenders
                .push(format!("[{scope}] {label:?} was not found")),
        }
    }
    // the pill of the folded Model card
    let fold = controls(&h)
        .into_iter()
        .find(|c| c.label == floating::collapse_label(Tab::Model))
        .unwrap();
    h.hover_at(fold.at);
    h.step();
    h.drag_at(fold.at);
    h.step();
    h.drop_at(fold.at);
    h.run_steps(4);
    match controls(&h)
        .into_iter()
        .find(|c| c.label == floating::open_label(Tab::Model))
    {
        Some(c) => visit(
            &mut h,
            &mut rep,
            "floating pills",
            &c,
            &["floating:Open card".to_owned()],
            None,
        ),
        None => rep
            .offenders
            .push("the Model card's pill was not found".into()),
    }
    // a result of the command search
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
    h.run_steps(3);
    h.event(egui::Event::Text("fit".into()));
    h.run_steps(4);
    match controls(&h)
        .into_iter()
        .find(|c| c.label == sf_gui::cmdsearch::row_label("Fit"))
    {
        Some(c) => visit(
            &mut h,
            &mut rep,
            "command search",
            &c,
            &["topbar:Search result".to_owned()],
            None,
        ),
        None => rep.offenders.push("the search found no Fit row".into()),
    }
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    // the Layout choice in Settings
    h.state_mut().shell.settings_open = true;
    h.run_steps(5);
    for label in ["Classic layout setting", "Floating layout setting"] {
        match controls(&h).into_iter().find(|c| c.label == label) {
            Some(c) => visit(
                &mut h,
                &mut rep,
                "settings",
                &c,
                &["settings:Layout".to_owned()],
                None,
            ),
            None => rep.offenders.push(format!("{label:?} was not found")),
        }
    }
    // the Tools choice in Settings
    for label in ["Everyday tools only", "All the tools"] {
        match controls(&h).into_iter().find(|c| c.label == label) {
            Some(c) => visit(
                &mut h,
                &mut rep,
                "settings",
                &c,
                &["settings:Tools".to_owned()],
                None,
            ),
            None => rep.offenders.push(format!("{label:?} was not found")),
        }
    }
    let total: usize = rep.count.values().map(|(n, _)| n).sum();
    rep.offenders.sort();
    rep.offenders.dedup();
    assert!(
        rep.offenders.is_empty(),
        "{} offenders:\n{}",
        rep.offenders.len(),
        rep.offenders.join("\n")
    );
    assert!(total >= 25, "the walker saw only {total} controls");
}

mod p2_dialogs;

/// The dialogs that moved onto the dialog shell (P2 design gaps): New, Replace the file?, Close
/// without saving?, This file has rules, Save changes? (quitting), Recover documents, Part Family,
/// the Multi-value and Document properties windows, Drive, an assembly operation (Pattern), the
/// Bill of materials and Interference, on a real session with an assembly. Every button inside
/// each (its crosses and footer included) gets a real middle press, and a long tip of the table
/// must come up. A new button with no tip fails here with the dialog and its name.
#[test]
fn the_middle_button_shows_a_long_tip_on_every_button_of_the_shell_dialogs() {
    let mut rep = Report::default();
    let mut h = p2_dialogs::assembly_window(sf_gui::theme::Look::Frost, true);
    let mut seen = 0;
    for d in p2_dialogs::dialogs() {
        let rect = p2_dialogs::open(&mut h, &d);
        // the buttons inside the dialog's own window (not what it lies over), by the window's
        // node among each button's ancestors
        let mut buttons: Vec<Ctl> = Vec::new();
        for n in h.query_all_by_role(Role::Button) {
            let node = n.accesskit_node();
            let Some(label) = node.label() else {
                continue;
            };
            let mut up = node.parent();
            let mut inside = false;
            while let Some(p) = up {
                if p.label().as_deref() == Some(d.name) {
                    inside = true;
                    break;
                }
                up = p.parent();
            }
            let r = n.rect();
            if inside && r.width() >= 1.0 && rect.contains(r.center()) {
                buttons.push(Ctl {
                    label,
                    at: r.center(),
                    rect: r,
                    grey: node.is_disabled(),
                });
            }
        }
        assert!(
            !buttons.is_empty(),
            "the {} window has no buttons the walker can see",
            d.name
        );
        for c in &buttons {
            visit(&mut h, &mut rep, d.name, c, &[], None);
            seen += 1;
        }
        p2_dialogs::close(&mut h, &d);
    }
    for (scope, (n, grey)) in &rep.count {
        println!("visited {n:4} ({grey:3} grey)  {scope}");
    }
    rep.offenders.sort();
    rep.offenders.dedup();
    assert!(
        rep.offenders.is_empty(),
        "{} offenders:\n{}",
        rep.offenders.len(),
        rep.offenders.join("\n")
    );
    assert!(seen > 30, "the walker saw only {seen} buttons");
}
