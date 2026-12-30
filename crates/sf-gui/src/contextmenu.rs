//! The list menus of a right click: in the 3D view on a face, an edge, a body or an assembly's
//! component (and on nothing), and in the Model tree on a body or a component. What a menu holds
//! depends on what was under the pointer; the entries for each kind of thing are ONE table,
//! `MENUS` below, like the radial quick menu's (`quickmenu.rs`).
//!
//! Nothing here is a command of its own: an entry is a ribbon button (`Shell::run_command`), or
//! one of the quick menu's own acts (`quickmenu::Act`), run by the same code and grey by the same
//! rules. The acts that are new here (isolate, suppress or remove a component, open its part, and
//! the feature that made a face) live in this file and serve both menus.
//!
//! A right click selects what is under the pointer first (unless it is selected already), so the
//! menu and the selection agree.

use eframe::egui::{self, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};
use sf_viewport::Element;

use crate::docs::{Kind, Sel};
use crate::quickmenu::{Act, Context, Opening};
use crate::shell::Shell;

/// What is done to the feature that made a face. The session is asked first which feature that
/// is (`model.face_owner`); the answer does it (`Shell::menus_answered`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    /// Open the feature's window (or the sketch).
    Edit,
    /// Suppress the feature.
    Suppress,
    /// Rename the feature in the Model tree.
    Rename,
    /// Select the feature's row in the Model tree.
    Select,
}

/// The state of the menus that lives in the window.
#[derive(Clone, Debug, Default)]
pub struct Menus {
    /// What brings up the radial menu (the setting "Open the radial menu with").
    pub opening: Opening,
    /// The ring that is up was brought up by the key (letting go of the key runs it).
    pub by_key: bool,
    /// The session was asked which feature made a face; this is to be done to it.
    pub waiting: Option<(String, Owner)>,
}

/// One entry of a list menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub label: &'static str,
    pub act: Act,
}

const fn e(label: &'static str, act: Act) -> Entry {
    Entry { label, act }
}
/// An entry with the name of a ribbon button.
const fn rb(label: &'static str) -> Entry {
    e(label, Act::Ribbon(label))
}
/// An entry whose words differ from the name of the ribbon button.
const fn rb_as(label: &'static str, button: &'static str) -> Entry {
    e(label, Act::Ribbon(button))
}

type Groups = &'static [&'static [Entry]];

/// THE table of the list menus: for each kind of thing, groups of entries (a line between two
/// groups). Under them the 3D view keeps its own entries for every case (the standard views,
/// Hide selected, Show all, Clear selection, the selection helpers); the Model tree keeps Show or
/// Hide and Select.
pub const MENUS: [(Context, Groups); 5] = [
    (
        Context::Face,
        &[
            &[
                rb_as("Sketch on face", "Start 2D Sketch"),
                rb("Extrude"),
                rb("Fillet"),
                rb("Hole"),
                rb("Shell"),
                rb("Draft"),
            ],
            &[
                e("Edit feature", Act::Owner(Owner::Edit)),
                e("Suppress feature", Act::Owner(Owner::Suppress)),
                e("Rename feature", Act::Owner(Owner::Rename)),
                e("Show feature in tree", Act::Owner(Owner::Select)),
            ],
            &[rb("Measure"), rb("Appearance"), e("Isolate", Act::Isolate)],
        ],
    ),
    (
        Context::Edge,
        &[
            &[
                rb("Fillet"),
                rb("Chamfer"),
                e("Select chain", Act::SelectChain),
            ],
            &[rb("Measure"), e("Isolate", Act::Isolate)],
        ],
    ),
    (
        Context::Body,
        &[
            &[e("Isolate", Act::Isolate), rb_as("Move", "Move Body")],
            &[
                rb("Appearance"),
                rb_as("Properties", "Properties panel"),
                rb_as("Mass properties", "Mass Properties"),
                rb("Measure"),
            ],
        ],
    ),
    (
        Context::Component,
        &[
            &[
                e("Isolate", Act::Isolate),
                rb("Ground"),
                e("Suppress", Act::ComponentSuppress),
            ],
            &[
                e("Open part", Act::OpenPart),
                rb("Mate"),
                rb("Replace"),
                rb("Measure"),
                rb_as("Properties", "Properties panel"),
            ],
            &[
                e("Hide component", Act::ComponentHide),
                e("Isolate (saved)", Act::ComponentIsolateSaved),
                e("See-through", Act::ComponentSeeThrough),
                e("Show all components", Act::ComponentShowAll),
            ],
            &[e("Remove component", Act::ComponentRemove)],
        ],
    ),
    (
        Context::Empty,
        &[&[
            rb_as("Create sketch", "Start 2D Sketch"),
            e("Repeat last", Act::Repeat),
        ]],
    ),
];

