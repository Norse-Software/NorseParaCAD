//! How the components of an assembly are seen, kept in the assembly's file: the menu entries
//! *Hide component*, *Isolate (saved)*, *See-through* and *Show all components* (on a component in
//! the view and on its row), and the cut of the Section window kept with the assembly.
//!
//! The view's own *Isolate* and *Hide selected* stay what they were: quick, in this window only.
//! These go through the session (`assembly.hide`, `assembly.isolate`, `assembly.transparency`,
//! `assembly.show_all`, `assembly.section`), so they are undone with Undo, saved with the file and
//! seen by an agent.

use eframe::egui;
use serde_json::{Value, json};

use crate::quickmenu::Act;
use crate::shell::Shell;

/// How faint *See-through* makes a component.
pub const SEE_THROUGH: f64 = 0.3;

/// The tip of the Section window's button that keeps the cut with the assembly.
pub const KEEP_CUT_TIP: &str = "section:Keep in the assembly";

impl Shell {
    /// Whether one of the visibility acts can be done now, or why not.
    pub(crate) fn compvis_state(&self, act: Act) -> Result<(), String> {
        if !self.assembly_in_front() {
            return Err("Open an assembly first".into());
        }
        let info = self
            .docs
            .get(self.active)
            .and_then(|d| d.assembly.as_ref())
            .ok_or("Open an assembly first")?;
        match act {
            Act::ComponentShowAll => {
                if info.components.iter().any(|c| !c.visible) {
                    Ok(())
                } else {
                    Err("No component is hidden".into())
                }
            }
            _ => {
                let c = self
                    .selected_component()
                    .ok_or("Select a component first")?;
                if c.suppressed {
                    return Err("The component is suppressed".into());
                }
                if act == Act::ComponentIsolateSaved
                    && info.components.iter().filter(|o| !o.suppressed).count() < 2
                {
                    return Err("There is nothing else to hide".into());
                }
                Ok(())
            }
        }
    }

    /// Do one of the visibility acts.
    pub(crate) fn compvis_run(&mut self, act: Act) {
        if let Err(why) = self.compvis_state(act) {
            self.status = why;
            return;
        }
        let Some(info) = self.docs.get(self.active).and_then(|d| d.assembly.clone()) else {
            return;
        };
        if act == Act::ComponentShowAll {
            self.assembly_command("assembly.show_all", json!({}));
            return;
        }
        let Some(c) = self.selected_component().cloned() else {
            return;
        };
        match act {
            Act::ComponentHide => self.assembly_command(
                "assembly.hide",
                json!({"components": [c.name], "hidden": c.visible}),
            ),
            Act::ComponentIsolateSaved => {
                // isolated already (every other one hidden): given again, it ends
                let alone = c.visible
                    && info
                        .components
                        .iter()
                        .filter(|o| o.name != c.name && !o.suppressed)
                        .all(|o| !o.visible);
                let args = if alone {
                    json!({"off": true})
                } else {
                    json!({"components": [c.name]})
                };
                self.assembly_command("assembly.isolate", args);
            }
            Act::ComponentSeeThrough => {
                let faint = self.docs[self.active]
                    .bodies
                    .iter()
                    .find(|b| b.name == c.name)
                    .and_then(|b| b.surface.as_ref())
                    .is_some_and(|s| s.opacity < 1.0);
                let to = if faint { 1.0 } else { SEE_THROUGH };
                self.assembly_command(
                    "assembly.transparency",
                    json!({"components": [c.name], "opacity": to}),
                );
            }
            _ => {}
        }
    }

    /// Once for each assembly that comes to the front: ask what it keeps (its cut, mostly).
    pub(crate) fn compvis_frame(&mut self) {
        if !self.assembly_in_front() {
            return;
        }
        let Some((id, path)) = self
            .docs
            .get(self.active)
            .and_then(|d| Some((d.id.clone()?, d.path.clone().unwrap_or_default())))
        else {
            return;
        };
        // (a document opened again may be given the same id: its file tells it apart)
        if self.bom_view.read.insert(format!("{id}|{path}"))
            && let Some(l) = &self.live
        {
            l.command("assembly.visibility", json!({"doc": id}));
        }
    }

    /// What the session said the assembly keeps: a cut it keeps is shown, with the Section
    /// window to change it.
    pub(crate) fn compvis_answered(&mut self, name: &str, result: &Value) -> bool {
        match name {
            "assembly.visibility" => {
                let r = &result["result"];
                let doc = r["doc"].as_str().unwrap_or("");
                if let Some(cut) = section_of(&r["section"])
                    && let Some(d) = self.docs.iter_mut().find(|d| d.id.as_deref() == Some(doc))
                    && d.section.is_none()
                {
                    d.section = Some(cut);
                    d.dirty = true;
                    self.section_open = true;
                }
                true
            }
            "assembly.section" => {
                if result["ok"] == json!(true) {
                    let r = &result["result"];
                    let cut = r["components"]
                        .as_array()
                        .map_or(0, |l| l.iter().filter(|c| c["state"] == "cut").count());
                    self.status = if r["section"].is_null() {
                        "The assembly is no longer kept cut open".into()
                    } else {
                        format!("The cut is kept with the assembly ({cut} component(s) cut)")
                    };
                } else {
                    self.status = crate::actions::said(name, result);
                }
                true
            }
            _ => false,
        }
    }

    /// The Section window's button for an assembly: keep the cut as it is now with the assembly
    /// (or, when the model is not cut, take the kept one away).
    pub(crate) fn keep_cut_ui(&mut self, ui: &mut egui::Ui) {
        if !self.assembly_in_front() {
            return;
        }
        let i = self.active;
        let cut = self.docs[i].section;
        let label = if cut.is_some() {
            "Keep in the assembly"
        } else {
            "Forget the kept cut"
        };
        if crate::tips::button(ui, label, None, KEEP_CUT_TIP, None).clicked() {
            let args = match cut {
                Some(s) => json!({
                    "axis": (["x", "y", "z"][s.axis.min(2)]),
                    "position": s.position,
                    "keep": if s.keep_below { "below" } else { "above" },
                }),
                None => json!({"off": true}),
            };
            self.assembly_command("assembly.section", args);
        }
    }
}

/// A kept cut as the view takes it.
pub fn section_of(v: &Value) -> Option<sf_viewport::Section> {
    let axis = match v["axis"].as_str()? {
        "x" => 0,
        "y" => 1,
        "z" => 2,
        _ => return None,
    };
    Some(sf_viewport::Section {
        axis,
        position: v["position"].as_f64()?,
        keep_below: v["keep"].as_str() != Some("above"),
    })
}
