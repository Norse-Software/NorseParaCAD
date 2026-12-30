//! The commands of wave 6: `analysis.frequency` (natural frequencies and mode shapes of a beam
//! or frame model, or of a part treated as a beam along its long axis, [`crate::modal`]) and
//! `analysis.stackup` (a one-dimensional tolerance stack-up by worst case, root sum of squares
//! and Monte Carlo with a fixed seed, [`crate::stackup`]). Both are read-only and indicative,
//! not a certification. Registered by [`crate::commands::register`].

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;

use crate::DISCLAIMER;
use crate::check::{self, Ask, face_in, invalid};
use crate::geom::{V3, unit};
use crate::materials::{self, Structural};
use crate::modal::{
    self, FIXED, FrameModel, MaterialProps, Member, ModalResult, Options, PINNED, SectionProps,
    Spring,
};
use crate::section::{self, Frame};
use crate::setup::SupportKind;
use crate::stackup::{self, Contributor, Distribution, MonteCarlo, Stack};

const MODULE: &str = "analysis";

/// What the frequency answers say about the model behind them.
pub const FREQUENCY_NOTE: &str = "Indicative: Euler-Bernoulli beam elements (no shear deformation or rotary inertia, so short deep members and high modes come out a little high), rigid joints, no damping, no preload; torsion constants are formula estimates unless given.";

/// What the stack-up answers say about the statistics behind them.
pub const STACKUP_NOTE: &str = "Indicative: a linear chain of independent dimensions; a normal dimension's band is +- sigma_level standard deviations about its middle, a uniform one is even over its band. The worst case is the only bound; the statistical numbers are an estimate.";

/// The material of a frame member when none is named.
pub const DEFAULT_MATERIAL: &str = "Steel S235";

/// The number of pieces a part is cut into along its axis when not given.
pub const DEFAULT_PART_SEGMENTS: usize = 24;

fn r6(x: f64) -> Value {
    if !x.is_finite() {
        return Value::Null;
    }
    if x == 0.0 {
        return json!(0.0);
    }
    let mag = x.abs().log10().floor() as i32;
    let k = 10f64.powi(6 - mag);
    json!((x * k).round() / k)
}

// ---------------------------------------------------------------- frequency: input

/// A cross-section: a shape with its sizes (mm), or the properties themselves.
#[derive(Deserialize, JsonSchema, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct SectionInput {
    /// `rect` (b, h), `circle` (d), `tube` (d, t), `rect_tube` (b, h, t), `i_beam` (b, h, tf,
    /// tw) or `custom` (area, iy, iz, j). `b` is across the member sideways (local y), `h` along
    /// its `up` direction (local z). `custom` when left out.
    pub shape: Option<String>,
    pub b: Option<f64>,
    pub h: Option<f64>,
    pub d: Option<f64>,
    pub t: Option<f64>,
    pub tf: Option<f64>,
    pub tw: Option<f64>,
    /// mm^2 (custom).
    pub area: Option<f64>,
    /// mm^4, about local y: resists deflection along `up` (custom).
    pub iy: Option<f64>,
    /// mm^4, about local z: resists sideways deflection (custom).
    pub iz: Option<f64>,
    /// Torsion constant, mm^4. For `custom` when left out: estimated as for a solid section.
    pub j: Option<f64>,
}

#[derive(Deserialize, JsonSchema, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct MemberInput {
    /// The two node numbers (from 0) the member joins.
    pub nodes: [usize; 2],
    pub section: SectionInput,
    /// A name from analysis.materials (Steel S235 when left out).
    pub material: Option<String>,
    /// Young's modulus, MPa, over the material's.
    pub e_mpa: Option<f64>,
    /// Shear modulus, MPa, over the material's (else from E and Poisson's ratio).
    pub g_mpa: Option<f64>,
    /// Density, g/cm^3, over the material's.
    pub density_g_per_cm3: Option<f64>,
    /// The member's up direction (its local z, made square to it); global Z when left out
    /// (global Y for an upright member).
    pub up: Option<V3>,
    /// The number of finite elements this member is cut into, over `elements_per_member`.
    pub elements: Option<usize>,
}