/// The groups of entries for a kind of thing (none for the sketch sets: the sketch canvas has
/// its own menu).
pub fn groups(ctx: Context) -> Groups {
    MENUS
        .iter()
        .find(|(c, _)| *c == ctx)
        .map_or(&[], |(_, g)| *g)
}

/// The key of the tip of an entry (`tips_data.rs`). The same words do the same thing in every
/// menu, so the key is the words alone.
pub fn tip_key(label: &str) -> String {
    format!("menu:{label}")
}

/// The key of the tip of the setting that says what opens the radial menu.
pub const OPENING_TIP: &str = "settings:Radial opening";

/// Every key the list menus and the setting need a tip for.
pub fn tip_keys() -> Vec<String> {
    let mut keys: Vec<String> = MENUS
        .iter()
        .flat_map(|(_, g)| g.iter().flat_map(|g| g.iter()))
        .map(|e| tip_key(e.label))
        .collect();
    keys.push(OPENING_TIP.to_owned());
    keys.sort();
    keys.dedup();
    keys
}

/// What kind of thing a pick is, in a document of this kind (`None`: nothing).
pub fn context_of(kind: Kind, assembly: bool, target: Option<Sel>) -> Context {
    match target {
        None => Context::Empty,
        Some(_) if kind == Kind::Assembly && assembly => Context::Component,
        Some((_, Some(Element::Face(_)))) => Context::Face,
        Some((_, Some(Element::Edge(_)))) => Context::Edge,
        Some((_, None)) => Context::Body,
    }
}

/// The bodies to hide so that only `keep` is seen, out of `all`.
pub fn isolated(all: &[u32], keep: &[u32]) -> std::collections::HashSet<u32> {
    all.iter().copied().filter(|b| !keep.contains(b)).collect()
}

/// The path of a component's part file: as it is when it is absolute, else next to the assembly.
pub fn part_path(file: &str, assembly: Option<&str>) -> String {
    let p = std::path::Path::new(file);
    if p.is_absolute() {
        return file.to_owned();
    }
    match assembly.and_then(|a| std::path::Path::new(a).parent()) {
        Some(dir) if !dir.as_os_str().is_empty() => dir.join(p).to_string_lossy().into_owned(),
        _ => file.to_owned(),
    }
}

impl Shell {
    // ------------------------------------------------------------------ the 3D view

    /// A right click in the 3D view: what is under the pointer (or, on nothing, what is selected)
    /// is what the menu is for; it is selected as a left click would select it.
    pub(crate) fn context_target(&mut self, i: usize) -> Option<Sel> {
        let d = self.docs.get_mut(i)?;
        match d.hovered {
            Some(h) => {
                if !d.selected_set().contains(&h) {
                    d.select(Some(h));
                }
                Some(h)
            }
            None => d.selected,
        }
    }

    /// The entries of the 3D view's list menu for what it was opened on (above the entries it
    /// has for every case).
    pub(crate) fn context_entries(&mut self, ui: &mut egui::Ui, i: usize, target: Option<Sel>) {
        let Some(d) = self.docs.get(i) else {
            return;
        };
        let ctx = context_of(d.kind, d.assembly.is_some(), target);
        let title = match (ctx, target.and_then(|(b, _)| d.body(b))) {
            (Context::Empty, _) | (_, None) => "Nothing selected".to_owned(),
            (Context::Face, Some(b)) => format!("Face of {}", b.name),
            (Context::Edge, Some(b)) => format!("Edge of {}", b.name),
            (_, Some(b)) => b.name.clone(),
        };
        ui.label(RichText::new(title).weak());
        if let Some(act) = self.menu_groups(ui, ctx) {
            self.quick_run(act);
        }
        ui.separator();
    }

