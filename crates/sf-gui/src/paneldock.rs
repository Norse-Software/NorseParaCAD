//! The classic layout's panels as the person arranged them (dragged by their tabs to a side or
//! the bottom, stacked as tabs, pulled out as windows), kept in the settings file and put back at
//! the next start.

use eframe::egui::{self, pos2, vec2};
use egui_dock::{DockState, Node, NodeIndex, Split, Tree};
use serde_json::{Value, json};

use crate::shell::Tab;

const TABS: [(Tab, &str); 4] = [
    (Tab::Model, "Model"),
    (Tab::Properties, "Properties"),
    (Tab::Agent, "Agent"),
    (Tab::View, "View"),
];

fn name(t: Tab) -> &'static str {
    TABS.iter().find(|x| x.0 == t).map_or("View", |x| x.1)
}

fn tab(name: &str) -> Option<Tab> {
    TABS.iter().find(|x| x.1 == name).map(|x| x.0)
}

fn names(tabs: &[Tab]) -> Value {
    json!(tabs.iter().map(|t| name(*t)).collect::<Vec<_>>())
}

fn node(tree: &Tree<Tab>, at: NodeIndex) -> Value {
    if at.0 >= tree.len() {
        return Value::Null;
    }
    match &tree[at] {
        Node::Empty => Value::Null,
        Node::Leaf(l) => json!({"tabs": names(&l.tabs), "active": l.active.0}),
        n @ (Node::Horizontal(s) | Node::Vertical(s)) => json!({
            "split": if matches!(n, Node::Horizontal(_)) { "beside" } else { "above" },
            "fraction": (f64::from(s.fraction) * 1000.0).round() / 1000.0,
            "first": node(tree, at.left()),
            "second": node(tree, at.right()),
        }),
    }
}

/// The arrangement as the settings file keeps it. Windows pulled out of the dock are kept with
/// the place they are at.
pub fn to_json(ctx: &egui::Context, dock: &DockState<Tab>) -> Value {
    let windows: Vec<Value> = crate::floating::windows(dock)
        .into_iter()
        .map(|(s, tabs)| {
            let rect = ctx
                .memory(|m| m.area_rect(crate::floating::window_id(s)))
                .map(|r| [r.min.x, r.min.y, r.width(), r.height()].map(f32::round));
            json!({"tabs": names(&tabs), "rect": rect})
        })
        .collect();
    json!({"main": node(dock.main_surface(), NodeIndex::root()), "windows": windows})
}

/// An arrangement without its sizes and places: which panels stand how.
pub fn shape(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .filter(|(k, _)| *k != "fraction" && *k != "rect")
                .map(|(k, v)| (k.clone(), shape(v)))
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(shape).collect()),
        other => other.clone(),
    }
}

fn leaf_tabs(v: &Value) -> Vec<Tab> {
    v["tabs"]
        .as_array()
        .map(|a| a.iter().filter_map(|x| tab(x.as_str()?)).collect())
        .unwrap_or_default()
}

/// The tabs of the first leaf under a description: what a new side starts with.
fn first_leaf(v: &Value) -> Vec<Tab> {
    if v.get("split").is_some() {
        first_leaf(&v["first"])
    } else {
        leaf_tabs(v)
    }
}

fn grow(tree: &mut Tree<Tab>, at: NodeIndex, v: &Value, depth: u8) -> Option<()> {
    let Some(split) = v.get("split").and_then(Value::as_str) else {
        let active = v["active"].as_u64().unwrap_or(0) as usize;
        if let Node::Leaf(l) = &mut tree[at]
            && active < l.tabs.len()
        {
            let _ = l.set_active_tab(active);
        }
        return Some(());
    };
    let second = first_leaf(&v["second"]);
    if second.is_empty() || depth > 8 {
        return None;
    }
    let side = if split == "beside" {
        Split::Right
    } else {
        Split::Below
    };
    let fraction = (v["fraction"].as_f64().unwrap_or(0.5) as f32).clamp(0.05, 0.95);
    let [first, other] = tree.split(at, side, fraction, Node::leaf_with(second));
    grow(tree, first, &v["first"], depth + 1)?;
    grow(tree, other, &v["second"], depth + 1)
}

