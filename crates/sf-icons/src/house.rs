//! The house set: the interface icons drawn in the family style, as SVG files rasterised by `resvg`.
//!
//! The files are generated from `house/src/glyphs-24.txt` and `glyphs-16.txt` by
//! `house/make_icons.py` (rules in `house/STYLE.md`) and embedded in the program by the generated
//! table `house_table.rs`; nothing is read from the disk at run time. Every icon has two masters (the
//! 24 grid and a 16 grid drawn for small sizes) in four styles (mono, active, duo, accent).
//!
//! The pictures handed out are **white with an alpha channel** (an alpha mask): the window tints
//! them with the colour of the state and the theme, so one picture serves the normal, hovered,
//! selected and disabled states in a light and a dark theme. The strength of the secondary and the
//! faint parts is a parameter ([`Strength`]), because a light theme needs the secondary parts a
//! little stronger to keep 3:1 (`STYLE.md`, contrast).
//!
//! The program's own icon names (`c3d_mate`, `pt_support`, ...) map to house ids through
//! [`ALIASES`]; a name without a house icon keeps its old drawing ([`DRAWN_FALLBACK`],
//! [`DRAWN_FALLBACK_REUSE`]), so the call sites can be switched group by group.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use resvg::{tiny_skia, usvg};

/// One icon of the generated table.
pub(crate) struct Entry {
    pub id: &'static str,
    pub category: &'static str,
    pub hand16: bool,
    pub accent: bool,
    pub body: bool,
    /// 24 mono, active, duo, accent, then 16 mono, active, duo, accent.
    pub files: [&'static str; 8],
}

include!("house_table.rs");

/// The colour the accent style marks its subject with in the files; the program never shows it
/// as it is (the accented parts are a layer of their own, tinted by the theme).
pub const ACCENT_PLACEHOLDER: &str = "#4DA3FF";

/// The largest physical size, in pixels, drawn from the 16 grid master.
pub const SMALL_MASTER_MAX_PX: u32 = 18;

/// The two masters of an icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Grid {
    /// The 16 grid (stroke 1.5 on the half-pixel lattice), for 18 physical pixels or fewer.
    G16,
    /// The 24 grid (stroke 2), for everything larger.
    G24,
}

impl Grid {
    /// The master for a picture of `px` physical pixels.
    pub fn for_pixels(px: u32) -> Grid {
        if px <= SMALL_MASTER_MAX_PX {
            Grid::G16
        } else {
            Grid::G24
        }
    }

    /// The side of the master's view box.
    pub fn side(self) -> u32 {
        match self {
            Grid::G16 => 16,
            Grid::G24 => 24,
        }
    }
}

/// What is drawn. The accent style is two layers, each a white mask of its own, so the window can
/// paint the subject in the highlight colour and the rest in the ink.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Style {
    /// The normal form: bodies as outlines, secondary parts weaker.
    Mono,
    /// The current tool or a toggled command: bodies solid, details knocked out.
    Active,
    /// Like mono, with bodies filled at 22 %.
    Duo,
    /// The accent style without its accented parts (paint it in the ink).
    AccentBase,
    /// Only the accented parts of the accent style (paint it in the highlight). Empty for a
    /// master without accented parts ([`has_mark`]).
    AccentMark,
}

impl Style {
    pub const ALL: [Style; 5] = [
        Style::Mono,
        Style::Active,
        Style::Duo,
        Style::AccentBase,
        Style::AccentMark,
    ];

    fn file_index(self) -> usize {
        match self {
            Style::Mono => 0,
            Style::Active => 1,
            Style::Duo => 2,
            Style::AccentBase | Style::AccentMark => 3,
        }
    }
}

/// How strong the secondary parts (50 % in the files) and the faint parts (32 %) are drawn. The
/// theme supplies it: the files' own values on a dark ground, the secondary raised on a light
/// ground (0.5 falls under 3:1 there), every part at full strength for high contrast.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strength {
    pub secondary: f32,
    pub faint: f32,
}

impl Strength {
    /// The values the files are drawn with.
    pub const FILE: Strength = Strength {
        secondary: 0.5,
        faint: 0.32,
    };
    /// A dark theme: the files' values (the secondary keeps 4.1:1 on the dark panel).
    pub const DARK: Strength = Strength::FILE;
    /// A light theme: the secondary at 0.6 (about 3.4:1 on the light panel, 0.54 is the least for 3:1).
    pub const LIGHT: Strength = Strength {
        secondary: 0.6,
        faint: 0.32,
    };
    /// High contrast: no hierarchy, every part at full strength.
    pub const HIGH_CONTRAST: Strength = Strength {
        secondary: 1.0,
        faint: 1.0,
    };

