//! The look of the window as named values (design tokens): every colour, radius, space, size,
//! stroke and text size the interface uses has a role here, so that widget code asks for
//! `tokens.surface` or `radius::MD`, never for a number.
//!
//! Three looks (colour packs), each in a dark and a light mode (`Look::ALL`):
//!
//! * **Frost** (the default): the family's slate surfaces with ParaCAD's orange as the accent
//!   (proposal B of `docs/design-study/`).
//! * **Navy**: the brand's navy (dark) and cream (light) surfaces with a warmer orange and a
//!   second accent colour for gradients (the colours of proposal C). Only the colours: its
//!   floating layout is a separate choice ([`Layout`]).
//! * **Rose**: near-neutral plum (dark) and blush (light) surfaces with a pink accent, a second
//!   accent colour for gradients and a true red for danger (`docs/STUDY-ROSE-PACK.md`). Selection,
//!   hover and the status colours keep their meaning: they are the other looks' colours.
//!
//! How to use it:
//!
//! * In a widget: `let t = theme::tokens(ui.ctx());` and then `t.text_muted`, `t.accent`, ...
//!   The window stores the tokens of the look in front in the egui context every frame
//!   (`install`); a context without them (a bare test) gets Frost in the mode of its visuals.
//! * The egui `Visuals` and `Style` are made from the tokens in [`apply`], so egui's own widgets
//!   follow the look without code of their own.
//! * The 3D view takes [`Tokens::view_background`] and [`Tokens::view_colours`].
//! * Replacing an old hard-coded colour: [`legacy`] says which role it stands for.
//! * What egui has no field for (the accent mark, the line-tab underline, the focus ring, the
//!   switch, the segmented control, the field with its unit, the tooltip capsule): [`paint`].
//!
//! The values: `packs.rs`. Every text-on-ground pair is held to 4.5:1 and every mark, edge and
//! ring to 3:1 in every look and mode by `tests/theme.rs`.

pub mod apply;
pub mod legacy;
mod packs;
pub mod paint;
pub mod panel;

use eframe::egui::{self, Color32};

pub use apply::{style_into, visuals};
pub use packs::mix;
pub use sf_core::look::{Layout, Look, LookLink, LookState, Mode};