/// The dock of a saved arrangement. `None` when it says nothing usable (the default is then
/// used): every panel at most once, and the 3D view among them.
pub fn from_json(v: &Value) -> Option<DockState<Tab>> {
    let start = first_leaf(v.get("main")?);
    if start.is_empty() {
        return None;
    }
    let mut dock = DockState::new(start);
    grow(dock.main_surface_mut(), NodeIndex::root(), &v["main"], 0)?;
    for w in v["windows"].as_array().into_iter().flatten() {
        let tabs = leaf_tabs(w);
        if tabs.is_empty() {
            continue;
        }
        let s = dock.add_window(tabs);
        let n: Vec<f32> = w["rect"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_f64().map(|x| x as f32))
            .collect();
        if n.len() == 4
            && let Some(state) = dock.get_window_state_mut(s)
        {
            state
                .set_position(pos2(n[0], n[1]))
                .set_size(vec2(n[2].max(120.0), n[3].max(80.0)));
        }
    }
    let all: Vec<Tab> = dock.iter_all_tabs().map(|(_, t)| *t).collect();
    let once = TABS
        .iter()
        .all(|(t, _)| all.iter().filter(|x| *x == t).count() <= 1);
    (once && all.contains(&Tab::View)).then_some(dock)
}

/// The size a panel pulled out of the dock gets at most: not as wide or tall as it was docked.
pub const PULLED_OUT: egui::Vec2 = egui::vec2(320.0, 420.0);

/// Keeps the windows pulled out of the dock inside `middle` (above the status bar). One that is
/// new since `seen` was last filled takes [`PULLED_OUT`] at most.
pub fn tidy_windows(
    ctx: &egui::Context,
    dock: &mut DockState<Tab>,
    middle: egui::Rect,
    seen: &mut Option<Vec<egui_dock::SurfaceIndex>>,
) {
    if ctx.input(|i| i.pointer.any_down()) || !middle.is_positive() {
        return;
    }
    let mut now = Vec::new();
    for (s, _) in crate::floating::windows(dock) {
        let Some(r) = ctx.memory(|m| m.area_rect(crate::floating::window_id(s))) else {
            continue;
        };
        now.push(s);
        let new = seen.as_ref().is_some_and(|v| !v.contains(&s));
        let size = if new {
            r.size().min(PULLED_OUT)
        } else {
            r.size()
        }
        .min(middle.size());
        let mut at = r.min.min(middle.max - size).max(middle.min);
        if new {
            at = clear_of(ctx, dock, s, at, size, middle);
        }
        if ((size - r.size()).length() > 1.0 || (at - r.min).length() > 1.0)
            && let Some(w) = dock.get_window_state_mut(s)
        {
            w.set_position(at).set_size(size);
            ctx.request_repaint();
        }
    }
    *seen = Some(now);
}

/// `at`, or a place near it where a window of `size` covers no other pulled-out panel.
fn clear_of(
    ctx: &egui::Context,
    dock: &DockState<Tab>,
    this: egui_dock::SurfaceIndex,
    at: egui::Pos2,
    size: egui::Vec2,
    middle: egui::Rect,
) -> egui::Pos2 {
    let others: Vec<egui::Rect> = crate::floating::windows(dock)
        .into_iter()
        .filter(|(s, _)| *s != this)
        .filter_map(|(s, _)| ctx.memory(|m| m.area_rect(crate::floating::window_id(s))))
        .collect();
    let free = |p: egui::Pos2| {
        let r = egui::Rect::from_min_size(p, size);
        middle.expand(0.5).contains_rect(r) && !others.iter().any(|o| o.intersects(r))
    };
    let gap = 8.0;
    std::iter::once(at)
        .chain(others.iter().flat_map(|o| {
            [
                pos2(o.right() + gap, at.y),
                pos2(o.left() - gap - size.x, at.y),
                pos2(at.x, o.bottom() + gap),
                pos2(at.x, o.top() - gap - size.y),
                pos2(o.right() + gap, middle.top()),
                pos2(o.left() - gap - size.x, middle.top()),
            ]
        }))
        .find(|p| free(*p))
        .unwrap_or(at)
}
