//! A feature dialog too tall for the room under the view cube stays under it and scrolls its
//! fields (Tux's decision after real-window run 5; `docs/WAVES-2026-11-21.md`, "Final gate 2").
//! egui leaves a control that is scrolled out of sight out of the accessibility tree, so a test
//! reaches it as a person does: it turns the wheel over the dialog until the control is there,
//! then scrolls it wholly into sight. The same holds for the body of Settings ([`reach_in`]).

#![allow(dead_code)]

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;

/// Bring the control with this role (any role: `None`) and label into sight in the feature
/// dialog. Nothing is done when it is in sight already, or when no feature dialog is open.
pub fn reach(h: &mut Harness<'static, App>, role: Option<Role>, label: &str) {
    reach_in(
        h,
        egui::Id::new(sf_gui::featureui::DIALOG_WINDOW),
        role,
        label,
    );
}

/// [`reach`] in the window whose id is `id` (Settings: `egui::Id::new("Settings")`, whose body
/// scrolls between the ribbon and the status bar). Nothing is done when the control is in sight
/// already, or when that window is not open.
pub fn reach_in(h: &mut Harness<'static, App>, id: egui::Id, role: Option<Role>, label: &str) {
    for turn in 0..60 {
        let there = {
            let node = match role {
                Some(r) => h.query_all_by_role_and_label(r, label).next(),
                None => h.query_all_by_label(label).next(),
            };
            if let Some(n) = &node {
                n.scroll_to_me();
            }
            node.is_some()
        };
        if there {
            // (egui scrolls there over a few frames)
            h.run_steps(10);
            return;
        }
        let Some(win) = h.ctx.memory(|m| m.area_rect(id)) else {
            return;
        };
        // over the fields, in the middle of the window; down first (a dialog opens at its first
        // field), then back up for a field above the one in sight
        h.hover_at(win.center());
        h.step();
        let up = turn >= 25;
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            phase: egui::TouchPhase::Move,
            delta: egui::vec2(0.0, if up { 3.0 } else { -3.0 }),
            modifiers: egui::Modifiers::NONE,
        });
        h.run_steps(3);
    }
}