#[derive(Deserialize, JsonSchema, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct SupportInput {
    pub node: usize,
    /// `fixed` (clamped: no movement, no turning; the default), `pinned` (held in place, free
    /// to turn) or `custom` (only what `hold` lists).
    pub kind: Option<String>,
    /// For `custom` (and added to the others): any of `x`, `y`, `z` (movement along) and
    /// `rx`, `ry`, `rz` (turning about), global axes.
    pub hold: Option<Vec<String>>,
}

#[derive(Deserialize, JsonSchema, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct SpringInput {
    pub node: usize,
    /// The direction of the spring.
    pub direction: V3,
    /// N/mm along the direction, or N mm/rad about it when `rotational`.
    pub stiffness: f64,
    /// A turning spring about `direction` (false when left out).
    pub rotational: Option<bool>,
}

#[derive(Deserialize, JsonSchema, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct MassInput {
    pub node: usize,
    pub kg: f64,
}

/// A beam or frame model.
#[derive(Deserialize, JsonSchema, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct FrameInput {
    /// Node positions, mm.
    pub nodes: Vec<V3>,
    pub members: Vec<MemberInput>,
    #[serde(default)]
    pub supports: Vec<SupportInput>,
    #[serde(default)]
    pub springs: Vec<SpringInput>,
    /// Point masses at nodes (a motor, a load carried).
    #[serde(default)]
    pub masses: Vec<MassInput>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FrequencyInput {
    /// A beam or frame model. When left out the part (`doc`, `body`) is treated as a beam along
    /// its long axis, held by the supports of its stress-check setup.
    pub frame: Option<FrameInput>,
    /// The part's document id (when no `frame`). The active document when left out.
    pub doc: Option<String>,
    /// The body of the part (when no `frame`), as analysis.check.
    pub body: Option<String>,
    /// How many of the lowest modes to give (6 when left out, 1 to 50).
    pub modes: Option<usize>,
    /// Elements per member of a frame (8 when left out, 1 to 200); for a part, the number of
    /// pieces along its axis (24 when left out, 4 to 200).
    pub elements_per_member: Option<usize>,
    /// Give the mode shapes (true when left out): per mesh node movement x, y, z and turning
    /// about x, y, z, scaled to a largest movement of 1.
    pub shapes: Option<bool>,
}

fn section_of(i: &SectionInput, what: &str) -> Result<SectionProps, CommandError> {
    let need = |v: Option<f64>, n: &str| -> Result<f64, CommandError> {
        match v {
            Some(x) if x.is_finite() && x > 0.0 => Ok(x),
            _ => Err(invalid(format!(
                "{what}: the section needs a positive `{n}`."
            ))),
        }
    };
    let shape = i.shape.as_deref().unwrap_or("custom");
    Ok(match shape {
        "rect" => SectionProps::rect(need(i.b, "b")?, need(i.h, "h")?),
        "circle" => SectionProps::circle(need(i.d, "d")?),
        "tube" => {
            let (d, t) = (need(i.d, "d")?, need(i.t, "t")?);
            if 2.0 * t >= d {
                return Err(invalid(format!(
                    "{what}: the tube wall is as thick as the tube."
                )));
            }
            SectionProps::tube(d, t)
        }
        "rect_tube" => {
            let (b, h, t) = (need(i.b, "b")?, need(i.h, "h")?, need(i.t, "t")?);
            if 2.0 * t >= b.min(h) {
                return Err(invalid(format!(
                    "{what}: the tube wall is as thick as the tube."
                )));
            }
            SectionProps::rect_tube(b, h, t)
        }
        "i_beam" => {
            let (b, h, tf, tw) = (
                need(i.b, "b")?,
                need(i.h, "h")?,
                need(i.tf, "tf")?,
                need(i.tw, "tw")?,
            );
            if 2.0 * tf >= h || tw >= b {
                return Err(invalid(format!(
                    "{what}: the flanges or the web do not fit the section."
                )));
            }
            SectionProps::i_beam(b, h, tf, tw)
        }
        "custom" => {
            let (a, iy, iz) = (need(i.area, "area")?, need(i.iy, "iy")?, need(i.iz, "iz")?);
            let mut s = SectionProps::solid_estimate(a, iy, iz);
            if let Some(j) = i.j {
                s.j = need(Some(j), "j")?;
            }
            s
        }
        other => {
            return Err(
                invalid(format!("{what}: `{other}` is not a section shape."))
                    .with_hint("Use rect, circle, tube, rect_tube, i_beam or custom."),
            );
        }
    })
}