    /// Draw the groups of a kind of thing; the act of the entry clicked.
    fn menu_groups(&self, ui: &mut egui::Ui, ctx: Context) -> Option<Act> {
        // the Print tab makes no geometry: its menu leaves those entries out
        let print = self.on_print_tab();
        let items: Vec<Vec<(Entry, Option<String>)>> = groups(ctx)
            .iter()
            .map(|g| {
                g.iter()
                    .filter(|en| !(print && makes_geometry(en.act)))
                    .map(|en| (*en, self.quick_state(en.act, None).err()))
                    .collect::<Vec<_>>()
            })
            .filter(|g| !g.is_empty())
            .collect();
        draw_groups(ui, ctx, &items)
    }

    // ------------------------------------------------------------------ the Model tree

    /// The entries of a body's (or a component's) row in the Model tree, under Show/Hide and
    /// Select, worked out once a frame for the document `i` (the tree draws them with
    /// [`row_menu`]). What depends on the selection is not grey: the row is selected when the
    /// entry is clicked, and checked then.
    pub(crate) fn tree_row_items(&self, i: usize) -> RowItems {
        let Some(d) = self.docs.get(i) else {
            return (Context::Empty, Vec::new());
        };
        let ctx = context_of(d.kind, d.assembly.is_some(), Some((0, None)));
        let items = groups(ctx)
            .iter()
            .map(|g| {
                g.iter()
                    .map(|en| {
                        let why = if needs_selection(en.act) {
                            None
                        } else {
                            self.quick_state(en.act, None).err()
                        };
                        (*en, why)
                    })
                    .collect()
            })
            .collect();
        (ctx, items)
    }

    /// An entry of a tree row's menu was clicked: select the row's body, then do it (or say why
    /// it cannot be done).
    pub(crate) fn tree_row_run(&mut self, i: usize, body: u32, act: Act) {
        if let Some(d) = self.docs.get_mut(i) {
            d.select(Some((body, None)));
        }
        match self.quick_state(act, None) {
            Ok(()) => self.quick_run(act),
            Err(why) => self.status = why,
        }
    }

    /// An entry of a component row's menu (the assembly panel) was clicked: pick the component
    /// as a click on the row does, then do it (or say why it cannot be done).
    pub(crate) fn component_row_run(&mut self, name: &str, act: Act) {
        self.pick_component(name);
        match self.quick_state(act, None) {
            Ok(()) => self.quick_run(act),
            Err(why) => self.status = why,
        }
    }

    // ------------------------------------------------------------------ the acts

    /// Whether one of the acts of this file can be done now, or why not.
    pub(crate) fn menu_state(&self, act: Act) -> Result<(), String> {
        let d = self.docs.get(self.active);
        let sel = d.and_then(|d| d.selected);
        match act {
            Act::Isolate => {
                let d = d.ok_or("Open a document first")?;
                if sel.is_none() {
                    return Err("Nothing is selected".into());
                }
                if d.bodies.len() < 2 {
                    return Err("There is nothing else to hide".into());
                }
                Ok(())
            }
            Act::ShowAll => match d {
                Some(d) if !d.hidden.is_empty() => Ok(()),
                _ => Err("Nothing is hidden".into()),
            },
            Act::ClearSelection => match sel {
                Some(_) => Ok(()),
                None => Err("Nothing is selected".into()),
            },
            Act::ComponentSuppress | Act::ComponentRemove | Act::OpenPart => {
                if !self.assembly_in_front() {
                    return Err("Open an assembly first".into());
                }
                let c = self
                    .selected_component()
                    .ok_or("Select a component first")?;
                match act {
                    Act::ComponentRemove => match &c.pattern {
                        Some(p) => Err(format!(
                            "A copy made by {p}. Change its source or the pattern instead."
                        )),
                        None => Ok(()),
                    },
                    Act::OpenPart if c.file.is_empty() => {
                        Err("The component has no part file".into())
                    }
                    _ => Ok(()),
                }
            }
            Act::Owner(_) => {
                let d = d.ok_or("Open a document first")?;
                if self.live.is_none() || !d.session || d.id.is_none() {
                    return Err("There is no session here".into());
                }
                if d.kind != Kind::Part {
                    return Err("Only in a part".into());
                }
                match sel {
                    Some((b, _)) if sf_bridge::meshes::is_mesh(b) => {
                        Err("It is a reference mesh: change it from its row in the tree".into())
                    }
                    Some(s @ (_, Some(Element::Face(_)))) if d.point_of(s).is_some() => Ok(()),
                    _ => Err("Select a face first".into()),
                }
            }
            Act::ComponentHide
            | Act::ComponentIsolateSaved
            | Act::ComponentSeeThrough
            | Act::ComponentShowAll => self.compvis_state(act),
            _ => Err("Not available here".into()),
        }
    }