    /// The values in thousandths, clamped to 0..=1 (the key of the cache).
    fn key(self) -> (u16, u16) {
        let k = |v: f32| (v.clamp(0.0, 1.0) * 1000.0).round() as u16;
        (k(self.secondary), k(self.faint))
    }
}

/// What the manifest says about an icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Info {
    pub id: &'static str,
    pub category: &'static str,
    /// The 16 grid master is drawn by hand (not derived from the 24 grid).
    pub hand16: bool,
    /// The icon has accented parts (the accent style differs from mono).
    pub accent: bool,
    /// The icon has a body (the active form fills it).
    pub body: bool,
}

/// A picture of an icon: `side` by `side` pixels of straight RGBA, white where there is ink, the
/// alpha carrying the coverage and the strength of each part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mask {
    pub side: u32,
    pub grid: Grid,
    pub rgba: Vec<u8>,
}

impl Mask {
    /// The share of the pixels with ink (alpha over 40 of 255).
    pub fn ink(&self) -> f64 {
        let n = self.rgba.len() / 4;
        if n == 0 {
            return 0.0;
        }
        self.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] > 40)
            .count() as f64
            / n as f64
    }

    /// The sum of the alpha channel, 0..=1 per pixel.
    pub fn coverage(&self) -> f64 {
        self.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| f64::from(p[3]) / 255.0)
            .sum()
    }
}

fn entry(id: &str) -> Option<&'static Entry> {
    static INDEX: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    let index = INDEX.get_or_init(|| TABLE.iter().enumerate().map(|(i, e)| (e.id, i)).collect());
    index.get(id).map(|&i| &TABLE[i])
}

/// The ids of the house set, in the order of the sources.
pub fn ids() -> impl Iterator<Item = &'static str> {
    TABLE.iter().map(|e| e.id)
}

/// What the manifest says about an icon, or `None` when the id is not in the house set.
pub fn info(id: &str) -> Option<Info> {
    entry(id).map(|e| Info {
        id: e.id,
        category: e.category,
        hand16: e.hand16,
        accent: e.accent,
        body: e.body,
    })
}

/// The embedded SVG text of one master and style (the accent layers share the accent file).
pub fn svg(id: &str, grid: Grid, style: Style) -> Option<&'static str> {
    let e = entry(id)?;
    let base = if grid == Grid::G24 { 0 } else { 4 };
    Some(e.files[base + style.file_index()])
}

/// Whether the accent file of this master has accented parts (the accent mark layer is not empty).
/// Taken from the file, not the manifest: a hand-tuned 16 grid master may accent a part (the badge
/// of `insert`) that the 24 grid master does not.
pub fn has_mark(id: &str, grid: Grid) -> bool {
    svg(id, grid, Style::AccentMark).is_some_and(|t| t.contains(ACCENT_PLACEHOLDER))
}

fn number(v: f32) -> String {
    let s = format!("{:.3}", v.clamp(0.0, 1.0));
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() {
        "0".to_owned()
    } else {
        s.to_owned()
    }
}

/// The SVG text made ready to rasterise as a white mask: the ink (`currentColor`) white, the
/// secondary and faint strengths replaced, and for the accent layers the other layer's colour made
/// transparent. The masks inside the files (black and white by definition) are left alone.
pub fn prepared(text: &str, style: Style, strength: Strength) -> String {
    let (ink, mark) = match style {
        Style::AccentBase => ("#fff", "transparent"),
        Style::AccentMark => ("transparent", "#fff"),
        _ => ("#fff", "#fff"),
    };
    let mut s = text
        .replace(ACCENT_PLACEHOLDER, mark)
        .replace("currentColor", ink);
    if strength != Strength::FILE {
        // through a marker, so a secondary of 0.32 is not then taken for a faint part
        s = s
            .replace("-opacity=\"0.5\"", "-opacity=\"@S\"")
            .replace("-opacity=\"0.32\"", "-opacity=\"@F\"")
            .replace("@S", &number(strength.secondary))
            .replace("@F", &number(strength.faint));
    }
    s
}

/// The icon drawn for `px` physical pixels (at least 1), from the master [`Grid::for_pixels`]
/// picks, without the cache. `None` when the id is not in the house set.
pub fn rasterise(id: &str, style: Style, px: u32, strength: Strength) -> Option<Mask> {
    let px = px.max(1);
    let grid = Grid::for_pixels(px);
    let text = prepared(svg(id, grid, style)?, style, strength);
    let tree = usvg::Tree::from_str(&text, &usvg::Options::default())
        .unwrap_or_else(|e| panic!("the house icon {id} is valid SVG: {e}"));
    let mut pixmap = tiny_skia::Pixmap::new(px, px)?;
    let scale = px as f32 / grid.side() as f32;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    // every paint is white, so the premultiplied colour is the alpha: hand out white with alpha
    let rgba = pixmap
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [255, 255, 255, p[3]])
        .collect();
    Some(Mask {
        side: px,
        grid,
        rgba,
    })
}