fn structural(name: &str) -> Result<&'static Structural, CommandError> {
    materials::by_name(name).ok_or_else(|| {
        CommandError::new(
            "unknown_material",
            format!("`{name}` is not in the table of structural materials."),
        )
        .with_hint(format!("Choose one of: {}.", materials::names().join(", ")))
    })
}

fn hold_of(s: &SupportInput) -> Result<[bool; 6], CommandError> {
    let mut h = match s.kind.as_deref().unwrap_or("fixed") {
        "fixed" => FIXED,
        "pinned" => PINNED,
        "custom" => [false; 6],
        other => {
            return Err(invalid(format!(
                "Support on node {}: `{other}` is not a support kind.",
                s.node
            ))
            .with_hint("Use fixed, pinned or custom."));
        }
    };
    for w in s.hold.iter().flatten() {
        let k = ["x", "y", "z", "rx", "ry", "rz"]
            .iter()
            .position(|n| n == w)
            .ok_or_else(|| {
                invalid(format!(
                    "Support on node {}: `{w}` is not one of x, y, z, rx, ry, rz.",
                    s.node
                ))
            })?;
        h[k] = true;
    }
    Ok(h)
}

/// The model of a frame input.
pub fn frame_model(i: &FrameInput) -> Result<FrameModel, CommandError> {
    let mut members = Vec::new();
    for (k, m) in i.members.iter().enumerate() {
        let what = format!("Member {k}");
        let mat = structural(m.material.as_deref().unwrap_or(DEFAULT_MATERIAL))?;
        let e = m.e_mpa.unwrap_or(mat.youngs_modulus);
        let g = m
            .g_mpa
            .unwrap_or_else(|| e / (2.0 * (1.0 + mat.poisson_ratio)));
        members.push(Member {
            a: m.nodes[0],
            b: m.nodes[1],
            section: section_of(&m.section, &what)?,
            material: MaterialProps {
                e,
                g,
                density: m.density_g_per_cm3.unwrap_or(mat.density),
            },
            up: m.up,
            elements: m.elements,
        });
    }
    let mut restraints = Vec::new();
    for s in &i.supports {
        restraints.push((s.node, hold_of(s)?));
    }
    Ok(FrameModel {
        nodes: i.nodes.clone(),
        members,
        restraints,
        springs: i
            .springs
            .iter()
            .map(|s| Spring {
                node: s.node,
                rotational: s.rotational.unwrap_or(false),
                direction: s.direction,
                stiffness: s.stiffness,
            })
            .collect(),
        masses: i.masses.iter().map(|m| (m.node, m.kg)).collect(),
    })
}

// ---------------------------------------------------------------- frequency: a part as a beam