    /// Do one of the acts of this file.
    pub(crate) fn menu_run(&mut self, act: Act) {
        let i = self.active;
        if let Err(why) = self.menu_state(act) {
            self.status = why;
            return;
        }
        match act {
            Act::Isolate => {
                let d = &mut self.docs[i];
                let keep: Vec<u32> = d.selected_set().iter().map(|s| s.0).collect();
                let all: Vec<u32> = d.bodies.iter().map(|b| b.id).collect();
                let hide = isolated(&all, &keep);
                // given again on what is isolated already: everything comes back
                if d.hidden == hide {
                    d.hidden.clear();
                    self.status = "Everything is shown".into();
                } else {
                    d.hidden = hide;
                    self.status =
                        format!("Isolated {}", crate::selection::describe(&d.selected_set()));
                }
                d.dirty = true;
            }
            Act::ShowAll => {
                self.docs[i].hidden.clear();
                self.docs[i].dirty = true;
                self.status = "Everything is shown".into();
            }
            Act::ClearSelection => {
                self.docs[i].select(None);
                self.status = "Selection cleared".into();
            }
            Act::ComponentSuppress => {
                if let Some(c) = self.selected_component() {
                    let (name, to) = (c.name.clone(), !c.suppressed);
                    self.assembly_command(
                        "assembly.set_component",
                        json!({"occurrence": name, "suppressed": to}),
                    );
                }
            }
            Act::ComponentRemove => {
                if let Some(c) = self.selected_component() {
                    let name = c.name.clone();
                    self.assembly_command("assembly.remove", json!({"occurrence": name}));
                }
            }
            Act::OpenPart => {
                if let Some(c) = self.selected_component() {
                    let path = part_path(&c.file, self.docs[i].path.as_deref());
                    self.open_path(&path);
                }
            }
            Act::Owner(o) => {
                let d = &self.docs[i];
                let (Some(doc), Some(at)) = (d.id.clone(), d.element_point()) else {
                    return;
                };
                if let Some(l) = &self.live {
                    l.command(
                        "model.face_owner",
                        json!({"doc": doc, "faces": [{"near": at}]}),
                    );
                    self.menus.waiting = Some((doc, o));
                    self.status = "Finding the feature that made the face...".into();
                }
            }
            Act::ComponentHide
            | Act::ComponentIsolateSaved
            | Act::ComponentSeeThrough
            | Act::ComponentShowAll => self.compvis_run(act),
            _ => {}
        }
    }

    /// The session's answer to "which feature made this face": do what was asked for. True when
    /// the answer was ours.
    pub(crate) fn menus_answered(&mut self, name: &str, result: &Value) -> bool {
        if name != "model.face_owner" {
            return false;
        }
        let Some((doc, o)) = self.menus.waiting.take() else {
            return false;
        };
        if result["ok"] != json!(true) {
            let why = result["error"]["message"]
                .as_str()
                .unwrap_or("the session could not tell");
            self.status = format!("Which feature made the face: {why}");
            return true;
        }
        let made = &result["result"]["faces"][0]["made_by"];
        let (Some(id), Some(fname)) = (made["id"].as_i64(), made["name"].as_str()) else {
            self.status = "Which feature made the face is not known".into();
            return true;
        };
        let fname = fname.to_owned();
        let Some(i) = self
            .docs
            .iter()
            .position(|d| d.id.as_deref() == Some(doc.as_str()))
        else {
            return true;
        };
        let kind = self.docs[i]
            .features
            .iter()
            .find(|f| f.id == id)
            .map(|f| f.kind.clone())
            .unwrap_or_default();
        match o {
            Owner::Edit => {
                if kind == "sketch" {
                    self.sketch_enter(id);
                } else if crate::featuredlg::spec_of_type(&kind).is_some() {
                    self.feature_edit_request(id);
                } else {
                    self.status = format!("{fname} has no window to change it in");
                }
            }
            Owner::Suppress => {
                if let Some(l) = &self.live {
                    l.command(
                        "feature.suppress",
                        json!({"doc": doc, "feature": id, "suppressed": true}),
                    );
                }
                self.status = format!("Suppressing {fname}...");
            }
            Owner::Rename => {
                self.docs[i].selected_feature = Some(id);
                self.rename = Some((id, fname.clone()));
                self.status = format!("Type the new name of {fname} in the Model tree");
            }
            Owner::Select => {
                self.docs[i].selected_feature = Some(id);
                self.status = format!("The face was made by {fname}");
            }
        }
        true
    }

