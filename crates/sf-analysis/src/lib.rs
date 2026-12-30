//! The indicative stress check (F17.0 - F17.2): structural material data, the supports and
//! loads of a part kept in the document (`extra/analysis.json`), and a quick check by beam
//! theory, axial stress, Euler buckling, thin walls and sharp inside corners.
//!
//! Every result is **indicative, not a certification** ([`DISCLAIMER`]): either hand-book
//! engineering on a simplified model of the part (a prismatic beam along its long axis), or
//! (F17.5, [`fem`]) a linear static finite element analysis on 10-node tetrahedra meshed by the
//! optional Netgen library; `method` (`auto`, `beam`, `fem`) chooses.
//!
//! The pure parts have no geometry kernel in them and are tested on their own:
//! [`materials`] (the table), [`section`] (cross-section properties of a sliced triangle mesh,
//! by Green's theorem), [`beam`] (internal forces, stresses, deflection, buckling), [`notch`]
//! (sharp inside corners and their rough stress concentration factor) and [`geom`]. The
//! document store is [`setup`]; [`check`] takes the part's geometry from the rebuilt model and
//! runs the pure parts; [`commands`] registers the `analysis.*` commands (call
//! [`commands::register`] beside the other modules).

pub mod beam;
pub mod check;
pub mod commands;
pub mod dynamics;
pub mod fem;
pub mod geom;
pub mod inspect;
pub mod materials;
pub mod modal;
pub mod notch;
pub mod report;
pub mod section;
pub mod setup;
pub mod stackup;

/// What every result of the stress check says about itself: in the window, the tooltips, the
/// command answers (`disclaimer`) and any report.
pub const DISCLAIMER: &str = "Indicative result, not a certification";

/// The status of an answer that has no reliable value: the body is not slender (beam theory
/// does not fit) and the finite element analysis could not be made. The answer keeps the beam
/// data under `beam`, with `reliable: false`, but no safety factor, weakest place, deflection or
/// colour map.
pub const NO_RELIABLE_STATUS: &str = "no_reliable_value";

/// What the window, the markers and the reports say for such an answer.
pub const NO_RELIABLE_VALUE: &str =
    "No reliable value: the body is not slender and the finite element analysis could not be made";

/// A number with `digits` significant digits and no exponent (`0.0002` with 3 gives `0.000200`,
/// `123.456` gives `123`), so a small deflection is not shown as `0.000`. Not a number: `?`.
pub fn sig(x: f64, digits: usize) -> String {
    if !x.is_finite() {
        return if x.is_nan() {
            "?".to_owned()
        } else {
            format!("{x}")
        };
    }
    if x == 0.0 {
        return "0".to_owned();
    }
    let magnitude = x.abs().log10().floor() as i32;
    let places = (digits as i32 - 1 - magnitude).clamp(0, 12) as usize;
    format!("{x:.places$}")
}

/// The status of a safety factor: `ok` (2 or more), `marginal` (below 2), `weak` (below 1.2) or
/// `fails` (below 1). A factor that is not a number counts as `fails`.
pub fn status_of(safety: f64) -> &'static str {
    if safety.is_nan() || safety < 1.0 {
        "fails"
    } else if safety < 1.2 {
        "weak"
    } else if safety < 2.0 {
        "marginal"
    } else {
        "ok"
    }
}