/// The beam model of a part's body: cut into `segments` pieces along its axis (the setup's axis,
/// else its long axis), each a member with the section at its middle (area and second moments
/// from the sliced mesh, torsion constant as for a solid section), the material of the body, and
/// the stress-check supports at the nearest nodes (`fixed` clamps; `pinned` holds the place and
/// the twist about the axis). Also what the answer says about it.
pub fn part_model(
    s: &mut Session,
    doc: Option<&str>,
    body: Option<String>,
    segments: usize,
) -> Result<(FrameModel, Value, Vec<String>), CommandError> {
    let ask = Ask {
        body,
        without_loads: true,
        ..Ask::default()
    };
    let c = check::prepare(s, doc, &ask)?;
    let mut warnings = c.warnings.clone();
    let (auto_axis, _vol, centroid) = crate::geom::long_axis(&c.tris)
        .ok_or_else(|| CommandError::new("no_volume", "The body has no volume."))?;
    let axis = match c.setup.options.axis {
        Some(a) => unit(a).ok_or_else(|| invalid("The axis of the setup has no length."))?,
        None => crate::geom::snap_axis(auto_axis, check::SNAP_DEG),
    };
    let (u, v) = crate::geom::frame_round(axis);
    let frame = Frame {
        origin: centroid,
        axis,
        u,
        v,
    };
    let alongs: Vec<f64> = c.tris.iter().flatten().map(|p| frame.along(*p)).collect();
    let smin = alongs.iter().copied().fold(f64::INFINITY, f64::min);
    let smax = alongs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let length = smax - smin;
    if !(length.is_finite() && length > 0.0) {
        return Err(CommandError::new(
            "no_volume",
            "The body has no length along its axis.",
        ));
    }
    let n = segments.clamp(4, 200);
    let mut sections = Vec::with_capacity(n);
    for k in 0..n {
        let sm = smin + length * (k as f64 + 0.5) / n as f64;
        let sec = section::properties(&section::slice(&c.tris, &frame, sm)).ok_or_else(|| {
            CommandError::new(
                "no_sections",
                "The body could not be cut into sections along its axis.",
            )
            .with_hint("The mesh of the body may be open; check the part with part.rebuild.")
        })?;
        sections.push(sec);
    }
    let size = sections.iter().map(|x| x.size()).fold(0.0, f64::max);
    let ratio = if size > 0.0 { length / size } else { 0.0 };
    if ratio < 6.0 {
        warnings.push(format!(
            "The body is not slender (length {length:.1} mm is {ratio:.1} times its section of {size:.1} mm): a beam model of it is rough, and shear (left out) lowers the real frequencies."
        ));
    }
    if sections
        .iter()
        .any(|x| x.iuv.abs() > 0.02 * (x.iuu * x.ivv).sqrt())
    {
        warnings.push(
            "The section is not symmetric about the axes across the beam: bending in the two directions is coupled in reality and treated apart here."
                .to_owned(),
        );
    }
    warnings.push(
        "The torsion constant is estimated as for a solid section: torsion modes of hollow or open sections are rough."
            .to_owned(),
    );
    // nodes on the line of the section centroids
    let mut nodes: Vec<V3> = Vec::with_capacity(n + 1);
    for k in 0..=n {
        let s_k = smin + length * k as f64 / n as f64;
        let cen = match k {
            0 => sections[0].centroid,
            _ if k == n => sections[n - 1].centroid,
            _ => {
                let (a, b) = (sections[k - 1].centroid, sections[k].centroid);
                [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])]
            }
        };
        nodes.push(frame.point(s_k, cen));
    }
    let mat = c.mat;
    let props = MaterialProps {
        e: mat.youngs_modulus,
        g: mat.shear_modulus(),
        density: mat.density,
    };
    let members: Vec<Member> = sections
        .iter()
        .enumerate()
        .map(|(k, sec)| Member {
            a: k,
            b: k + 1,
            section: SectionProps::solid_estimate(sec.area, sec.ivv, sec.iuu),
            material: props,
            up: Some(v),
            elements: Some(1),
        })
        .collect();
    let mut restraints = Vec::new();
    let mut springs = Vec::new();
    let mut held = Vec::new();
    for k in &c.used_supports {
        let sp = &c.setup.supports[*k];
        let g = face_in(
            &c.faces,
            c.face_start,
            &c.body.name,
            c.res.supports[*k].unwrap_or(usize::MAX),
            &format!("Support {}", sp.id),
        )?;
        let at = frame.along(g.centroid);
        let node = (((at - smin) / length * n as f64).round().max(0.0) as usize).min(n);
        match sp.kind {
            SupportKind::Fixed => restraints.push((node, FIXED)),
            SupportKind::Pinned => {
                restraints.push((node, PINNED));
                let m = &members[node.min(n - 1)];
                springs.push(Spring {
                    node,
                    rotational: true,
                    direction: axis,
                    stiffness: 1e4 * m.material.g * m.section.j * n as f64 / length,
                });
            }
        }
        held.push(json!({
            "id": sp.id,
            "kind": match sp.kind { SupportKind::Fixed => "fixed", SupportKind::Pinned => "pinned" },
            "node": node,
            "at_mm": r6(at - smin),
        }));
    }
    let info = json!({
        "body": c.body.name,
        "material": mat.name,
        "youngs_modulus_mpa": mat.youngs_modulus,
        "density_g_per_cm3": mat.density,
        "axis": axis,
        "length_mm": r6(length),
        "slenderness": r6(ratio),
        "segments": n,
        "supports": held,
        "section_area_mm2": sections.iter().map(|x| r6(x.area)).collect::<Vec<_>>(),
    });
    Ok((
        FrameModel {
            nodes,
            members,
            restraints,
            springs,
            masses: Vec::new(),
        },
        info,
        warnings,
    ))
}