/// Every colour role of one look in one mode. Opaque unless said otherwise.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tokens {
    pub look: Look,
    pub mode: Mode,
    // ------------------------------------------------------------ surfaces (darkest first in dark)
    /// The ground between docks, behind everything.
    pub base: Color32,
    /// Panels, bars, docks, the ribbon (`panel_fill`).
    pub surface: Color32,
    /// What can be pressed: buttons, cards, a selected row's ground.
    pub raised: Color32,
    /// Windows, dialogs, menus, popups (`window_fill`).
    pub overlay: Color32,
    /// What is typed into: text fields, tracks, preview plates (`extreme_bg_color`).
    pub well: Color32,
    /// Under the pointer.
    pub hover: Color32,
    /// While pressed.
    pub pressed: Color32,
    /// egui's selection fill (`selection.bg_fill`): the soft accent over the surface. The tree,
    /// the document tabs and the ribbon tabs paint their selection themselves (`paint`: raised
    /// plus the accent mark, or the underline); the other selectable labels keep this until they
    /// all do (phase 4), then it becomes `raised`.
    pub selected: Color32,
    /// Hairlines, separators, window edges.
    pub border: Color32,
    /// Separators that must be seen, outline buttons.
    pub border_strong: Color32,
    /// The one-pixel edge of raised things.
    pub pearl: Color32,
    /// The edge of text fields and check boxes (3:1 on the surface, WCAG 1.4.11).
    pub field_edge: Color32,
    /// The rail of a slider (the part right of the knob; left of it is the accent): 3:1 on
    /// every ground a slider sits on (WCAG 1.4.11). Its own role, as egui would take the rail
    /// from `widgets.inactive.bg_fill` (= `raised`, the ground's own shade), shared with check
    /// boxes, radio buttons and scroll handles ([`paint::slider`]).
    pub rail: Color32,
    // ------------------------------------------------------------ text
    pub text_strong: Color32,
    pub text: Color32,
    /// Secondary text, captions, units.
    pub text_muted: Color32,
    /// Placeholders in fields (never body text).
    pub text_faint: Color32,
    /// Text of a control that cannot be used (held to 2.5:1, not to WCAG).
    pub text_disabled: Color32,
    // ------------------------------------------------------------ accent
    /// On, focused, selected here; the one primary button.
    pub accent: Color32,
    /// The other end of a gradient on the primary button (Navy, Rose); the accent in Frost.
    pub accent_2: Color32,
    /// The accent mixed into the surface (pressed ribbon button, chosen tool).
    pub accent_soft: Color32,
    /// Text and icons on the accent.
    pub text_on_accent: Color32,
    /// The keyboard focus ring.
    pub focus_ring: Color32,
    // ------------------------------------------------------------ status (never the accent)
    pub success: Color32,
    /// Yellow, never orange: an orange warning could not be told from the accent.
    pub warning: Color32,
    pub danger: Color32,
    /// Links and notes.
    pub info: Color32,
    // ------------------------------------------------------------ tooltip (dark in both modes)
    pub tooltip_bg: Color32,
    pub tooltip_text: Color32,
    // ------------------------------------------------------------ see-through
    /// Behind modal dialogs (black, see-through).
    pub scrim: Color32,
    /// The shadow of menus and popups (black, see-through).
    pub shadow_popup: Color32,
    /// The shadow of windows and dialogs (black, see-through).
    pub shadow_window: Color32,
    // ------------------------------------------------------------ the 3D view
    /// The top and the bottom of the view's gradient (the gradient comes with phase 4).
    pub view_top: Color32,
    pub view_bottom: Color32,
    /// The one colour the view is cleared to until then.
    pub view_bg: Color32,
    /// The edges of the bodies.
    pub view_edge: Color32,
    /// A selected face or edge.
    pub view_selected: Color32,
    /// What is under the pointer.
    pub view_hover: Color32,
    /// The triangle edges in wire-only mode.
    pub view_wire: Color32,
    /// The sketch grid, minor and major lines.
    pub view_grid: Color32,
    pub view_grid_major: Color32,
}

/// The name of every colour role, to look one up by name (`Tokens::get`), to list them all
/// (`Role::ALL`, for the tests and the colour-replacement work) and to map old colours
/// (`legacy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    Base,
    Surface,
    Raised,
    Overlay,
    Well,
    Hover,
    Pressed,
    Selected,
    Border,
    BorderStrong,
    Pearl,
    FieldEdge,
    Rail,
    TextStrong,
    Text,
    TextMuted,
    TextFaint,
    TextDisabled,
    Accent,
    Accent2,
    AccentSoft,
    TextOnAccent,
    FocusRing,
    Success,
    Warning,
    Danger,
    Info,
    TooltipBg,
    TooltipText,
    Scrim,
    ShadowPopup,
    ShadowWindow,
    ViewTop,
    ViewBottom,
    ViewBg,
    ViewEdge,
    ViewSelected,
    ViewHover,
    ViewWire,
    ViewGrid,
    ViewGridMajor,
}

impl Role {
    pub const ALL: [Role; 41] = [
        Role::Base,
        Role::Surface,
        Role::Raised,
        Role::Overlay,
        Role::Well,
        Role::Hover,
        Role::Pressed,
        Role::Selected,
        Role::Border,
        Role::BorderStrong,
        Role::Pearl,
        Role::FieldEdge,
        Role::Rail,
        Role::TextStrong,
        Role::Text,
        Role::TextMuted,
        Role::TextFaint,
        Role::TextDisabled,
        Role::Accent,
        Role::Accent2,
        Role::AccentSoft,
        Role::TextOnAccent,
        Role::FocusRing,
        Role::Success,
        Role::Warning,
        Role::Danger,
        Role::Info,
        Role::TooltipBg,
        Role::TooltipText,
        Role::Scrim,
        Role::ShadowPopup,
        Role::ShadowWindow,
        Role::ViewTop,
        Role::ViewBottom,
        Role::ViewBg,
        Role::ViewEdge,
        Role::ViewSelected,
        Role::ViewHover,
        Role::ViewWire,
        Role::ViewGrid,
        Role::ViewGridMajor,
    ];