    // ------------------------------------------------------------------ the setting

    /// The setting "Open the radial menu with" (in Settings, under the switch of the menu).
    pub(crate) fn opening_setting(&mut self, ui: &mut egui::Ui) {
        let now = self.menus.opening;
        let mut to = now;
        ui.horizontal(|ui| {
            ui.label("Opens with");
            let r = egui::ComboBox::from_id_salt(OPENING_TIP)
                .selected_text(now.label())
                .show_ui(ui, |ui| {
                    for o in Opening::ALL {
                        let b = ui.selectable_label(o == now, o.label());
                        b.widget_info(|| {
                            WidgetInfo::selected(
                                WidgetType::SelectableLabel,
                                true,
                                o == now,
                                o.label(),
                            )
                        });
                        if b.clicked() {
                            to = o;
                        }
                    }
                });
            r.response.widget_info(|| {
                WidgetInfo::labeled(WidgetType::ComboBox, true, "Open the radial menu with")
            });
            crate::tips::on(r.response, OPENING_TIP, "Open the radial menu with", None);
        });
        if to != now {
            self.menus.opening = to;
            self.status = format!("The radial menu opens with: {}", to.label());
        }
    }
}

/// The entries of a tree row's menu with why each is grey (see `Shell::tree_row_items`).
pub type RowItems = (Context, Vec<Vec<(Entry, Option<String>)>>);

/// Draw a tree row's entries (under a line when `line`); the act of the entry clicked.
pub fn row_menu(ui: &mut egui::Ui, items: &RowItems, line: bool) -> Option<Act> {
    if items.1.is_empty() {
        return None;
    }
    if line {
        ui.separator();
    }
    draw_groups(ui, items.0, &items.1)
}

fn draw_groups(
    ui: &mut egui::Ui,
    ctx: Context,
    items: &[Vec<(Entry, Option<String>)>],
) -> Option<Act> {
    let mut chosen = None;
    for (k, group) in items.iter().enumerate() {
        if k > 0 {
            ui.separator();
        }
        for (en, why) in group {
            let name = format!("{} menu {}", ctx.name(), en.label);
            if crate::tips::button(
                ui,
                en.label,
                Some(&name),
                &tip_key(en.label),
                why.as_deref(),
            )
            .clicked()
            {
                chosen = Some(en.act);
                ui.close();
            }
        }
    }
    chosen
}

/// An entry that makes geometry (left out of the menu on the Print tab).
pub fn makes_geometry(act: Act) -> bool {
    match act {
        Act::Ribbon(b) => crate::actions::creates_cad(b),
        _ => false,
    }
}

/// Acts that work on what is selected: in a tree row's menu the row is selected when the entry
/// is clicked, so they are not grey before.
fn needs_selection(act: Act) -> bool {
    matches!(
        act,
        Act::Isolate
            | Act::ComponentSuppress
            | Act::ComponentRemove
            | Act::OpenPart
            | Act::ComponentHide
            | Act::ComponentIsolateSaved
            | Act::ComponentSeeThrough
            | Act::HideSelected
            | Act::SelectChain
            | Act::Owner(_)
            | Act::Ribbon("Ground" | "Measure" | "Properties panel" | "Appearance" | "Move Body")
    )
}