/// The JSON of a modal result.
pub fn modal_json(r: &ModalResult, shapes: bool) -> Value {
    let modes: Vec<Value> = r
        .modes
        .iter()
        .enumerate()
        .map(|(k, m)| {
            let frac = [0, 1, 2].map(|d| {
                if r.free_mass_kg[d] > 0.0 {
                    m.effective_mass_kg[d] / r.free_mass_kg[d]
                } else {
                    0.0
                }
            });
            let mut v = json!({
                "number": k + 1,
                "frequency_hz": r6(m.frequency_hz),
                "omega_rad_s": r6(m.omega),
                "period_s": r6(1.0 / m.frequency_hz),
                "kind": m.kind.name(),
                "energy_share": {
                    "bending": r6(m.energy_share[0]),
                    "axial": r6(m.energy_share[1]),
                    "torsion": r6(m.energy_share[2]),
                },
                "effective_mass_kg": m.effective_mass_kg.map(r6),
                "effective_mass_fraction": frac.map(r6),
            });
            if shapes {
                v["shape"] = json!(
                    m.shape
                        .iter()
                        .map(|s| s.map(r6).to_vec())
                        .collect::<Vec<_>>()
                );
            }
            v
        })
        .collect();
    json!({
        "modes": modes,
        "mesh": {
            "nodes": r.mesh_nodes.iter().map(|p| p.map(r6).to_vec()).collect::<Vec<_>>(),
            "elements": r.elements.iter().map(|(a, b, m)| json!([a, b, m])).collect::<Vec<_>>(),
        },
        "total_mass_kg": r6(r.total_mass_kg),
        "free_mass_kg": r.free_mass_kg.map(r6),
        "rigid_modes": r.rigid_modes,
        "dof": r.dof,
        "elements_per_member": r.elements_per_member,
        "units": {"frequency": "Hz", "omega": "rad/s", "length": "mm", "mass": "kg"},
    })
}

fn frequency(s: &mut Session, i: FrequencyInput) -> CommandResult {
    let modes = i.modes.unwrap_or(modal::DEFAULT_MODES);
    if !(1..=50).contains(&modes) {
        return Err(invalid("`modes` must be from 1 to 50."));
    }
    let shapes = i.shapes.unwrap_or(true);
    let (model, part, mut warnings, per, source) = match &i.frame {
        Some(f) => {
            if i.doc.is_some() || i.body.is_some() {
                return Err(invalid(
                    "Give either `frame` (a model) or `doc`/`body` (a part), not both.",
                ));
            }
            (
                frame_model(f)?,
                Value::Null,
                Vec::new(),
                i.elements_per_member.unwrap_or(modal::DEFAULT_ELEMENTS),
                "frame",
            )
        }
        None => {
            let (m, info, w) = part_model(
                s,
                i.doc.as_deref(),
                i.body.clone(),
                i.elements_per_member.unwrap_or(DEFAULT_PART_SEGMENTS),
            )?;
            (m, info, w, 1, "part")
        }
    };
    let r = modal::solve(
        &model,
        &Options {
            elements_per_member: per,
            modes,
        },
    )
    .map_err(|e| CommandError::new("bad_model", e))?;
    warnings.extend(r.warnings.iter().cloned());
    if r.modes.is_empty() {
        warnings.push("No mode with stiffness was found.".to_owned());
    }
    let mut v = modal_json(&r, shapes);
    v["source"] = json!(source);
    if source == "part" {
        v["part"] = part;
    }
    v["method"] = json!(
        "Euler-Bernoulli beam finite elements with consistent mass, generalised eigenproblem solved whole"
    );
    v["warnings"] = json!(warnings);
    v["note"] = json!(FREQUENCY_NOTE);
    v["disclaimer"] = json!(DISCLAIMER);
    Ok(Output::new(v))
}

// ---------------------------------------------------------------- stack-up