    /// The family's dotted name (`color.surface`, `color.view_edge`).
    pub fn name(self) -> &'static str {
        match self {
            Role::Base => "color.base",
            Role::Surface => "color.surface",
            Role::Raised => "color.surface_raised",
            Role::Overlay => "color.surface_overlay",
            Role::Well => "color.well",
            Role::Hover => "color.hover",
            Role::Pressed => "color.pressed",
            Role::Selected => "color.selected",
            Role::Border => "color.border",
            Role::BorderStrong => "color.border_strong",
            Role::Pearl => "color.pearl",
            Role::FieldEdge => "color.field_edge",
            Role::Rail => "color.rail",
            Role::TextStrong => "color.text_strong",
            Role::Text => "color.text",
            Role::TextMuted => "color.text_muted",
            Role::TextFaint => "color.text_faint",
            Role::TextDisabled => "color.text_disabled",
            Role::Accent => "color.accent",
            Role::Accent2 => "color.accent_2",
            Role::AccentSoft => "color.accent_soft",
            Role::TextOnAccent => "color.text_on_accent",
            Role::FocusRing => "color.focus_ring",
            Role::Success => "color.success",
            Role::Warning => "color.warning",
            Role::Danger => "color.danger",
            Role::Info => "color.info",
            Role::TooltipBg => "color.tooltip_bg",
            Role::TooltipText => "color.tooltip_text",
            Role::Scrim => "color.scrim",
            Role::ShadowPopup => "color.shadow_popup",
            Role::ShadowWindow => "color.shadow_window",
            Role::ViewTop => "color.view_top",
            Role::ViewBottom => "color.view_bottom",
            Role::ViewBg => "color.view_bg",
            Role::ViewEdge => "color.view_edge",
            Role::ViewSelected => "color.view_selected",
            Role::ViewHover => "color.view_hover",
            Role::ViewWire => "color.view_wire",
            Role::ViewGrid => "color.view_grid",
            Role::ViewGridMajor => "color.view_grid_major",
        }
    }

    /// Whether the role is see-through by design (scrim and shadows).
    pub fn see_through(self) -> bool {
        matches!(self, Role::Scrim | Role::ShadowPopup | Role::ShadowWindow)
    }
}

impl Tokens {
    /// The tokens of a look in a mode.
    pub fn of(look: Look, mode: Mode) -> Tokens {
        packs::tokens(look, mode)
    }

    /// A look (`Look::ALL`), dark (`true`) or light.
    pub fn of_dark(look: Look, dark: bool) -> Tokens {
        Tokens::of(look, Mode::of(dark))
    }

    pub fn dark(&self) -> bool {
        self.mode.is_dark()
    }

    /// The colour of a role.
    pub fn get(&self, role: Role) -> Color32 {
        match role {
            Role::Base => self.base,
            Role::Surface => self.surface,
            Role::Raised => self.raised,
            Role::Overlay => self.overlay,
            Role::Well => self.well,
            Role::Hover => self.hover,
            Role::Pressed => self.pressed,
            Role::Selected => self.selected,
            Role::Border => self.border,
            Role::BorderStrong => self.border_strong,
            Role::Pearl => self.pearl,
            Role::FieldEdge => self.field_edge,
            Role::Rail => self.rail,
            Role::TextStrong => self.text_strong,
            Role::Text => self.text,
            Role::TextMuted => self.text_muted,
            Role::TextFaint => self.text_faint,
            Role::TextDisabled => self.text_disabled,
            Role::Accent => self.accent,
            Role::Accent2 => self.accent_2,
            Role::AccentSoft => self.accent_soft,
            Role::TextOnAccent => self.text_on_accent,
            Role::FocusRing => self.focus_ring,
            Role::Success => self.success,
            Role::Warning => self.warning,
            Role::Danger => self.danger,
            Role::Info => self.info,
            Role::TooltipBg => self.tooltip_bg,
            Role::TooltipText => self.tooltip_text,
            Role::Scrim => self.scrim,
            Role::ShadowPopup => self.shadow_popup,
            Role::ShadowWindow => self.shadow_window,
            Role::ViewTop => self.view_top,
            Role::ViewBottom => self.view_bottom,
            Role::ViewBg => self.view_bg,
            Role::ViewEdge => self.view_edge,
            Role::ViewSelected => self.view_selected,
            Role::ViewHover => self.view_hover,
            Role::ViewWire => self.view_wire,
            Role::ViewGrid => self.view_grid,
            Role::ViewGridMajor => self.view_grid_major,
        }
    }

