//! The report of a stress check (F17.3): a plain-text file a person can read and keep, and a
//! PNG picture of the part painted with its safety factor, with the scale, the main numbers and
//! the disclaimer burned in. Both are made from the answer of `analysis.check` (with its
//! overlay), so they say exactly what the window and the command say.
//!
//! The picture is laid out as a drawing sheet (`sf_drawing::Scene`, millimetres) and rasterised
//! by the drawing's own PNG writer (tiny-skia with the embedded font), so no new library is
//! needed: the part is drawn as flat triangles in an isometric view, far ones first.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sf_core::command::CommandError;
use sf_core::session::Session;
use sf_drawing::{Item, Pen, Scene};

use crate::check::{self, Ask};
use crate::setup::Setup;
use crate::{DISCLAIMER, NO_RELIABLE_STATUS, NO_RELIABLE_VALUE, sig};

/// The sheet of the picture, millimetres, and its resolution: 1500 x 1000 pixels.
pub const PAGE_MM: (f64, f64) = (300.0, 200.0);
pub const DPI: f64 = 127.0;
pub const PNG_WIDTH: u32 = 1500;
pub const PNG_HEIGHT: u32 = 1000;

/// A long triangle of the picture is cut into pieces about this long (sheet mm) ...
const PIECE_MM: f64 = 2.0;
/// ... but not into more pieces than this in all.
const MAX_PIECES: usize = 60_000;

/// What the report says about the document beyond the check's answer.
#[derive(Debug, Clone, Default)]
pub struct Context {
    /// The document's file name, or its id when it has no file.
    pub doc_name: String,
    pub doc_id: String,
    /// `YYYY-MM-DD`.
    pub date: String,
    /// The supports and loads as `analysis.setup` words them (`S1 Fixed face`), with where.
    pub supports: Vec<String>,
    pub loads: Vec<String>,
}