#[derive(Deserialize, JsonSchema, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct ContributorInput {
    /// A name for the dimension (`D1`, `D2`, ... when left out).
    pub name: Option<String>,
    /// The nominal size, mm.
    pub nominal: f64,
    /// A symmetric tolerance: +- this (instead of `upper` and `lower`).
    pub tolerance: Option<f64>,
    /// The upper deviation (e.g. 0.1 for +0.1).
    pub upper: Option<f64>,
    /// The lower deviation, signed (e.g. -0.05 for -0.05).
    pub lower: Option<f64>,
    /// `+` (adds to the closing dimension, the default) or `-` (takes from it).
    pub direction: Option<String>,
    /// A factor instead of `direction` (a lever ratio, the cosine of an angle; negative takes
    /// away).
    pub sensitivity: Option<f64>,
    /// `normal` (the default) or `uniform`.
    pub distribution: Option<String>,
    /// For `normal`: how many standard deviations half the band is (3 when left out).
    pub sigma_level: Option<f64>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StackupInput {
    /// The chain of dimensions.
    pub dimensions: Vec<ContributorInput>,
    /// The smallest closing dimension allowed (e.g. 0 for a gap that must not close).
    pub lower_limit: Option<f64>,
    /// The largest closing dimension allowed.
    pub upper_limit: Option<f64>,
    /// Monte Carlo samples (0 or left out: no Monte Carlo run; up to 2000000).
    pub samples: Option<usize>,
    /// The seed of the Monte Carlo run (1 when left out): the same seed gives the same numbers.
    pub seed: Option<u64>,
    /// The histogram's number of bins (30 when left out, 1 to 1000).
    pub bins: Option<usize>,
}

/// The stack of a stack-up input.
pub fn stack_of(i: &StackupInput) -> Result<Stack, CommandError> {
    let mut contributors = Vec::new();
    for (k, c) in i.dimensions.iter().enumerate() {
        let name = c.name.clone().unwrap_or_else(|| format!("D{}", k + 1));
        let (upper, lower) = match (c.tolerance, c.upper, c.lower) {
            (Some(t), None, None) => (t.abs(), -t.abs()),
            (None, Some(u), Some(l)) => (u, l),
            (None, Some(u), None) => (u, 0.0),
            (None, None, Some(l)) => (0.0, l),
            (None, None, None) => (0.0, 0.0),
            _ => {
                return Err(invalid(format!(
                    "Dimension `{name}`: give either `tolerance` or `upper`/`lower`, not both."
                )));
            }
        };
        let sensitivity = match (c.sensitivity, c.direction.as_deref()) {
            (Some(_), Some(_)) => {
                return Err(invalid(format!(
                    "Dimension `{name}`: give either `direction` or `sensitivity`, not both."
                )));
            }
            (Some(x), None) => x,
            (None, None | Some("+")) => 1.0,
            (None, Some("-")) => -1.0,
            (None, Some(d)) => {
                return Err(invalid(format!(
                    "Dimension `{name}`: direction `{d}` is not `+` or `-`."
                )));
            }
        };
        let distribution = match c.distribution.as_deref().unwrap_or("normal") {
            "normal" => Distribution::Normal,
            "uniform" => Distribution::Uniform,
            d => {
                return Err(invalid(format!(
                    "Dimension `{name}`: distribution `{d}` is not `normal` or `uniform`."
                )));
            }
        };
        contributors.push(Contributor {
            name,
            nominal: c.nominal,
            upper,
            lower,
            sensitivity,
            distribution,
            sigma_level: c.sigma_level.unwrap_or(3.0),
        });
    }
    Ok(Stack {
        contributors,
        lower_limit: i.lower_limit,
        upper_limit: i.upper_limit,
    })
}

