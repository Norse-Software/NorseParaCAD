//! How the window looks, as commands: `settings.get` tells the look (the colour pack), the mode
//! (dark or light) and the layout the window shows, and `settings.set_look` changes them, so an
//! agent can do what the Settings window does.
//!
//! The session has no window of its own. The window gives the session a shared [`LookLink`] when
//! it starts (`install`); from then on the window writes what it shows into it every frame, and a
//! change asked for by a command is marked `asked`, which the window takes over at its next frame
//! (the command's event wakes it). Without a window (a server on its own) the commands keep the
//! choice here and say that no window shows it.

use std::sync::{Arc, Mutex};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::command::{CommandKind, CommandRegistry, NoInput, Output};
use crate::session::Session;

const MODULE: &str = "settings";

/// The colour pack of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Look {
    /// Slate surfaces with the orange accent (the default).
    #[default]
    Frost,
    /// Navy and cream surfaces with the orange accent.
    Navy,
    /// Soft plum (dark) and blush (light) surfaces with a pink accent.
    Rose,
}

/// Dark or light.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Dark,
    Light,
}

/// How the window is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    /// The ribbon on top, docked panels beside the 3D view (the default).
    #[default]
    Classic,
    /// Panels floating as cards over a 3D view that fills the window, one top bar with the tabs
    /// and a command search.
    Floating,
}

impl Look {
    /// Every look, in the order the Settings window shows them. Code and tests that go over the
    /// packs take this list, so a new look is never left out by a list written out by hand.
    pub const ALL: [Look; 3] = [Look::Frost, Look::Navy, Look::Rose];

    pub fn key(self) -> &'static str {
        match self {
            Look::Frost => "frost",
            Look::Navy => "navy",
            Look::Rose => "rose",
        }
    }

    /// The look of a word; an unknown word is `None` (a settings file written by a newer build
    /// keeps the default).
    pub fn from_key(key: &str) -> Option<Look> {
        Look::ALL.into_iter().find(|l| l.key() == key)
    }

    /// The name the Settings window shows.
    pub fn name(self) -> &'static str {
        match self {
            Look::Frost => "Frost",
            Look::Navy => "Navy",
            Look::Rose => "Rose",
        }
    }
}

impl Mode {
    pub fn key(self) -> &'static str {
        match self {
            Mode::Dark => "dark",
            Mode::Light => "light",
        }
    }

    pub fn from_key(key: &str) -> Option<Mode> {
        match key {
            "dark" => Some(Mode::Dark),
            "light" => Some(Mode::Light),
            _ => None,
        }
    }

    pub fn of(dark: bool) -> Mode {
        if dark { Mode::Dark } else { Mode::Light }
    }

    pub fn is_dark(self) -> bool {
        self == Mode::Dark
    }
}

impl Layout {
    pub fn key(self) -> &'static str {
        match self {
            Layout::Classic => "classic",
            Layout::Floating => "floating",
        }
    }

    pub fn from_key(key: &str) -> Option<Layout> {
        match key {
            "classic" => Some(Layout::Classic),
            "floating" => Some(Layout::Floating),
            _ => None,
        }
    }
}

/// What the window shows, and whether a command asked for something else since the window last
/// looked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LookState {
    pub look: Look,
    pub mode: Mode,
    pub layout: Layout,
    /// A window has written into this link (it shows the look).
    pub window: bool,
    /// A command changed the values; the window takes them at its next frame and clears this.
    pub asked: bool,
    /// The colours the window's 3D view draws with, written by the window every frame, so that a
    /// picture drawn for an agent (`view.render`) looks like the window. `None` without a window.
    pub view: Option<ViewPalette>,
}

/// The colours of the window's 3D view in the look it shows, as sRGB bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ViewPalette {
    /// The ground at the top and at the bottom of the view (a gradient between them).
    pub top: [u8; 3],
    pub bottom: [u8; 3],
    /// The edges of the bodies.
    pub edge: [u8; 3],
}

/// The link between the session and the window, kept in the session (`Session::ext`).
#[derive(Debug, Clone, Default)]
pub struct LookLink(pub Arc<Mutex<LookState>>);

impl LookLink {
    pub fn get(&self) -> LookState {
        *self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn update(&self, f: impl FnOnce(&mut LookState)) {
        f(&mut self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner));
    }
}