/// How many pictures the cache keeps before it starts again (scale changes create new sizes; one
/// 24 px picture is 2.3 kB, so the cache stays under about 3 MB).
pub const CACHE_LIMIT: usize = 1024;

type Key = (&'static str, Style, u32, (u16, u16));

fn cache() -> &'static Mutex<HashMap<Key, Arc<Mask>>> {
    static CACHE: OnceLock<Mutex<HashMap<Key, Arc<Mask>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The icon drawn for `px` physical pixels, kept by (id, style, pixels, strength): drawn once,
/// then handed out again. `None` when the id is not in the house set.
pub fn mask(id: &str, style: Style, px: u32, strength: Strength) -> Option<Arc<Mask>> {
    let e = entry(id)?;
    let key = (e.id, style, px.max(1), strength.key());
    if let Some(m) = cache().lock().ok()?.get(&key) {
        return Some(Arc::clone(m));
    }
    let m = Arc::new(rasterise(e.id, style, px, strength)?);
    if let Ok(mut c) = cache().lock() {
        if c.len() >= CACHE_LIMIT {
            c.clear();
        }
        c.insert(key, Arc::clone(&m));
    }
    Some(m)
}

/// How many pictures the cache holds now (for tests).
pub fn cached() -> usize {
    cache().lock().map(|c| c.len()).unwrap_or(0)
}

// ------------------------------------------------------------------ names the program uses

/// The program's icon names that have a house icon, and its id. A name that is itself a house id
/// (`subtract`, `title-block`, ...) needs no row: [`house_id`] takes it as it is.
pub const ALIASES: &[(&str, &str)] = &[
    // sketch
    ("line", "line"),
    ("rect", "rectangle"),
    ("circle", "circle"),
    ("arc", "arc"),
    ("spline", "spline"),
    ("polygon", "polygon"),
    ("slot", "slot"),
    ("trim", "trim"),
    ("sk_trim", "trim"),
    ("offset", "offset"),
    ("sk_offset", "offset"),
    ("dimension", "dimension"),
    ("sk_dim_angle", "dim-angular"),
    ("c_horizontal", "c-horizontal"),
    ("c_perpendicular", "c-perpendicular"),
    ("c_parallel", "c-parallel"),
    ("c_tangent", "c-tangent"),
    ("c_coincident", "c-coincident"),
    // part and features
    ("sketch", "sketch"),
    ("extrude", "extrude"),
    ("revolve", "revolve"),
    ("sweep", "sweep"),
    ("loft", "loft"),
    ("fillet", "fillet"),
    ("chamfer", "chamfer"),
    ("shell", "shell"),
    ("hole", "hole"),
    ("rib", "rib"),
    ("pattern", "pattern-linear"),
    ("pattern_circ", "pattern-circular"),
    ("mirror", "mirror"),
    ("combine", "union"),
    // sheet metal
    ("flange", "flange"),
    ("bend", "bend"),
    ("unfold", "unfold"),
    // assembly
    ("place", "insert"),
    ("c3d_insert", "concentric"),
    ("c3d_mate", "mate"),
    ("c3d_flush", "flush"),
    ("c3d_angle", "mate-angle"),
    ("view_exploded", "explode"),
    // drawing
    ("view_base", "base-view"),
    ("view_section", "section-view"),
    ("view_detail", "detail-view"),
    ("dim_angular", "dim-angular"),
    ("note", "note"),
    // sculpt
    ("brush_draw", "brush-draw"),
    ("brush_smooth", "brush-smooth"),
    ("brush_inflate", "brush-inflate"),
    ("brush_grab", "brush-grab"),
    // print, machining, analysis, catalogue
    ("pt_support", "supports"),
    ("toolpath", "toolpath"),
    ("tool", "tool"),
    ("stress", "stress"),
    ("coil", "spring"),
    ("catalogue", "bolt"),
    // view and basics
    ("redo", "redo"),
    ("orbit", "orbit"),
    ("iso", "view-iso"),
    ("shaded", "shaded"),
    ("wireframe", "wireframe"),
    ("plane", "work-plane"),
    ("work_axis", "work-axis"),
];

/// Names that keep their old drawing for now, and whose house icon can be taken unchanged from
/// the reference pack the house style comes from (`STYLE.md`, origin) when their group is switched.
pub const DRAWN_FALLBACK_REUSE: &[&str] = &[
    "new",
    "file",
    "open",
    "save",
    "undo",
    "delete",
    "copy",
    "cut",
    "edit",
    "sk_text",
    "table_custom",
    "appearance",
    "free_colour",
    "eye",
    "eye_off",
    "lock",
    "zoom",
    "search",
    "fit",
    "pan",
    "measure",
    "finish",
    "select",
    "sk_image",
    "picture",
    "pt_rotate",
];

/// Names that keep their old drawing until a house icon is drawn for them.
pub const DRAWN_FALLBACK: &[&str] = &[
    "about",
    "agent",
    "allow",
    "animate",
    "assembly",
    "auto",
    "balloon",
    "bom",
    "box",
    "brush_flatten",
    "brush_mask",
    "brush_pinch",
    "c3d_symmetry",
    "c3d_tangent",
    "c_collinear",
    "c_concentric",
    "c_equal",
    "c_fix",
    "c_midpoint",
    "c_pointon",
    "c_symmetric",
    "c_vertical",
    "cam",
    "cancel",
    "centre_line",
    "centre_mark",
    "centre_marks_auto",
    "code",
    "cone",
    "construction",
    "curvature",
    "cylinder",
    "datum_feature",
    "datum_target",
    "dim_baseline",
    "dim_chain",
    "dim_chamfer",
    "dim_diameter",
    "dim_ordinate",
    "dim_radius",
    "draft",
    "draft_check",
    "drawing",
    "edge_symbol",
    "ellipse",
    "emboss",
    "exit",
    "export",
    "export_dxf",
    "export_pdf",
    "export_png",
    "export_svg",
    "extrude_cut",
    "face_delete",
    "face_move",
    "face_replace",
    "face_split",
    "feature",
    "fillet2d",
    "front",
    "gcode",
    "gdt_frame",
    "grid",
    "ground",
    "health_export",
    "heat_map",
    "help",
    "hem",
    "history",
    "hole_note",
    "home",
    "import",
    "import_dxf",
    "interference",
    "kofi",
    "loose_anchor",
    "mass",
    "material",
    "min_radius",
    "move",
    "nest",
    "ortho",
    "params",
    "parts_list",
    "paste",
    "point",
    "project",
    "properties",
    "pt_check",
    "pt_cut",
    "pt_layflat",
    "pt_move",
    "pt_paint",
    "pt_return",
    "pt_scale",
    "rebake",
    "rect3",
    "rect3_centre",
    "rect_centre",
    "refuse",
    "render",
    "resize_frame",
    "retarget",
    "revolve_cut",
    "right",
    "rollback",
    "rule",
    "scale",
    "sculpt_create",
    "sculpt_layers",
    "section",
    "settings",
    "shaded_edges",
    "sheet",
    "sheet_base",
    "sk_arc3",
    "sk_arc_tangent",
    "sk_dim_arclen",
    "sk_dim_radius",
    "sk_dim_sym",
    "sk_elliptic_arc",
    "sk_extend",
    "sk_hyperbola",
    "sk_parabola",
    "sk_point",
    "sk_rotate",
    "sk_scale",
    "sk_slot_arc3",
    "sk_slot_arc_centre",
    "sk_slot_centre",
    "sk_slot_overall",
    "sk_split",
    "sketch_shared",
    "slot_arc3",
    "slot_arc_centre",
    "slot_centre",
    "slot_overall",
    "spacemouse",
    "sphere",
    "split",
    "stop",
    "stretch_list",
    "suppress",
    "surface_texture",
    "table_holes",
    "table_revisions",
    "thicken",
    "thread",
    "top",
    "torus",
    "ucs",
    "update",
    "view_aux",
    "view_break",
    "view_brokenout",
    "view_crop",
    "view_projected",
    "view_shading",
    "wall_thickness",
    "warning",
    "weld",
    "weld_symbol",
    "work_point",
];

/// The house id for one of the program's icon names: its row in [`ALIASES`], or the name itself
/// when it is a house id. `None` means the old drawing (`crate::set`) is used.
pub fn house_id(name: &str) -> Option<&'static str> {
    static MAP: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    let map = MAP.get_or_init(|| ALIASES.iter().copied().collect());
    map.get(name).copied().or_else(|| entry(name).map(|e| e.id))
}

/// Where the picture of a name comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// A house icon, by its id.
    House(&'static str),
    /// The old drawing of the name (`crate::set`), until its group is switched.
    Drawn,
}

/// Where the picture of one of the program's icon names comes from, or `None` when there is
/// neither a house icon nor an old drawing of that name.
pub fn source(name: &str) -> Option<Source> {
    if let Some(id) = house_id(name) {
        Some(Source::House(id))
    } else if crate::set().get(name).is_some() {
        Some(Source::Drawn)
    } else {
        None
    }
}