fn stackup_cmd(_: &mut Session, i: StackupInput) -> CommandResult {
    let stack = stack_of(&i)?;
    let mc = match i.samples.unwrap_or(0) {
        0 => None,
        n => Some(MonteCarlo {
            samples: n,
            seed: i.seed.unwrap_or(1),
            bins: i.bins.unwrap_or(30),
        }),
    };
    let r = stackup::solve(&stack, mc).map_err(|e| CommandError::new("bad_stack", e))?;
    let range = |x: &stackup::Range| json!({"min": r6(x.min), "max": r6(x.max), "within_limits": x.within_limits});
    let mut v = json!({
        "nominal": r6(r.nominal),
        "worst_case": range(&r.worst_case),
        "rss": range(&r.rss),
        "statistical": {
            "mean": r6(r.mean),
            "std_dev": r6(r.std_dev),
            "estimated_outside": r.estimated_outside.map(r6),
            "cpk": r.cpk.map(r6),
        },
        "limits": {"lower": i.lower_limit, "upper": i.upper_limit},
        "dimensions": stack.contributors.iter().map(|c| json!({
            "name": c.name,
            "nominal": c.nominal,
            "upper": c.upper,
            "lower": c.lower,
            "sensitivity": c.sensitivity,
            "distribution": c.distribution.name(),
            "sigma_level": c.sigma_level,
        })).collect::<Vec<_>>(),
        "shares": r.shares.iter().map(|s| json!({
            "name": s.name,
            "worst_case": r6(s.worst_case),
            "variance": r6(s.variance),
        })).collect::<Vec<_>>(),
        "monte_carlo": Value::Null,
        "warnings": r.warnings,
        "note": STACKUP_NOTE,
        "disclaimer": DISCLAIMER,
    });
    if let Some(m) = &r.monte_carlo {
        v["monte_carlo"] = json!({
            "samples": m.samples,
            "seed": m.seed,
            "mean": r6(m.mean),
            "std_dev": r6(m.std_dev),
            "min": r6(m.min),
            "max": r6(m.max),
            "p_low": r6(m.p_low),
            "p_high": r6(m.p_high),
            "outside": m.outside.map(r6),
            "histogram": {"min": r6(m.min), "max": r6(m.max), "counts": m.histogram},
        });
    }
    Ok(Output::new(v))
}

/// The commands, for the registry (called by [`crate::commands::register`]).
pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "analysis.frequency",
        CommandKind::Read,
        "Natural frequencies and mode shapes (indicative, not a certification). With `frame`: a beam or frame model of straight members between `nodes` (mm), each with a `section` (`rect` b h, `circle` d, `tube` d t, `rect_tube` b h t, `i_beam` b h tf tw, or `custom` area iy iz j), a `material` from analysis.materials (or `e_mpa`, `density_g_per_cm3`), an optional `up` direction; `supports` on nodes (`fixed`, `pinned`, or `custom` with `hold` among x y z rx ry rz), `springs` and point `masses` (kg). Without `frame`: the part (`doc`, `body`) as a beam along its long axis, cut into `elements_per_member` pieces with the section of each, its material and the supports of its stress-check setup. Euler-Bernoulli beam elements with consistent mass. Gives per mode `frequency_hz`, `kind` (bending, axial, torsion), `effective_mass_kg` and (unless `shapes: false`) the `shape` at every node of `mesh`. Example: {\"frame\": {\"nodes\": [[0, 0, 0], [1000, 0, 0]], \"members\": [{\"nodes\": [0, 1], \"section\": {\"shape\": \"rect\", \"b\": 20, \"h\": 40}}], \"supports\": [{\"node\": 0, \"kind\": \"fixed\"}]}, \"modes\": 4}.",
        frequency,
    );
    r.add(
        MODULE,
        "analysis.stackup",
        CommandKind::Read,
        "A one-dimensional tolerance stack-up (indicative): `dimensions`, each with `nominal`, `tolerance` (+-) or `upper` and `lower` deviations, `direction` (`+` adds to the closing dimension, `-` takes from it) or a `sensitivity` factor, and `distribution` (`normal`, with the band +- `sigma_level` standard deviations, 3 by default, or `uniform`). Gives the `nominal` closing dimension, the `worst_case` and `rss` ranges (within `lower_limit` and `upper_limit` when given), a statistical mean, standard deviation, estimated share outside and Cpk, each dimension's share of the worst case and of the variance, and with `samples` a Monte Carlo run with a fixed `seed` (the same seed gives the same numbers): mean, standard deviation, 0.135 % and 99.865 % points, share outside and a histogram. Example: {\"dimensions\": [{\"name\": \"Housing\", \"nominal\": 50, \"tolerance\": 0.1}, {\"name\": \"Shaft\", \"nominal\": 49.8, \"upper\": 0, \"lower\": -0.05, \"direction\": \"-\"}], \"lower_limit\": 0.05, \"samples\": 100000, \"seed\": 7}.",
        stackup_cmd,
    );
}