    /// The colour the 3D view is cleared to, as `sf-viewport` takes it.
    pub fn view_background(&self) -> [u8; 3] {
        let c = self.view_bg;
        [c.r(), c.g(), c.b()]
    }

    /// The ground and the edges of the 3D view, as the session's pictures for an agent
    /// (`view.render`) take them, so that they look like the window.
    pub fn view_palette(&self) -> sf_core::look::ViewPalette {
        let b = |c: Color32| [c.r(), c.g(), c.b()];
        sf_core::look::ViewPalette {
            top: b(self.view_top),
            bottom: b(self.view_bottom),
            edge: b(self.view_edge),
        }
    }

    /// The edges and marks of the 3D view, as `sf-viewport` takes them.
    pub fn view_colours(&self) -> sf_viewport::ViewColours {
        let b = |c: Color32| [c.r(), c.g(), c.b()];
        sf_viewport::ViewColours::from_rgb(
            b(self.view_edge),
            b(self.view_selected),
            b(self.view_hover),
            b(self.view_wire),
        )
    }
}

/// Corner radii, in points (`radius.*`).
pub mod radius {
    /// Check boxes: a square with soft corners. With `MD` the 14-point box was all corner and
    /// looked like a radio button (run 3); `tests/paint.rs` holds it square and the radio round.
    pub const CHECK: f32 = 3.0;
    /// Menu items, badges.
    pub const SM: f32 = 6.0;
    /// Buttons, fields, drop-downs, tabs, tool tiles.
    pub const MD: f32 = 8.0;
    /// Cards, dock bodies.
    pub const LG: f32 = 10.0;
    /// Menus, popups.
    pub const XL: f32 = 14.0;
    /// Windows and dialogs.
    pub const XXL: f32 = 18.0;
    /// The tooltip capsule.
    pub const TOOLTIP: f32 = 9.0;
}

/// The 4-point spacing scale, in points (`space.*`).
pub mod space {
    pub const XS: f32 = 2.0;
    pub const SM: f32 = 4.0;
    pub const MD: f32 = 8.0;
    pub const LG: f32 = 12.0;
    pub const XL: f32 = 16.0;
    pub const XXL: f32 = 24.0;
    pub const XXXL: f32 = 32.0;
    pub const ALL: [f32; 7] = [XS, SM, MD, LG, XL, XXL, XXXL];
}

/// Sizes of controls, in points (`size.*`).
pub mod size {
    /// The height of every control (`spacing.interact_size.y`). The family's is 28; ParaCAD starts
    /// at 24 so that the dense forms (Print sidebar, feature dialogs) still fit at 150 % in the
    /// narrow window, and raises it once those have been re-checked (one constant).
    pub const CONTROL: f32 = 24.0;
    /// The family's control height, the goal for `CONTROL`.
    pub const CONTROL_GOAL: f32 = 28.0;
    /// A row of the model tree and of lists.
    pub const ROW: f32 = 28.0;
    /// Padding inside a button (`spacing.button_padding`): across, up and down.
    pub const BUTTON_PAD_X: f32 = 8.0;
    pub const BUTTON_PAD_Y: f32 = 3.0;
    /// Between widgets (`spacing.item_spacing`).
    pub const GAP_X: f32 = super::space::MD;
    pub const GAP_Y: f32 = super::space::SM;
    /// How many entries an open drop-down list shows before it scrolls (`spacing.combo_height`
    /// is this many rows of a control and the gap under it). egui's 200 points held about nine
    /// and a half rows of its own 18-point controls; at `CONTROL` the same 200 hid the eighth.
    pub const COMBO_ROWS: f32 = 10.0;
    /// How many rows a popup or another floating area may be on the frame it opens
    /// (`spacing.default_area_size.y`, the most egui gives an area while it measures itself and
    /// keeps after): egui's 400 points held 19 rows of its own controls and gaps.
    pub const AREA_ROWS: f32 = 19.0;
    /// Inside menus and windows (`menu_margin`, `window_margin`).
    pub const MENU_MARGIN: f32 = super::space::MD;
    pub const WINDOW_MARGIN: f32 = 10.0;
    /// The accent mark beside a selected row or tool: across and high.
    pub const MARK_W: f32 = 3.0;
    pub const MARK_H: f32 = 18.0;
}