/// The colour of a safety factor: red at 1 and below (it yields), orange at 1.2, yellow at 2
/// and green at 3 and above; blended between. No stress (None) is green. The same as the
/// window's colour map.
pub fn safety_colour(n: Option<f64>) -> [u8; 3] {
    let Some(n) = n.filter(|x| !x.is_nan()) else {
        return [60, 180, 90];
    };
    let stops: [(f64, [f64; 3]); 4] = [
        (1.0, [220.0, 40.0, 40.0]),
        (1.2, [240.0, 130.0, 40.0]),
        (2.0, [240.0, 210.0, 60.0]),
        (3.0, [60.0, 180.0, 90.0]),
    ];
    if n <= stops[0].0 {
        return stops[0].1.map(|c| c as u8);
    }
    for w in stops.windows(2) {
        let ((n0, c0), (n1, c1)) = (w[0], w[1]);
        if n <= n1 {
            let f = (n - n0) / (n1 - n0);
            return [0, 1, 2].map(|i| (c0[i] + (c1[i] - c0[i]) * f).round() as u8);
        }
    }
    [60, 180, 90]
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn at3(v: &Value) -> String {
    format!("({:.1}, {:.1}, {:.1})", f(&v[0]), f(&v[1]), f(&v[2]))
}

/// Whether the answer has no reliable value (`reliable: false` and the status that says so).
pub fn unreliable(r: &Value) -> bool {
    r["status"] == json!(NO_RELIABLE_STATUS)
}

fn safety_text(v: &Value) -> String {
    match v.as_f64() {
        Some(n) => format!("{n:.2}"),
        None => "none (no stress)".to_owned(),
    }
}

/// The strength the safety factor is taken against, and what it is called.
fn strength_of(r: &Value) -> (f64, &'static str) {
    let m = &r["material"];
    let brittle = m["brittle"] == json!(true);
    (
        f(&m["yield_strength_mpa"]),
        if brittle {
            "tensile strength (brittle: no yield)"
        } else {
            "yield strength"
        },
    )
}

/// The report as plain text: the disclaimer at the top and at the bottom, the document, the
/// date, the material with all its constants, the supports and loads, the method with the
/// formulas and the numbers put in at the weakest station, the results along the beam, the
/// warnings and the status.
pub fn text(r: &Value, ctx: &Context) -> String {
    let mut o: Vec<String> = Vec::new();
    let line = "=".repeat(72);
    o.push("Norse ParaCAD stress check report".into());
    o.push(line.clone());
    o.push(format!("*** {DISCLAIMER} ***"));
    if r["method"] == json!("fem") {
        o.push(
            "A linear finite element analysis on a mesh of the part (10-node tetrahedra,".into(),
        );
        o.push(
            "one elastic material). It shows where the part is likely to be weak and roughly"
                .into(),
        );
        o.push("by how much;".into());
    } else {
        o.push(
            "Hand-book beam theory on a simplified model of the part, not a finite element".into(),
        );
        o.push(
            "analysis. It shows where the part is likely to be weak and roughly by how much;"
                .into(),
        );
    }
    o.push("it must not be used to sign off a part that people's safety depends on.".into());
    o.push(line.clone());
    o.push(String::new());
    let bodies: Vec<&str> = r["bodies"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    o.push(format!("Document:  {} ({})", ctx.doc_name, ctx.doc_id));
    o.push(format!(
        "Body:      {}{}",
        r["body"].as_str().unwrap_or("?"),
        if bodies.len() > 1 {
            format!(" (bodies in the part: {})", bodies.join(", "))
        } else {
            String::new()
        }
    ));
    o.push(format!("Date:      {}", ctx.date));
    if unreliable(r) {
        o.push(
            "Status:    no reliable value (the body is not slender and the finite element".into(),
        );
        o.push("           analysis could not be made)".into());
    } else {
        o.push(format!(
            "Status:    {} (smallest safety factor {}, {})",
            r["status"].as_str().unwrap_or("?"),
            safety_text(&r["min_safety"]),
            r["weakest"]["kind"].as_str().unwrap_or("beam")
        ));
    }
    o.push(String::new());
    // the material
    let m = &r["material"];
    let (strength, strength_name) = strength_of(r);
    o.push("Material".into());
    o.push("--------".into());
    o.push(format!(
        "  {} ({})",
        m["name"].as_str().unwrap_or("?"),
        m["category"].as_str().unwrap_or("")
    ));
    o.push(format!(
        "  Young's modulus E      {} MPa",
        f(&m["youngs_modulus_mpa"])
    ));
    o.push(format!(
        "  Poisson's ratio nu     {}",
        f(&m["poisson_ratio"])
    ));
    o.push(format!(
        "  Shear modulus G        {} MPa (E / (2 (1 + nu)))",
        f(&m["shear_modulus_mpa"])
    ));
    o.push(format!(
        "  Yield strength         {} MPa",
        f(&m["yield_strength_mpa"])
    ));
    o.push(format!(
        "  Tensile strength       {} MPa",
        f(&m["ultimate_strength_mpa"])
    ));
    o.push(format!(
        "  Density                {} g/cm3",
        f(&m["density_g_per_cm3"])
    ));
    o.push(format!(
        "  Brittle: {}; printed in layers: {}",
        if m["brittle"] == json!(true) {
            "yes"
        } else {
            "no"
        },
        if m["anisotropic"] == json!(true) {
            "yes"
        } else {
            "no"
        }
    ));
    o.push(format!(
        "  Safety factor taken against the {strength_name}: {strength} MPa"
    ));
    for (k, label) in [
        ("note", "Note"),
        ("source", "Source"),
        ("basis", "Basis"),
        ("verify", "To check"),
    ] {
        if let Some(t) = m[k].as_str().filter(|t| !t.is_empty()) {
            o.push(format!("  {label}: {t}"));
        }
    }
    // the bodies of their own materials, when all are checked together
    let mats: Vec<&Value> = r["materials"].as_array().into_iter().flatten().collect();
    if mats.len() > 1 {
        o.push(
            "  The bodies (each of its own material; the safety factor of a place is taken against"
                .into(),
        );
        o.push("  its own body's strength, and the one above is the weakest body's):".into());
        for b in mats {
            let m = &b["material"];
            o.push(format!(
                "    {}: {} (E {} MPa, nu {}, yield {} MPa, density {} g/cm3)",
                b["body"].as_str().unwrap_or("?"),
                m["name"].as_str().unwrap_or("?"),
                f(&m["youngs_modulus_mpa"]),
                f(&m["poisson_ratio"]),
                f(&m["yield_strength_mpa"]),
                f(&m["density_g_per_cm3"])
            ));
        }
    }
    o.push(String::new());
    // supports and loads
    o.push("Supports and loads".into());
    o.push("------------------".into());
    for t in ctx.supports.iter().chain(&ctx.loads) {
        o.push(format!("  {t}"));
    }
    let used = |k: &str| -> String {
        r[k].as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    };
    o.push(format!(
        "  Used for this body: supports {}; loads {}",
        used("supports_used"),
        used("loads_used")
    ));
    o.push(String::new());
    if r["method"] == json!("fem") {
        fem_sections(&mut o, r, strength, strength_name);
    } else if unreliable(r) {
        o.push("Results".into());
        o.push("-------".into());
        o.push(format!("  {NO_RELIABLE_VALUE}."));
        o.push(
            "  Beam theory fits a long, slender body only, so no stress, safety factor or".into(),
        );
        o.push(
            "  deflection is given. See the warnings for why the finite element analysis".into(),
        );
        o.push("  failed and what to change.".into());
        o.push(String::new());
    } else {
        // the method
        let b = &r["beam"];
        let opts = &r["options"];
        let axis = &b["axis"];
        o.push("Method".into());
        o.push("------".into());
        o.push(format!(
            "  The body as a beam: {} along ({:.3}, {:.3}, {:.3}) ({}), length {:.2} mm, span {:.2} mm,",
            b["case"].as_str().unwrap_or("").replace('_', " "),
            f(&axis[0]),
            f(&axis[1]),
            f(&axis[2]),
            if opts["axis"] == json!("auto") {
                "the long axis, found from the volume, snapped to X, Y or Z within 5 degrees"
            } else {
                "the axis given in the setup"
            },
            f(&b["length_mm"]),
            f(&b["span_mm"])
        ));
        o.push(format!(
            "  cut into sections at {} stations; section {:.2} mm, length / section {:.1}.",
            b["stations"].as_array().map_or(0, Vec::len),
            f(&b["section_mm"]),
            f(&b["ratio"])
        ));
        match b["case"].as_str() {
            Some("cantilever") => o.push("  One support: a cantilever, clamped there.".into()),
            Some("clamped_clamped") => o.push(
                "  Two supports taken as clamped at both ends (M = F L / 8 at the ends and in the middle for a central load)."
                    .into(),
            ),
            _ => o.push(
                "  Two supports taken as simple supports (free to turn; M = F L / 4 for a central load)."
                    .into(),
            ),
        }
        let stations = b["stations"].as_array().cloned().unwrap_or_default();
        let s0 = stations.first().map_or(0.0, |x| f(&x["s"]));
        let weakest = b["weakest_station"].as_u64().unwrap_or(0) as usize;
        if let Some(st) = stations.get(weakest) {
            let (n, a) = (f(&st["axial_n"]), f(&st["area_mm2"]));
            let (mm, c, i) = (
                f(&st["moment_nmm"]),
                f(&st["c_bend_mm"]),
                f(&st["i_bend_mm4"]),
            );
            let bend = if i > 0.0 { mm * c / i } else { 0.0 };
            o.push(format!(
                "  Normal stress at the weakest station ({:.3} mm along the axis from the first end):",
                f(&st["s"]) - s0
            ));
            o.push("    sigma = N / A + M c / I".into());
            o.push(format!(
                "          = {n:.3} N / {a:.3} mm2 + {mm:.3} N mm x {c:.4} mm / {i:.4} mm4"
            ));
            o.push(format!(
                "          = {:.2} MPa + {bend:.2} MPa, largest at a corner: {:.2} MPa",
                f(&st["sigma_axial_mpa"]),
                f(&st["sigma_mpa"])
            ));
            o.push(
                "    (I about the axis of the moment, c the furthest corner from it; for a section that is not symmetric the program solves the general bending of the section, bending stress here "
                    .to_owned()
                    + &format!("{:.2} MPa)", f(&st["sigma_bending_mpa"])),
            );
            o.push(format!(
                "    Safety factor n = {strength_name} / sigma = {strength} / {:.2} = {}",
                f(&st["sigma_mpa"]),
                safety_text(&st["safety"])
            ));
        }
        o.push(
            "  Deflection: the curvature M / (E I) integrated twice along the axis (exact for a constant section and point loads;"
                .into(),
        );
        o.push(
            "  F L^3 / (3 E I) for a cantilever with an end load, F L^3 / (48 E I) on two simple supports, F L^3 / (192 E I) clamped at both ends)."
                .into(),
        );
        if let Some(cc) = b["end_couples_nmm"].as_array() {
            let mag = |v: &Value| (f(&v[0]).powi(2) + f(&v[1]).powi(2) + f(&v[2]).powi(2)).sqrt();
            o.push(format!(
                "  The clamps take couples of {:.2} N mm and {:.2} N mm (worked out so that the beam does not turn at either end).",
                mag(&cc[0]),
                mag(&cc[1])
            ));
        }
        if b["buckling"].is_object() {
            let k = &b["buckling"];
            o.push("  Euler buckling:".into());
            o.push("    Pcr = pi^2 E I_min / (K L)^2".into());
            o.push(format!(
                "        = pi^2 x {} MPa x {:.3} mm4 / ({} x {:.2} mm)^2 = {:.1} N",
                f(&m["youngs_modulus_mpa"]),
                f(&k["i_min_mm4"]),
                f(&k["k"]),
                f(&k["length_mm"]),
                f(&k["p_cr_n"])
            ));
            o.push(format!(
                "    n = Pcr / P = {:.1} / {:.1} = {} (K {})",
                f(&k["p_cr_n"]),
                f(&k["compression_n"]),
                safety_text(&k["safety"]),
                if opts["buckling_k"].is_null() {
                    "follows the case: 2 cantilever, 1 pinned ends, 0.5 clamped ends"
                } else {
                    "given in the setup"
                }
            ));
        } else {
            o.push("  Euler buckling: nothing pushes along the beam, so it is not checked.".into());
        }
        o.push(
            "  Sharp inside corners: Kt = 1 + 2 sqrt(t / r), at most 3 (rough); thin walls: listed, no safety factor."
                .into(),
        );
        o.push(String::new());
        // the results
        o.push("Results".into());
        o.push("-------".into());
        let wl = &r["weakest"]["location"];
        o.push(format!(
            "  Smallest safety factor: {} ({}) at {}",
            safety_text(&r["min_safety"]),
            r["weakest"]["kind"].as_str().unwrap_or("beam"),
            at3(wl)
        ));
        o.push(format!(
            "  Largest stress:         {:.2} MPa",
            f(&b["max_sigma_mpa"])
        ));
        o.push(format!(
            "  Largest deflection:     {} mm at {}",
            sig(f(&b["max_deflection_mm"]), 3),
            at3(&b["max_deflection_at"])
        ));
        if b["buckling"].is_object() {
            o.push(format!(
                "  Buckling:               load {:.1} N against {:.1} N in compression, safety factor {}",
                f(&b["buckling"]["p_cr_n"]),
                f(&b["buckling"]["compression_n"]),
                safety_text(&b["buckling"]["safety"])
            ));
        } else {
            o.push("  Buckling:               no compression".into());
        }
        o.push(String::new());
        o.push(
            "  Along the beam (x from the first end; every few stations, the weakest marked *):"
                .into(),
        );
        o.push(format!(
            "  {:>10} {:>11} {:>11} {:>13} {:>10} {:>8} {:>11}",
            "x mm", "A mm2", "N", "M N mm", "sigma MPa", "n", "defl. mm"
        ));
        let count = stations.len();
        let step = (count / 10).max(1);
        for (k, st) in stations.iter().enumerate() {
            if k % step != 0 && k != weakest && k + 1 != count {
                continue;
            }
            o.push(format!(
                "{} {:>10.3} {:>11.3} {:>11.3} {:>13.3} {:>10.3} {:>8} {:>11.5}",
                if k == weakest { " *" } else { "  " },
                f(&st["s"]) - s0,
                f(&st["area_mm2"]),
                f(&st["axial_n"]),
                f(&st["moment_nmm"]),
                f(&st["sigma_mpa"]),
                match st["safety"].as_f64() {
                    Some(n) if n > 1000.0 => "> 1000".into(),
                    Some(n) => format!("{n:.2}"),
                    None => "-".into(),
                },
                f(&st["deflection_mm"])
            ));
        }
    }
    let regions: Vec<String> = r["regions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|reg| match reg["kind"].as_str() {
            Some("notch") => Some(format!(
                "  Sharp inside corner at {}: Kt about {:.2}, safety factor {}{}",
                at3(&reg["location"]),
                f(&reg["kt"]),
                safety_text(&reg["safety"]),
                if reg["counts"] == json!(true) {
                    ""
                } else {
                    " (for fatigue; not in the status)"
                }
            )),
            Some("thin_wall") => Some(format!(
                "  Thin wall: {:.2} mm at {} (limit {} mm)",
                f(&reg["thinnest_mm"]),
                at3(&reg["location"]),
                f(&reg["limit_mm"])
            )),
            _ => None,
        })
        .collect();
    if !regions.is_empty() {
        o.push(String::new());
        o.extend(regions);
    }
    o.push(String::new());
    o.push("Warnings".into());
    o.push("--------".into());
    let warnings: Vec<&str> = r["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    if warnings.is_empty() {
        o.push("  None.".into());
    }
    for w in warnings {
        o.push(format!("  - {w}"));
    }
    o.push(String::new());
    o.push(format!(
        "Status: {} (ok: 2 or more; marginal: below 2; weak: below 1.2; fails: below 1)",
        r["status"].as_str().unwrap_or("?")
    ));
    o.push(String::new());
    o.push(line.clone());
    o.push(format!("*** {DISCLAIMER} ***"));
    o.push(line);
    o.join("\n") + "\n"
}

/// The method and the results of a finite element check, for the text report.
fn fem_sections(o: &mut Vec<String>, r: &Value, strength: f64, strength_name: &str) {
    let fe = &r["fem"];
    let q = &fe["quality"];
    o.push("Method".into());
    o.push("------".into());
    let together = r["all_bodies"] == json!(true);
    o.push(format!(
        "  Linear static finite element analysis: the {} meshed into {} 10-node tetrahedra ({} nodes,",
        if together {
            "bodies (each on its own)"
        } else {
            "body"
        },
        fe["elements"],
        fe["nodes"]
    ));
    o.push(format!(
        "  element size {:.3} mm, {}; the limit is {} nodes). Mesh quality: {}.",
        f(&fe["maxh_mm"]),
        fe["mesher"].as_str().unwrap_or("?"),
        fe["node_limit"],
        q["verdict"].as_str().unwrap_or("?")
    ));
    o.push(format!("  {}", q["message"].as_str().unwrap_or("")));
    o.push(format!(
        "  Volume of the mesh {:.3} mm3 against the solid's {:.3} mm3 ({:+.4} %; refused beyond 1 %).",
        f(&fe["mesh_volume_mm3"]),
        f(&fe["solid_volume_mm3"]),
        100.0 * f(&fe["volume_error"])
    ));
    o.push("  A fixed face holds every displacement of its nodes; a pinned face holds the two in its own plane".into());
    o.push("  (and the one along its normal at its middle node), so it may turn. A force on a face is spread".into());
    o.push("  evenly over it (F / A), a pressure pushes square to the face, a couple is spread over the face's".into());
    o.push("  nodes, gravity is the weight of each element.".into());
    o.push("  Solved K u = f; stress sigma = D B u in each element, averaged over the elements at each node;".into());
    o.push("    von Mises sigma_v = sqrt(((sx - sy)^2 + (sy - sz)^2 + (sz - sx)^2) / 2 + 3 (txy^2 + tyz^2 + tzx^2))".into());
    o.push(format!(
        "    Safety factor n = {strength_name} / sigma_v = {strength} / {:.2} = {}",
        f(&r["regions"][0]["sigma_mpa"]),
        safety_text(&r["min_safety"])
    ));
    if together {
        let c = &fe["contact"];
        o.push(format!(
            "  The bodies are joined where they touch ({} contact): stiff springs of {} N/mm3 per unit area",
            c["kind"].as_str().unwrap_or("?"),
            sig(f(&c["penalty_n_per_mm3"]), 3)
        ));
        o.push("  (1000 E / h) at the integration points of the touching faces; bonded ties every direction,".into());
        o.push("  frictionless only the one across the faces and only while they press (solved again until".into());
        if c["friction"].is_number() {
            o.push("  [friction: as frictionless, and along the faces each slave face sticks (springs) while its force".into());
            o.push(format!(
                "  is below mu N, else slips with mu N (mu = {}, N the force pressing it; one load step, small sliding)]",
                sig(f(&c["friction"]), 3)
            ));
        }
        o.push(format!(
            "  no place changes: {} pass(es){}).",
            c["passes"],
            if c["settled"] == json!(false) {
                ", not settled"
            } else {
                ""
            }
        ));
        if c["close_gaps"] == json!(true) {
            o.push(format!(
                "  Faces up to {} mm apart count too: each place starts from its gap and presses only once the",
                f(&c["max_gap_mm"])
            ));
            o.push("  load has closed it (small displacements: the places and directions of the start are kept).".into());
        }
        if c["stabilise_n_per_mm3"].is_number() {
            o.push(format!(
                "  Weak stabilising springs of {} N/mm3 per unit area along the faces (1e-6 E / D, D the size of",
                sig(f(&c["stabilise_n_per_mm3"]), 3)
            ));
            o.push("  the bodies) hold a body that would otherwise slide or turn freely along a frictionless contact.".into());
        }
        for p in c["pairs"].as_array().into_iter().flatten() {
            o.push(format!(
                "    {} on {}: touching area {:.2} mm2, force through the joint {} N",
                p["bodies"][1].as_str().unwrap_or("?"),
                p["bodies"][0].as_str().unwrap_or("?"),
                f(&p["area_mm2"]),
                at3(&p["force_n"])
            ));
            if p["start_gap_mm"].is_array() {
                o.push(format!(
                    "      gap at the start {} to {} mm; {} of {} places pressing ({} of them after closing a gap)",
                    sig(f(&p["start_gap_mm"][0]), 3),
                    sig(f(&p["start_gap_mm"][1]), 3),
                    p["pressing_points"],
                    p["points"],
                    p["closed_points"]
                ));
            }
            if p["stabilising_force_n"].is_array() {
                o.push(format!(
                    "      the stabilising springs pass {} N",
                    at3(&p["stabilising_force_n"])
                ));
            }
            if p["friction_force_n"].is_array() {
                o.push(format!(
                    "      friction: {} places stick, {} slip; friction carries {} N, limit mu N = {} N",
                    p["sticking_points"],
                    p["slipping_points"],
                    at3(&p["friction_force_n"]),
                    sig(f(&p["friction_limit_n"]), 4)
                ));
            }
        }
    }
    o.push("  The stress at a fully held face or at a sharp inside corner grows as the mesh gets finer: it has".into());
    o.push(if together {
        "  no exact value there. Linear elasticity only (friction only where the contact is friction), no plastic flow, small deflections.".into()
    } else {
        "  no exact value there. Linear elasticity only: no contact, no plastic flow, small deflections.".into()
    });
    o.push(String::new());
    o.push("Results".into());
    o.push("-------".into());
    o.push(format!(
        "  Smallest safety factor: {} (von Mises) at {}",
        safety_text(&r["min_safety"]),
        at3(&r["weakest"]["location"])
    ));
    o.push(format!(
        "  Largest von Mises stress: {:.2} MPa at {} (at the nodes, indicative)",
        f(&fe["max_von_mises_mpa"]),
        at3(&fe["max_von_mises_at"])
    ));
    if fe["max_von_mises_away_from_held_at"].is_array() {
        o.push(format!(
            "  Away from the held faces: {:.2} MPa at {}",
            f(&fe["max_von_mises_away_from_held_mpa"]),
            at3(&fe["max_von_mises_away_from_held_at"])
        ));
    }
    o.push(format!(
        "  Largest deflection:     {} mm at {}",
        sig(f(&r["max_deflection"]["mm"]), 3),
        at3(&r["max_deflection"]["location"])
    ));
    o.push(format!(
        "  Loads {} N; reactions {} N; strain energy {:.4} N mm",
        at3(&fe["load_total_n"]),
        at3(&fe["reaction_total_n"]),
        f(&fe["strain_energy_nmm"])
    ));
    if together {
        for b in fe["bodies"].as_array().into_iter().flatten() {
            o.push(format!(
                "  {} ({}): largest von Mises {:.2} MPa, smallest safety factor {}, largest displacement {} mm",
                b["name"].as_str().unwrap_or("?"),
                b["material"].as_str().unwrap_or("?"),
                f(&b["max_von_mises_mpa"]),
                safety_text(&b["min_safety"]),
                sig(f(&b["max_displacement_mm"]), 3)
            ));
        }
    }
    if r["beam"].is_object() {
        o.push(format!(
            "  For comparison, the beam check: largest stress {:.2} MPa, largest deflection {} mm.",
            f(&r["beam"]["max_sigma_mpa"]),
            sig(f(&r["beam"]["max_deflection_mm"]), 3)
        ));
    }
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn pen(width: f64, colour: &str) -> Pen {
    Pen {
        width,
        colour: colour.to_owned(),
        dash: Vec::new(),
    }
}

fn text_item(text: &str, at: (f64, f64), height: f64, bold: bool, colour: &str) -> Item {
    Item::Text {
        text: text.to_owned(),
        at,
        height,
        bold,
        align: "left".to_owned(),
        colour: colour.to_owned(),
    }
}

/// Cut a text to fit `width` mm at a capital height of `height`.
fn fit(text: &str, width: f64, height: f64, bold: bool) -> String {
    if sf_drawing::text_width(text, height, bold) <= width {
        return text.to_owned();
    }
    let mut t: String = text.to_owned();
    while !t.is_empty() && sf_drawing::text_width(&format!("{t}..."), height, bold) > width {
        t.pop();
    }
    format!("{t}...")
}

/// The picture of the report as a drawing sheet: the part in an isometric view painted with
/// its safety factor (from the check's overlay), the weakest place marked, the scale, the main
/// numbers and the disclaimer at the top and the bottom.
pub fn sheet(r: &Value, ctx: &Context) -> Scene {
    let (w, h) = PAGE_MM;
    let mut items: Vec<Item> = vec![Item::FillRect {
        a: (0.0, 0.0),
        b: (w, h),
        colour: "#ffffff".into(),
    }];
    let red = "#c0282d";
    let ink = "#202020";
    // the top: the title and the disclaimer
    items.push(text_item(
        &fit(
            &format!(
                "Stress check: {} / {}",
                ctx.doc_name,
                r["body"].as_str().unwrap_or("?")
            ),
            w - 16.0,
            4.5,
            true,
        ),
        (8.0, h - 11.0),
        4.5,
        true,
        ink,
    ));
    items.push(text_item(
        &format!("{DISCLAIMER}."),
        (8.0, h - 19.0),
        4.0,
        true,
        red,
    ));
    // the part
    let (ax0, ay0, ax1, ay1) = (8.0, 34.0, 188.0, h - 26.0);
    items.push(Item::Rect {
        a: (ax0, ay0),
        b: (ax1, ay1),
        pen: pen(0.3, "#b0b0b0"),
        brush: Some("#f4f4f4".into()),
    });
    let o = &r["overlay"];
    let positions: Vec<[f64; 3]> = o["positions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| [f(&p[0]), f(&p[1]), f(&p[2])])
        .collect();
    let safety: Vec<Option<f64>> = o["safety"]
        .as_array()
        .into_iter()
        .flatten()
        .map(Value::as_f64)
        .collect();
    let tris: Vec<[usize; 3]> = o["triangles"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| {
            Some([
                t[0].as_u64()? as usize,
                t[1].as_u64()? as usize,
                t[2].as_u64()? as usize,
            ])
        })
        .filter(|t| t.iter().all(|k| *k < positions.len()))
        .collect();
    // looking from +X, -Y and above (as the window does), Z up
    let s3 = 3f64.sqrt();
    let view = [-1.0 / s3, 1.0 / s3, -1.0 / s3]; // from the eye into the scene
    let s2 = 2f64.sqrt();
    let right = [1.0 / s2, 1.0 / s2, 0.0];
    let up = [
        right[1] * view[2] - right[2] * view[1],
        right[2] * view[0] - right[0] * view[2],
        right[0] * view[1] - right[1] * view[0],
    ];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let proj: Vec<(f64, f64)> = positions
        .iter()
        .map(|p| (dot(*p, right), dot(*p, up)))
        .collect();
    let (mut lo, mut hi) = (
        (f64::INFINITY, f64::INFINITY),
        (f64::NEG_INFINITY, f64::NEG_INFINITY),
    );
    for p in &proj {
        lo = (lo.0.min(p.0), lo.1.min(p.1));
        hi = (hi.0.max(p.0), hi.1.max(p.1));
    }
    let margin = 8.0;
    let (bw, bh) = ((hi.0 - lo.0).max(1e-9), (hi.1 - lo.1).max(1e-9));
    let k = ((ax1 - ax0 - 2.0 * margin) / bw).min((ay1 - ay0 - 2.0 * margin) / bh);
    let (cx, cy) = (0.5 * (ax0 + ax1), 0.5 * (ay0 + ay1));
    let (mx, my) = (0.5 * (lo.0 + hi.0), 0.5 * (lo.1 + hi.1));
    let to_sheet = |p: (f64, f64)| (cx + (p.0 - mx) * k, cy + (p.1 - my) * k);
    let mut faces: Vec<(f64, [usize; 3], f64)> = Vec::new(); // depth, corners, light
    for t in &tris {
        let [a, b, c] = t.map(|i| positions[i]);
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let len = dot(n, n).sqrt();
        if len <= 0.0 || dot(n, view) >= 0.0 {
            continue; // turned away from the eye
        }
        let light = 0.55 + 0.45 * (-dot(n, view) / len);
        let depth = (dot(a, view) + dot(b, view) + dot(c, view)) / 3.0;
        faces.push((depth, *t, light));
    }
    faces.sort_by(|x, y| y.0.total_cmp(&x.0));
    // the stress over strength (1 / n) is linear over a triangle where the stress is, so a long
    // triangle is cut into small ones, each painted with 1 / n at its middle
    let ratio = |i: usize| match safety.get(i).copied().flatten() {
        Some(n) if n > 0.0 => 1.0 / n,
        Some(_) => f64::INFINITY,
        None => 0.0,
    };
    let budget = (MAX_PIECES / faces.len().max(1)).max(1);
    for (_, t, light) in &faces {
        let pts: Vec<(f64, f64)> = t.iter().map(|i| to_sheet(proj[*i])).collect();
        let r = t.map(ratio);
        let longest = (0..3)
            .map(|e| {
                let (a, b) = (pts[e], pts[(e + 1) % 3]);
                ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
            })
            .fold(0.0, f64::max);
        let spread = r.iter().fold(0.0_f64, |m, x| m.max(*x))
            - r.iter().fold(f64::INFINITY, |m, x| m.min(*x));
        let mut k = if spread > 1e-3 && spread.is_finite() {
            (longest / PIECE_MM).ceil().clamp(1.0, 40.0) as usize
        } else {
            1
        };
        while k > 1 && k * k > budget {
            k -= 1;
        }
        let at = |i: usize, j: usize| -> ((f64, f64), f64) {
            let (a, b) = (i as f64 / k as f64, j as f64 / k as f64);
            let c = 1.0 - a - b;
            (
                (
                    c * pts[0].0 + a * pts[1].0 + b * pts[2].0,
                    c * pts[0].1 + a * pts[1].1 + b * pts[2].1,
                ),
                c * r[0] + a * r[1] + b * r[2],
            )
        };
        let mut paint = |corners: [((f64, f64), f64); 3]| {
            let mean = (corners[0].1 + corners[1].1 + corners[2].1) / 3.0;
            let n = if mean > 0.0 { Some(1.0 / mean) } else { None };
            let c =
                safety_colour(n).map(|x| (f64::from(x) * light).round().clamp(0.0, 255.0) as u8);
            items.push(Item::Polygon {
                points: corners.iter().map(|x| x.0).collect(),
                pen: pen(0.12, &hex(c)),
                brush: Some(hex(c)),
            });
        };
        for i in 0..k {
            for j in 0..k - i {
                paint([at(i, j), at(i + 1, j), at(i, j + 1)]);
                if i + j + 1 < k {
                    paint([at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
                }
            }
        }
    }
    // the weakest place
    let wl = &r["weakest"]["location"];
    if let (Some(x), Some(y), Some(z)) = (wl[0].as_f64(), wl[1].as_f64(), wl[2].as_f64())
        && !faces.is_empty()
    {
        let p = to_sheet((dot([x, y, z], right), dot([x, y, z], up)));
        items.push(Item::Ellipse {
            centre: p,
            rx: 2.2,
            ry: 2.2,
            pen: pen(0.7, "#000000"),
            brush: None,
        });
        items.push(text_item(
            "min",
            (p.0 + 3.0, p.1 + 2.5),
            3.0,
            true,
            "#000000",
        ));
    }
    // the largest deflection
    let dl = &r["max_deflection"]["location"];
    if let (Some(x), Some(y), Some(z), Some(mm)) = (
        dl[0].as_f64(),
        dl[1].as_f64(),
        dl[2].as_f64(),
        r["max_deflection"]["mm"].as_f64(),
    ) && !faces.is_empty()
    {
        let p = to_sheet((dot([x, y, z], right), dot([x, y, z], up)));
        items.push(Item::Rect {
            a: (p.0 - 1.8, p.1 - 1.8),
            b: (p.0 + 1.8, p.1 + 1.8),
            pen: pen(0.6, "#1f3fa0"),
            brush: None,
        });
        items.push(text_item(
            &max_deflection_label(mm),
            (p.0 + 3.0, p.1 - 5.0),
            3.0,
            true,
            "#1f3fa0",
        ));
    }
    // the scale
    let (lx0, lx1, ly0, ly1) = (8.0, 188.0, 18.0, 24.0);
    items.push(text_item(
        "Safety factor (strength / stress): red at 1 or less (it yields), green at 3 or more",
        (lx0, ly1 + 3.0),
        2.8,
        true,
        ink,
    ));
    let (n0, n1) = (0.8, 3.2);
    let steps = 60;
    let xs = |n: f64| lx0 + (lx1 - lx0) * (n - n0) / (n1 - n0);
    for i in 0..steps {
        let na = n0 + (n1 - n0) * f64::from(i) / f64::from(steps);
        let nb = n0 + (n1 - n0) * f64::from(i + 1) / f64::from(steps);
        let c = hex(safety_colour(Some(0.5 * (na + nb))));
        items.push(Item::FillRect {
            a: (xs(na), ly0),
            b: (xs(nb) + 0.05, ly1),
            colour: c,
        });
    }
    for (n, label) in [(1.0, "1"), (1.2, "1.2"), (2.0, "2"), (3.0, "3")] {
        items.push(Item::Line {
            a: (xs(n), ly0 - 1.0),
            b: (xs(n), ly1),
            pen: pen(0.3, ink),
        });
        let half = 0.5 * sf_drawing::text_width(label, 2.4, false);
        items.push(text_item(label, (xs(n) - half, ly0 - 4.5), 2.4, false, ink));
    }
    // the numbers
    let m = &r["material"];
    let b = &r["beam"];
    let fem = r["method"] == json!("fem");
    let mut lines: Vec<(String, bool, &str)> = vec![
        (format!("Document: {}", ctx.doc_name), false, ink),
        (
            format!("Body: {}", r["body"].as_str().unwrap_or("?")),
            false,
            ink,
        ),
        (format!("Date: {}", ctx.date), false, ink),
        (
            format!("Material: {}", m["name"].as_str().unwrap_or("?")),
            false,
            ink,
        ),
        (
            format!(
                "E {} MPa, yield {} MPa",
                f(&m["youngs_modulus_mpa"]),
                f(&m["yield_strength_mpa"])
            ),
            false,
            ink,
        ),
        (String::new(), false, ink),
        (
            format!("Status: {}", r["status"].as_str().unwrap_or("?")),
            true,
            match r["status"].as_str() {
                Some("ok") => "#2e8b3e",
                Some("marginal") => "#a07800",
                _ => red,
            },
        ),
        (
            format!(
                "Smallest safety factor {} ({})",
                safety_text(&r["min_safety"]),
                r["weakest"]["kind"].as_str().unwrap_or("beam")
            ),
            false,
            ink,
        ),
        (
            if fem {
                format!(
                    "Largest von Mises stress {:.2} MPa",
                    f(&r["fem"]["max_von_mises_mpa"])
                )
            } else {
                format!("Largest stress {:.2} MPa", f(&b["max_sigma_mpa"]))
            },
            false,
            ink,
        ),
        (
            format!(
                "Largest deflection {} mm",
                sig(f(&r["max_deflection"]["mm"]), 3)
            ),
            false,
            ink,
        ),
        (
            if fem {
                format!(
                    "Finite elements: {} T10, {} nodes",
                    r["fem"]["elements"], r["fem"]["nodes"]
                )
            } else if b["buckling"].is_object() {
                format!(
                    "Buckling safety factor {} (K {})",
                    safety_text(&b["buckling"]["safety"]),
                    f(&b["buckling"]["k"])
                )
            } else {
                "Buckling: no compression".to_owned()
            },
            false,
            ink,
        ),
        (
            if fem {
                format!("Element size {:.2} mm", f(&r["fem"]["maxh_mm"]))
            } else {
                format!(
                    "{}, span {:.1} mm",
                    b["case"].as_str().unwrap_or("").replace('_', " "),
                    f(&b["span_mm"])
                )
            },
            false,
            ink,
        ),
        (String::new(), false, ink),
    ];
    if unreliable(r) {
        // lines 7..12 are the safety factor, the stress, the deflection and the method's own
        lines[6].0 = "Status: no reliable value".to_owned();
        let words = [
            "No reliable value: the body is not",
            "slender and the finite element",
            "analysis could not be made.",
        ];
        lines.splice(
            7..12,
            words.map(|w| (w.to_owned(), w.starts_with("No"), red)),
        );
    }
    for t in ctx.supports.iter().chain(&ctx.loads) {
        lines.push((t.clone(), false, ink));
    }
    let n_warn = r["warnings"].as_array().map_or(0, Vec::len);
    if n_warn > 0 {
        lines.push((
            format!("{n_warn} warning(s): see the text report"),
            false,
            red,
        ));
    }
    let (tx, mut ty) = (196.0, ay1 - 6.0);
    for (t, bold, colour) in lines {
        if ty < ay0 {
            break;
        }
        if !t.is_empty() {
            items.push(text_item(
                &fit(&t, w - tx - 6.0, 2.8, bold),
                (tx, ty),
                2.8,
                bold,
                colour,
            ));
        }
        ty -= 6.0;
    }
    // the bottom: the disclaimer again
    items.push(text_item(
        &if r["method"] == json!("fem") {
            format!("{DISCLAIMER}. Linear finite element analysis on a mesh of the part.")
        } else {
            format!(
                "{DISCLAIMER}. Hand-book beam theory on a simplified model, not a finite element analysis."
            )
        },
        (8.0, 6.0),
        3.0,
        true,
        red,
    ));
    Scene {
        width: w,
        height: h,
        items,
    }
}

/// The words of the largest-deflection marker: `max deflection 0.762 mm`.
pub fn max_deflection_label(mm: f64) -> String {
    format!("max deflection {} mm", sig(mm, 3))
}

/// The picture as PNG bytes (`PNG_WIDTH` x `PNG_HEIGHT`).
pub fn png(r: &Value, ctx: &Context) -> Result<Vec<u8>, String> {
    sf_drawing::to_png(&sheet(r, ctx), DPI)
}

/// Where a report goes when no path is given: the document's own folder (when it is inside
/// the project folder, or there is none), else the project folder, else a `Norse ParaCAD` folder in
/// the temporary folder. Never the home folder itself.
pub fn default_folder(doc_path: Option<&Path>, project: Option<&Path>, temp: &Path) -> PathBuf {
    let inside = |p: &Path| project.is_none_or(|pr| p.starts_with(pr));
    if let Some(folder) = doc_path.and_then(Path::parent)
        && !folder.as_os_str().is_empty()
        && inside(folder)
    {
        return folder.to_path_buf();
    }
    match project {
        Some(p) => p.to_path_buf(),
        None => temp.join("Norse ParaCAD"),
    }
}

/// The two files of a report for a path as given (`report`, `report.txt` or `report.png`):
/// the text and the picture side by side, with the same name.
pub fn paths_for(path: &Path) -> (PathBuf, PathBuf) {
    let stem = match path.extension().and_then(|e| e.to_str()) {
        Some(e) if e.eq_ignore_ascii_case("txt") || e.eq_ignore_ascii_case("png") => {
            path.with_extension("")
        }
        _ => path.to_path_buf(),
    };
    let with = |ext: &str| {
        let mut s = stem.clone().into_os_string();
        s.push(".");
        s.push(ext);
        PathBuf::from(s)
    };
    (with("txt"), with("png"))
}

fn io_error(path: &Path, e: impl std::fmt::Display) -> CommandError {
    CommandError::new(
        "write_failed",
        format!("{} could not be written: {e}", path.display()),
    )
}

/// What a report checks: one body (`body`, else as analysis.check chooses) or all the bodies
/// together, by `method` (else the setup's).
#[derive(Debug, Clone, Default)]
pub struct Which {
    pub body: Option<String>,
    pub all_bodies: bool,
    pub method: Option<crate::setup::Method>,
}

/// Run the check (with its colour map) and write the report: `<path>.txt` and `<path>.png`.
pub fn write(
    s: &mut Session,
    doc: Option<&str>,
    which: Which,
    path: Option<&str>,
    overwrite: bool,
) -> Result<Value, CommandError> {
    let id = sf_part::commands::part_id(s, doc)?;
    let job = sf_core::progress::start(s, "analysis.report");
    let r = check::run(
        s,
        Some(&id),
        &Ask {
            body: which.body,
            overlay: true,
            method: which.method,
            all_bodies: which.all_bodies,
            without_loads: false,
        },
        &job,
    )?;
    let (doc_path, setup) = {
        let (_, entry) = s.entry(Some(&id))?;
        (entry.path.clone(), Setup::read(&entry.doc)?)
    };
    let target = match path {
        Some(p) => s.resolve_path(p, true)?,
        None => {
            let folder = default_folder(
                doc_path.as_deref(),
                s.project_dir.as_deref(),
                &std::env::temp_dir(),
            );
            let stem = doc_path
                .as_deref()
                .and_then(Path::file_stem)
                .map_or_else(|| id.clone(), |x| x.to_string_lossy().into_owned());
            folder.join(format!("{stem}-stress-report"))
        }
    };
    let (txt, png_path) = paths_for(&target);
    if !overwrite {
        for p in [&txt, &png_path] {
            if p.exists() {
                return Err(CommandError::new(
                    "file_exists",
                    format!("{} already exists.", p.display()),
                )
                .with_hint("Choose another name, or set overwrite: true."));
            }
        }
    }
    let listed = check::setup_json(s, &id, &setup);
    let words = |key: &str| -> Vec<String> {
        listed[key]
            .as_array()
            .into_iter()
            .flatten()
            .map(|x| {
                let t = x["text"].as_str().unwrap_or("").to_owned();
                match x["point"].as_array().or_else(|| x["near"].as_array()) {
                    Some(p) if p.len() == 3 => format!("{t} at {}", at3(&json!(p))),
                    _ => t,
                }
            })
            .collect()
    };
    let ctx = Context {
        doc_name: doc_path
            .as_deref()
            .and_then(Path::file_name)
            .map_or_else(|| id.clone(), |x| x.to_string_lossy().into_owned()),
        doc_id: id.clone(),
        date: sf_drawing::today(),
        supports: words("supports"),
        loads: words("loads"),
    };
    let body_text = text(&r, &ctx);
    job.report("Drawing the report", None, 1.0);
    let picture = png(&r, &ctx)
        .map_err(|e| CommandError::new("render_failed", format!("The picture failed: {e}")))?;
    // the last safe point: once the files are being written, the report is finished
    job.check()?;
    drop(job);
    if let Some(folder) = txt.parent() {
        std::fs::create_dir_all(folder).map_err(|e| io_error(folder, e))?;
    }
    std::fs::write(&txt, body_text.as_bytes()).map_err(|e| io_error(&txt, e))?;
    std::fs::write(&png_path, &picture).map_err(|e| io_error(&png_path, e))?;
    Ok(json!({
        "doc": id,
        "body": r["body"],
        "text_path": txt.display().to_string(),
        "png_path": png_path.display().to_string(),
        "png_size": [PNG_WIDTH, PNG_HEIGHT],
        "status": r["status"],
        "min_safety": r["min_safety"],
        "method": r["method"],
        "disclaimer": DISCLAIMER,
    }))
}