/// Give the session the window's link (on the session's thread). A change a command asked for
/// before the window was there is kept.
pub fn install(session: &mut Session, link: LookLink) {
    let before = session.ext::<LookLink>().get();
    if before.asked {
        link.update(|s| {
            s.look = before.look;
            s.mode = before.mode;
            s.layout = before.layout;
            s.asked = true;
        });
    }
    *session.ext::<LookLink>() = link;
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetLookInput {
    /// The colour pack: `frost` (slate, the default), `navy` (navy and cream) or `rose` (plum and
    /// blush with a pink accent). Left out: kept.
    look: Option<Look>,
    /// `dark` or `light`. Left out: kept.
    mode: Option<Mode>,
    /// `classic` (ribbon and docked panels) or `floating` (cards over a 3D view that fills the
    /// window, a top bar with the tabs and a command search). Left out: kept.
    layout: Option<Layout>,
}

fn describe(s: &LookState) -> serde_json::Value {
    json!({
        "look": s.look.key(),
        "mode": s.mode.key(),
        "layout": s.layout.key(),
        "window": s.window,
    })
}

/// Add `settings.get` and `settings.set_look`.
pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "settings.get",
        CommandKind::Read,
        "Say how the window looks: the look (frost, navy or rose), the mode (dark or light), the layout (classic or floating) and whether a window shows them.",
        |s: &mut Session, _: NoInput| Ok(Output::new(describe(&s.ext::<LookLink>().get()))),
    );
    r.add(
        MODULE,
        "settings.set_look",
        CommandKind::Session,
        "Change how the window looks, as the Settings window does: look (frost, navy or rose), mode (dark or light), layout (classic or floating). What is left out is kept. The window takes it at once and remembers it.",
        |s: &mut Session, i: SetLookInput| {
            let link = s.ext::<LookLink>().clone();
            link.update(|st| {
                if let Some(l) = i.look {
                    st.look = l;
                }
                if let Some(m) = i.mode {
                    st.mode = m;
                }
                if let Some(l) = i.layout {
                    st.layout = l;
                }
                st.asked = true;
            });
            let now = link.get();
            let mut out = Output::new(describe(&now));
            if !now.window {
                out = out.with_warning("No window shows the look now; it is kept for one.");
            }
            Ok(out)
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry() -> CommandRegistry {
        let mut r = CommandRegistry::new();
        register(&mut r);
        r
    }

    #[test]
    fn set_look_changes_only_what_is_given_and_marks_it_asked() {
        let r = registry();
        let mut s = Session::new();
        let got = r.call(&mut s, "settings.get", json!({})).0;
        assert_eq!(got["result"]["look"], "frost");
        assert_eq!(got["result"]["mode"], "dark");
        assert_eq!(got["result"]["layout"], "classic");
        let set = r
            .call(&mut s, "settings.set_look", json!({"look": "navy"}))
            .0;
        assert_eq!(set["ok"], true, "{set}");
        let st = s.ext::<LookLink>().get();
        assert_eq!((st.look, st.mode, st.asked), (Look::Navy, Mode::Dark, true));
        let set = r
            .call(&mut s, "settings.set_look", json!({"mode": "light"}))
            .0;
        assert_eq!(set["result"]["look"], "navy");
        assert_eq!(set["result"]["mode"], "light");
        // a word that is no look is refused and changes nothing
        let bad = r
            .call(&mut s, "settings.set_look", json!({"look": "plaid"}))
            .0;
        assert_eq!(bad["ok"], false);
        assert_eq!(s.ext::<LookLink>().get().look, Look::Navy);
    }

    #[test]
    fn the_window_link_keeps_what_was_asked_before_it_came() {
        let r = registry();
        let mut s = Session::new();
        let _ = r
            .call(&mut s, "settings.set_look", json!({"look": "navy"}))
            .0;
        let link = LookLink::default();
        install(&mut s, link.clone());
        let st = link.get();
        assert_eq!((st.look, st.asked), (Look::Navy, true));
        // the window says what it shows; the command reads that back
        link.update(|st| {
            st.look = Look::Frost;
            st.mode = Mode::Light;
            st.window = true;
            st.asked = false;
        });
        let got = r.call(&mut s, "settings.get", json!({})).0;
        assert_eq!(got["result"]["mode"], "light");
        assert_eq!(got["result"]["window"], true);
    }

    #[test]
    fn the_floating_layout_is_taken_without_a_warning_when_a_window_shows_it() {
        let r = registry();
        let mut s = Session::new();
        let link = LookLink::default();
        link.update(|st| st.window = true);
        install(&mut s, link.clone());
        let set = r
            .call(&mut s, "settings.set_look", json!({"layout": "floating"}))
            .0;
        assert_eq!(set["ok"], true, "{set}");
        assert_eq!(set["result"]["layout"], "floating");
        assert!(
            set.get("warnings")
                .is_none_or(|w| w.as_array().is_none_or(Vec::is_empty)),
            "{set}"
        );
        assert_eq!(link.get().layout, Layout::Floating);
        assert!(link.get().asked);
    }

    #[test]
    fn the_keys_read_back() {
        for l in Look::ALL {
            assert_eq!(Look::from_key(l.key()), Some(l));
        }
        assert_eq!(Look::from_key("rose"), Some(Look::Rose));
        for m in [Mode::Dark, Mode::Light] {
            assert_eq!(Mode::from_key(m.key()), Some(m));
        }
        for l in [Layout::Classic, Layout::Floating] {
            assert_eq!(Layout::from_key(l.key()), Some(l));
        }
        assert_eq!(Look::from_key("plaid"), None);
    }

    #[test]
    fn every_look_is_in_the_list_once_and_old_words_still_load() {
        // every variant is in `ALL` (the match makes a new one fail to compile here first)
        for l in Look::ALL {
            match l {
                Look::Frost | Look::Navy | Look::Rose => {}
            }
        }
        let keys: std::collections::BTreeSet<_> = Look::ALL.iter().map(|l| l.key()).collect();
        assert_eq!(keys.len(), Look::ALL.len());
        // the words written by older builds read back as before; an unknown one is refused
        assert_eq!(Look::from_key("frost"), Some(Look::Frost));
        assert_eq!(Look::from_key("navy"), Some(Look::Navy));
        assert_eq!(Look::from_key("Rose"), None);
        // serde (the commands' input) takes the same lowercase words
        for l in Look::ALL {
            let back: Look = serde_json::from_value(json!(l.key())).unwrap();
            assert_eq!(back, l);
            assert_eq!(serde_json::to_value(l).unwrap(), json!(l.key()));
        }
        assert!(serde_json::from_value::<Look>(json!("plaid")).is_err());
    }

    #[test]
    fn an_agent_can_ask_for_rose() {
        let r = registry();
        let mut s = Session::new();
        let set = r
            .call(&mut s, "settings.set_look", json!({"look": "rose"}))
            .0;
        assert_eq!(set["ok"], true, "{set}");
        assert_eq!(set["result"]["look"], "rose");
        assert_eq!(s.ext::<LookLink>().get().look, Look::Rose);
    }
}