/// Line widths, in points (`stroke.*`).
pub mod stroke {
    pub const HAIRLINE: f32 = 1.0;
    /// The keyboard focus ring and its gap to the control.
    pub const FOCUS: f32 = 2.0;
    pub const FOCUS_GAP: f32 = 2.0;
    /// The underline of the chosen line tab.
    pub const UNDERLINE: f32 = 3.0;
}

/// The type scale, in points (`font.*`). Body and buttons stay at 13.5 (ParaCAD's own decision,
/// held by `tests/ui_crisp.rs`; the family's is 13).
pub mod text {
    pub const DISPLAY: f32 = 28.0;
    pub const HEADING: f32 = 18.0;
    pub const TITLE: f32 = 15.0;
    pub const BODY: f32 = 13.5;
    pub const SMALL: f32 = 12.0;
    pub const CAPTION: f32 = 11.0;
    pub const MONO: f32 = 12.0;
    /// egui's `TextStyle::Small` is the ribbon's group names and stays at the caption size.
    pub const EGUI_SMALL: f32 = CAPTION;
}

/// How opaque the floating layout's cards over the 3D view are (`overlay` at this alpha).
pub const CARD_OPACITY: f32 = 0.94;

/// Animation times, in seconds (`motion.*`).
pub mod motion {
    pub const SHORT: f32 = 0.12;
    pub const LAYOUT: f32 = 0.22;
    pub const POPUP: f32 = 0.16;
}

/// The names of the extra text styles (`TextStyle::Name`), set by `apply::style_into`.
pub mod styles {
    pub const DISPLAY: &str = "Display";
    pub const TITLE: &str = "Title";
    pub const CAPTION: &str = "Caption";
}

fn key() -> egui::Id {
    egui::Id::new("norseparacad-theme-tokens")
}

/// The tokens the window shows now. A context the window has not dressed yet (a bare test) gets
/// Frost in the mode of its visuals.
pub fn tokens(ctx: &egui::Context) -> Tokens {
    ctx.data(|d| d.get_temp::<Tokens>(key()))
        .unwrap_or_else(|| Tokens::of_dark(Look::Frost, ctx.global_style().visuals.dark_mode))
}

/// The same, from a `Ui`.
pub fn tokens_of(ui: &egui::Ui) -> Tokens {
    tokens(ui.ctx())
}

/// Dress the context in a look: its tokens, egui's visuals and style made from them. Cheap to
/// call every frame (the visuals are only set when they change).
pub fn install(ctx: &egui::Context, t: &Tokens, subpixel_binning: bool) {
    ctx.data_mut(|d| d.insert_temp(key(), *t));
    let mut v = visuals(t);
    v.text_options.subpixel_binning = subpixel_binning;
    ctx.set_visuals(v);
    let weights = ctx.fonts(|f| {
        f.definitions()
            .families
            .contains_key(&egui::FontFamily::Name(crate::fonts::MEDIUM.into()))
    });
    ctx.all_styles_mut(|s| style_into(t, s, weights));
}

/// The tip keys of the look's controls in the Settings window (for `tests/tips.rs`).
pub const TIP_KEYS: [&str; 3] = ["settings:Look", "settings:Mode", "settings:Layout"];
