//! Cutting a body along its colour regions (F16.7) and the top contact layers of a support
//! (F16.10h). The cut is done on the exact solid (boolean operations of the geometry kernel), not
//! on triangles, so every part is a closed solid of its own and the parts together are the body:
//! the volumes add up to the volume of the body. Only after the cut are the parts made into
//! triangles (welded, like a whole body).
//!
//! * A **height** band is cut with a slab square to the plate's Z axis (the body's turn on the
//!   plate decides which direction in the body that is), so the planes are exact.
//! * The skin under **faces** is the wall that the kernel's shell operation leaves when every
//!   face except the chosen ones is opened: the chosen faces and a wall `depth` mm thick under
//!   them. It is kept inside the body.
//! * The body itself is **whole** when a region says so.
//!
//! What survives a rebuild of the part, honestly: a height band and a whole-body region are plain
//! numbers and a name, so they always survive. Faces are found again by `sf_naming` references
//! (where the face is, how big, which kind of surface, which way it looks): that is a guess that
//! is right when the part changes a little, and a face that cannot be found, or that is found
//! with doubt, is reported (`lost`, `unsure`) and the region then covers less or nothing. Numbers
//! of faces are never kept.

use sf_core::command::CommandError;
use sf_core::session::Session;
use sf_kernel::{BoolOp, boolean, box_shape, extrude, face_outward_normal, place_frame, shell};
use sf_kernel::{Shape, mesh::mesh_data};
use sf_naming::{RefKind, RefSet};
use sf_part::commands::rebuilt;
use sf_sculpt::export::Mesh;

use crate::bodies::welded;
use crate::model::{M3, Recipe, Role, V3, dot, unit};
use crate::regions::{Interface, Mode, Region};

/// A part smaller than this share of the body's volume is a sliver of round-off and is dropped.
const SLIVER: f64 = 1e-7;

/// What a piece is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PieceKind {
    /// What is left of the body when the regions are taken out (the body itself when it has none).
    Rest,
    /// A region.
    Region,
    /// The top contact layers of a support.
    Interface,
    /// The brim of a chamfer with brim (F16.10i).
    Brim,
    /// The raft under the body (F16.10j).
    Raft,
    /// The top contact layers of the raft.
    RaftInterface,
}

impl PieceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            PieceKind::Rest => "rest",
            PieceKind::Region => "region",
            PieceKind::Interface | PieceKind::RaftInterface => "interface",
            PieceKind::Brim => "brim",
            PieceKind::Raft => "raft",
        }
    }

    /// Printed to hold the body and taken off afterwards (whatever the body's role).
    pub fn is_support(self) -> bool {
        matches!(
            self,
            PieceKind::Brim | PieceKind::Raft | PieceKind::RaftInterface
        )
    }
}

/// One solid of a split body, in the part's own coordinates.
#[derive(Debug, Clone)]
pub struct Piece {
    pub body: String,
    /// The object's name in the exported file.
    pub name: String,
    pub kind: PieceKind,
    pub region: Option<u32>,
    pub slot: u32,
    pub shape: Shape,
    pub mesh: Mesh,
    /// mm3, from the exact solid.
    pub volume: f64,
}

/// What became of one region when it was worked out.
#[derive(Debug, Clone, PartialEq)]
pub struct RegionStatus {
    pub id: u32,
    /// The region's own part, mm3 (0 when it covers nothing).
    pub volume: f64,
    /// Faces: how many faces were found (after the angle growing). 0 for the other modes.
    pub faces_found: usize,
    /// Faces: references that were not found, or found with doubt.
    pub unsure: usize,
    /// Why it covers nothing or less than it should, if so.
    pub problem: Option<String>,
}

/// The split of every body that has regions or an interface.
#[derive(Debug, Clone, Default)]
pub struct Split {
    /// In the part's order; the rest of a body first, then its regions in their order, then its
    /// interface. A body without regions is not here.
    pub pieces: Vec<Piece>,
    pub status: Vec<RegionStatus>,
    pub warnings: Vec<String>,
    /// What the chamfers with brim and the rafts came to (F16.10i, F16.10j).
    pub bottoms: Vec<crate::bottom::Report>,
    /// What the cavities (checkerboard relief, stress breakers, corrugated walls) came to
    /// (F16.10k), per body that has them.
    pub cavities: Vec<crate::cavity::BodyCavities>,
}

impl Split {
    pub fn pieces_of<'a>(&'a self, body: &'a str) -> impl Iterator<Item = &'a Piece> + 'a {
        self.pieces.iter().filter(move |p| p.body == body)
    }

    pub fn has(&self, body: &str) -> bool {
        self.pieces.iter().any(|p| p.body == body)
    }
}

fn fail(code: &str, m: impl Into<String>) -> CommandError {
    CommandError::new(code, m)
}

fn volume_of(s: &Shape) -> f64 {
    s.properties().map_or(0.0, |p| p.volume)
}

/// The triangles of a solid, welded.
pub fn shape_mesh(shape: &Shape, name: &str) -> Result<Mesh, CommandError> {
    let data = mesh_data(shape, None).map_err(|e| {
        fail(
            "mesh_failed",
            format!("The part `{name}` could not be made into triangles: {e}"),
        )
    })?;
    let mut raw = Mesh::default();
    for f in data.faces.iter().flatten() {
        let base = raw.points.len() as u32;
        raw.points
            .extend(f.positions.as_chunks::<3>().0.iter().copied());
        raw.triangles.extend(
            f.indices
                .as_chunks::<3>()
                .0
                .iter()
                .map(|t| [base + t[0], base + t[1], base + t[2]]),
        );
    }
    Ok(welded(&raw))
}

/// How a body stands on the plate, for the height bands: the direction in the body that is
/// "up" on the plate, and the lowest value of it.
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    /// The plate's Z axis in the body's own coordinates (the third row of the rotation).
    pub up: V3,
    /// The lowest `up . p` over the body: this is height 0.
    pub low: f64,
    /// The middle of the body's box and the length of its diagonal.
    pub centre: V3,
    pub diag: f64,
}

impl Frame {
    /// From the body's turn and its mesh (the same points the placement uses).
    pub fn of(rotation: &M3, mesh: &Mesh) -> Option<Frame> {
        let up = unit(rotation[2])?;
        let (lo, hi) = mesh.bounding_box()?;
        let low = mesh
            .points
            .iter()
            .map(|&p| dot(up, p))
            .fold(f64::INFINITY, f64::min);
        let high = mesh
            .points
            .iter()
            .map(|&p| dot(up, p))
            .fold(f64::NEG_INFINITY, f64::max);
        let diag = (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt();
        let _ = high;
        Some(Frame {
            up,
            low,
            centre: [
                0.5 * (lo[0] + hi[0]),
                0.5 * (lo[1] + hi[1]),
                0.5 * (lo[2] + hi[2]),
            ],
            diag,
        })
    }

    /// The highest `up . p` is the height of the body: `top` over the plate.
    pub fn top(&self, mesh: &Mesh) -> f64 {
        mesh.points
            .iter()
            .map(|&p| dot(self.up, p))
            .fold(f64::NEG_INFINITY, f64::max)
            - self.low
    }
}

/// A direction square to `up`.
fn square_to(up: V3) -> V3 {
    let helper = if up[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let c = crate::model::cross(up, helper);
    unit(c).unwrap_or([1.0, 0.0, 0.0])
}

/// A slab square to the plate's Z axis from height `from` to height `to` (mm over the plate),
/// large enough to hold the whole body across. A band that starts at or under the plate (or ends
/// at or over the body's top) is open at that end.
pub fn slab(frame: &Frame, top: f64, from: f64, to: f64) -> Result<Shape, CommandError> {
    let reach = 2.0 * frame.diag + 10.0;
    let lo = if from <= 1e-9 { -reach } else { from };
    let hi = if to >= top - 1e-9 { top + reach } else { to };
    let thick = hi - lo;
    let wide = 2.0 * reach;
    let flat = box_shape(wide, wide, thick, [-0.5 * wide, -0.5 * wide, 0.0], false)
        .map_err(|e| fail("region_failed", e.to_string()))?;
    // the point of the slab's bottom on the line through the body's middle
    let along = frame.low + lo - dot(frame.up, frame.centre);
    let origin = [
        frame.centre[0] + frame.up[0] * along,
        frame.centre[1] + frame.up[1] * along,
        frame.centre[2] + frame.up[2] * along,
    ];
    place_frame(&flat, origin, frame.up, square_to(frame.up))
        .map_err(|e| fail("region_failed", e.to_string()))
}

/// The faces (positions in `shape.faces()`) a region means: the references found again, and the
/// faces next to them that look the same way within the angle.
pub fn region_faces(
    shape: &Shape,
    refs: &[serde_json::Value],
    angle_deg: Option<f64>,
) -> Result<(Vec<usize>, usize), CommandError> {
    let mut set = RefSet::from_json(refs);
    let (found, lost) = set
        .resolve_all(shape)
        .map_err(|e| fail("region_failed", e.to_string()))?;
    let pool = shape
        .faces()
        .map_err(|e| fail("region_failed", e.to_string()))?;
    let mut chosen: Vec<usize> = found
        .iter()
        .filter_map(|f| pool.iter().position(|c| c.same_as(f)))
        .collect();
    chosen.sort_unstable();
    chosen.dedup();
    if let Some(angle) = angle_deg
        && angle > 0.0
        && !chosen.is_empty()
    {
        let normals: Vec<Option<V3>> = pool
            .iter()
            .map(|f| face_outward_normal(f).ok().and_then(unit))
            .collect();
        let edges = shape
            .edge_faces()
            .map_err(|e| fail("region_failed", e.to_string()))?;
        let limit = angle.to_radians().cos();
        let mut stack = chosen.clone();
        while let Some(f) = stack.pop() {
            for pair in edges.iter().filter(|e| e.contains(&f)) {
                for &g in pair {
                    if chosen.contains(&g) {
                        continue;
                    }
                    if let (Some(a), Some(b)) = (normals[f], normals[g])
                        && dot(a, b) >= limit - 1e-9
                    {
                        chosen.push(g);
                        stack.push(g);
                    }
                }
            }
        }
        chosen.sort_unstable();
    }
    Ok((chosen, lost.len()))
}

/// The skin of thickness `depth` under the faces `chosen` of `shape`, inside the body.
pub fn skin_tool(shape: &Shape, chosen: &[usize], depth: f64) -> Result<Shape, CommandError> {
    let count = shape
        .faces()
        .map_err(|e| fail("region_failed", e.to_string()))?
        .len();
    let open: Vec<usize> = (0..count).filter(|i| !chosen.contains(i)).collect();
    if open.is_empty() {
        // every face is chosen: the skin is the body
        return Ok(shape.clone());
    }
    shell(shape, &open, depth).map_err(|e| {
        fail(
            "region_failed",
            format!("the skin under the faces could not be made (depth {depth} mm): {e}"),
        )
    })
}

/// A flat face's skin made as a prism straight under it, for when the shell cannot be made.
pub(crate) fn prism_tool(
    shape: &Shape,
    chosen: &[usize],
    depth: f64,
) -> Result<Shape, CommandError> {
    let pool = shape
        .faces()
        .map_err(|e| fail("region_failed", e.to_string()))?;
    let mut tool: Option<Shape> = None;
    for &i in chosen {
        let n = face_outward_normal(&pool[i]).map_err(|e| fail("region_failed", e.to_string()))?;
        let prism =
            extrude(&pool[i], n, -depth).map_err(|e| fail("region_failed", e.to_string()))?;
        tool = Some(match tool {
            None => prism,
            Some(t) => boolean(&t, &prism, BoolOp::Join)
                .map_err(|e| fail("region_failed", e.to_string()))?,
        });
    }
    tool.ok_or_else(|| fail("region_failed", "no faces"))
}

struct Work {
    /// The pieces so far: (region index in the list, or None for the rest), the solid.
    parts: Vec<(Option<usize>, Shape)>,
}

/// The split of one body.
pub struct BodyCut {
    pub pieces: Vec<(PieceKind, Option<u32>, String, u32, Shape)>,
    pub status: Vec<RegionStatus>,
    pub warnings: Vec<String>,
}

/// Cut `body` along `regions` (those of this body, in order) and the interface, if any.
/// `base_slot` is the slot of what is left. `frame`/`top` describe how the body stands (for
/// heights).
#[allow(clippy::too_many_arguments)]
pub fn cut_body(
    name: &str,
    body: &Shape,
    base_slot: u32,
    regions: &[&Region],
    interface: Option<&Interface>,
    frame: Option<&Frame>,
    top: f64,
) -> BodyCut {
    let total = volume_of(body);
    let floor = total * SLIVER;
    let mut w = Work {
        parts: vec![(None, body.clone())],
    };
    let mut status: Vec<RegionStatus> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut claimed: Vec<(Option<usize>, Option<u32>)> = Vec::new();

    // the regions, and the interface as a last band
    enum Job<'a> {
        R(usize, &'a Region),
        I,
    }
    let mut jobs: Vec<Job> = regions
        .iter()
        .enumerate()
        .map(|(k, r)| Job::R(k, r))
        .collect();
    if interface.is_some() {
        jobs.push(Job::I);
    }
    for job in jobs {
        let (id, tool_result, faces_found, unsure): (
            Option<u32>,
            Result<Option<Shape>, String>,
            usize,
            usize,
        ) = match &job {
            Job::R(_, r) => match &r.mode {
                Mode::Body => (Some(r.id), Ok(None), 0, 0),
                Mode::Brush { strokes, depth } => match crate::brush::tool(body, strokes, *depth) {
                    Ok(t) => {
                        if t.lost > 0 {
                            warnings.push(format!(
                                "On `{name}`, region {} ({}): {} of {} stroke point(s) are not on the body any more and were left out.",
                                r.id, r.name, t.lost, t.total
                            ));
                        }
                        (Some(r.id), Ok(Some(t.shape)), t.faces, t.lost)
                    }
                    Err(m) => (Some(r.id), Err(m), 0, 0),
                },
                Mode::Height { from, to } => (
                    Some(r.id),
                    match frame {
                        Some(f) => slab(f, top, *from, *to)
                            .map(Some)
                            .map_err(|e| e.message.clone()),
                        None => Err("the body has no points".to_owned()),
                    },
                    0,
                    0,
                ),
                Mode::Faces {
                    faces,
                    angle_deg,
                    depth,
                } => match region_faces(body, faces, *angle_deg) {
                    Err(e) => (Some(r.id), Err(e.message.clone()), 0, 0),
                    Ok((chosen, lost)) => {
                        if chosen.is_empty() {
                            (
                                Some(r.id),
                                Err("none of its faces can be found in the body any more"
                                    .to_owned()),
                                0,
                                lost,
                            )
                        } else {
                            let t = skin_tool(body, &chosen, *depth)
                                .or_else(|e| prism_tool(body, &chosen, *depth).map_err(|_| e))
                                .map(Some)
                                .map_err(|e| e.message.clone());
                            (Some(r.id), t, chosen.len(), lost)
                        }
                    }
                },
            },
            Job::I => {
                let i = interface.expect("an interface job has one");
                (
                    None,
                    match frame {
                        Some(f) => slab(f, top, (top - i.thickness()).max(0.0), top)
                            .map(Some)
                            .map_err(|e| e.message.clone()),
                        None => Err("the body has no points".to_owned()),
                    },
                    0,
                    0,
                )
            }
        };
        let idx = match &job {
            Job::R(k, _) => Some(*k),
            Job::I => None,
        };
        let label = match &job {
            Job::R(_, r) => format!("region {} ({})", r.id, r.name),
            Job::I => "the interface layers".to_owned(),
        };
        let mut st = RegionStatus {
            id: id.unwrap_or(0),
            volume: 0.0,
            faces_found,
            unsure,
            problem: None,
        };
        let tool = match tool_result {
            Ok(t) => t,
            Err(m) => {
                st.problem = Some(m.clone());
                warnings.push(format!("On `{name}`, {label} was left out: {m}"));
                if matches!(job, Job::R(..)) {
                    status.push(st);
                }
                continue;
            }
        };
        if unsure > 0 && matches!(&job, Job::R(_, r) if matches!(r.mode, Mode::Faces { .. })) {
            warnings.push(format!(
                "On `{name}`, {label}: {unsure} face reference(s) could not be found again with confidence; check the region."
            ));
        }
        // the region's own solid, and what the others lose to it
        let claim = match &tool {
            None => Ok(body.clone()),
            Some(t) => boolean(body, t, BoolOp::Intersect).map_err(|e| e.to_string()),
        };
        let claim = match claim {
            Ok(c) => c,
            Err(m) => {
                st.problem = Some(m.clone());
                warnings.push(format!("On `{name}`, {label} was left out: {m}"));
                if matches!(job, Job::R(..)) {
                    status.push(st);
                }
                continue;
            }
        };
        let v = volume_of(&claim);
        if v <= floor {
            st.problem = Some("it covers nothing of the body".to_owned());
            warnings.push(format!("On `{name}`, {label} covers nothing of the body."));
            if matches!(job, Job::R(..)) {
                status.push(st);
            }
            continue;
        }
        st.volume = v;
        if let Some(t) = &tool {
            let mut next: Vec<(Option<usize>, Shape)> = Vec::new();
            for (owner, shape) in std::mem::take(&mut w.parts) {
                match boolean(&shape, t, BoolOp::Cut) {
                    Ok(rest) if volume_of(&rest) > floor => next.push((owner, rest)),
                    Ok(_) => {}
                    // a cut that leaves nothing can come back as an error: then the tool must
                    // hold the whole part
                    Err(_)
                        if boolean(&shape, t, BoolOp::Intersect)
                            .is_ok_and(|c| volume_of(&c) >= volume_of(&shape) * (1.0 - 1e-6)) => {}
                    Err(e) => {
                        warnings.push(format!(
                            "On `{name}`, {label} could not be cut out of a part: {e}; that part is kept whole."
                        ));
                        next.push((owner, shape));
                    }
                }
            }
            w.parts = next;
        } else {
            w.parts.clear();
        }
        w.parts.push((idx.or(Some(usize::MAX)), claim));
        claimed.push((idx, id));
        if matches!(job, Job::R(..)) {
            status.push(st);
        }
    }

    // make the answer: the rest first, then in the order the regions were made
    let mut pieces = Vec::new();
    for (owner, shape) in &w.parts {
        if owner.is_none() {
            pieces.push((
                PieceKind::Rest,
                None,
                name.to_owned(),
                base_slot,
                shape.clone(),
            ));
        }
    }
    for (k, r) in regions.iter().enumerate() {
        for (owner, shape) in &w.parts {
            if *owner == Some(k) {
                pieces.push((
                    PieceKind::Region,
                    Some(r.id),
                    format!("{name} - {}", r.name),
                    r.slot,
                    shape.clone(),
                ));
            }
        }
    }
    if let Some(i) = interface {
        for (owner, shape) in &w.parts {
            if *owner == Some(usize::MAX) {
                pieces.push((
                    PieceKind::Interface,
                    None,
                    format!("{name} - Interface"),
                    i.slot,
                    shape.clone(),
                ));
            }
        }
    }
    BodyCut {
        pieces,
        status,
        warnings,
    }
}

/// Work out the split of every body that has regions or an interface (an interface counts only
/// on a body whose role is `support`). Bodies are the part's, in its order.
pub fn split_all(
    s: &mut Session,
    doc: Option<&str>,
    recipe: &Recipe,
    meshes: &[(String, Mesh)],
) -> Result<Split, CommandError> {
    let (_, built) = rebuilt(s, doc)?;
    let mut out = Split::default();
    let placed = crate::place::place_all(recipe, meshes);
    for b in built.bodies.iter().filter(|b| b.valid()) {
        let regions: Vec<&Region> = recipe.regions.iter().filter(|r| r.body == b.name).collect();
        let plan = recipe.plan(&b.name);
        // A scaled body is printed whole from its scaled mesh: the colour regions, the interface,
        // the chamfer with brim, the raft and the cavities are made on the CAD solid at the size
        // it was modelled, so they are left out (said in the answer) until the scale is 1 again.
        if plan.scale != 1.0 {
            let wants = !regions.is_empty()
                || recipe
                    .chamfer_brims
                    .iter()
                    .any(|c| c.enabled && c.body == b.name)
                || recipe.rafts.iter().any(|c| c.enabled && c.body == b.name)
                || crate::regions::interface_on(
                    &recipe.interfaces,
                    &b.name,
                    crate::regions::Target::Body,
                )
                .is_some()
                || !crate::cavity::of_body(recipe, &b.name).is_empty();
            if wants {
                out.warnings.push(format!(
                    "`{}` is printed at {:.1} % of its size, so its colour regions, interface, chamfer with brim, raft and cavities (made on the solid as modelled) are left out; set the scale back to 1 to use them.",
                    b.name,
                    plan.scale * 100.0
                ));
            }
            for r in &regions {
                out.status.push(RegionStatus {
                    id: r.id,
                    volume: 0.0,
                    faces_found: 0,
                    unsure: 0,
                    problem: Some(
                        "the body is printed scaled; regions need the solid as modelled".to_owned(),
                    ),
                });
            }
            continue;
        }
        // A sculpted shape is a mesh, not a solid: colour regions, the interface, the chamfer
        // with brim and the raft are cut and grown on the exact CAD solid, so they are left
        // out for it (said in the answer), and it is printed whole in its own slot.
        if recipe.sculpt_printed(&b.name).is_some() {
            let has_bottom = recipe
                .chamfer_brims
                .iter()
                .any(|c| c.enabled && c.body == b.name)
                || recipe.rafts.iter().any(|c| c.enabled && c.body == b.name);
            let has_interface = crate::regions::interface_on(
                &recipe.interfaces,
                &b.name,
                crate::regions::Target::Body,
            )
            .is_some();
            let wants_cavity = !crate::cavity::of_body(recipe, &b.name).is_empty();
            if wants_cavity {
                out.warnings.push(format!(
                    "`{}` is printed as its sculpted shape, so its cavities (checkerboard relief, stress breakers, corrugated walls; cut on the CAD solid) are refused; switch `Use sculpt shape` off to use them.",
                    b.name
                ));
                let mut bc = crate::cavity::BodyCavities {
                    body: b.name.clone(),
                    ..Default::default()
                };
                for c in crate::cavity::of_body(recipe, &b.name) {
                    bc.reports.push(crate::cavity::Report {
                        body: b.name.clone(),
                        kind: c.kind.name(),
                        problem: Some(
                            "the body is printed as its sculpted shape; cavities need the CAD solid"
                                .to_owned(),
                        ),
                        details: serde_json::Value::Null,
                        ..Default::default()
                    });
                }
                out.cavities.push(bc);
            }
            if !regions.is_empty() || has_bottom || has_interface {
                out.warnings.push(format!(
                    "`{}` is printed as its sculpted shape, so its colour regions, interface, chamfer with brim and raft (made on the CAD solid) are left out; switch `Use sculpt shape` off to use them.",
                    b.name
                ));
            }
            for r in &regions {
                out.status.push(RegionStatus {
                    id: r.id,
                    volume: 0.0,
                    faces_found: 0,
                    unsure: 0,
                    problem: Some(
                        "the body is printed as its sculpted shape; regions need the CAD solid"
                            .to_owned(),
                    ),
                });
            }
            continue;
        }
        let interface =
            crate::regions::interface_on(&recipe.interfaces, &b.name, crate::regions::Target::Body);
        let interface = match interface {
            Some(i) if plan.role == Role::Support => Some(i),
            Some(_) => {
                out.warnings.push(format!(
                    "The interface of `{}` is ignored: the body is not a support (print.set_role).",
                    b.name
                ));
                None
            }
            None => None,
        };
        let mesh = meshes.iter().find(|(n, _)| *n == b.name).map(|(_, m)| m);
        // the chamfer with brim or the raft (only for a body on the plate)
        let bottom = match (mesh, placed.iter().find(|p| p.plan.body == b.name)) {
            (Some(m), Some(p)) => crate::bottom::make(recipe, &b.name, &b.shape, m, p),
            _ => None,
        };
        let has_cavity = !crate::cavity::of_body(recipe, &b.name).is_empty();
        if regions.is_empty() && interface.is_none() && bottom.is_none() && !has_cavity {
            continue;
        }
        let frame = mesh.and_then(|m| Frame::of(&plan.rotation, m));
        let top = match (&frame, mesh) {
            (Some(f), Some(m)) => f.top(m),
            _ => 0.0,
        };
        let (body_shape, extra) = match bottom {
            Some(made) => {
                if let Some(p) = &made.report.problem {
                    out.warnings.push(format!(
                        "On `{}`, the {} was left out: {p}.",
                        b.name,
                        made.report.what.replace('_', " ")
                    ));
                }
                out.bottoms.push(made.report);
                (made.body.unwrap_or_else(|| b.shape.clone()), made.extra)
            }
            None => (b.shape.clone(), Vec::new()),
        };
        // the cavities, cut into the body as it is printed (after the chamfer)
        let body_shape = match (mesh, placed.iter().find(|p| p.plan.body == b.name)) {
            (Some(m), Some(p)) => match crate::cavity::make(recipe, &b.name, &body_shape, m, p) {
                Some((cut, report)) => {
                    for r in &report.reports {
                        if let Some(why) = &r.problem {
                            out.warnings.push(format!(
                                "On `{}`, the {} cavity was left out: {why}.",
                                b.name,
                                r.kind.replace('_', " ")
                            ));
                        }
                        out.warnings
                            .extend(r.notes.iter().map(|n| format!("`{}`: {n}", b.name)));
                    }
                    out.cavities.push(report);
                    cut.unwrap_or(body_shape)
                }
                None => body_shape,
            },
            _ => body_shape,
        };
        let cut = cut_body(
            &b.name,
            &body_shape,
            plan.slot,
            &regions,
            interface,
            frame.as_ref(),
            top,
        );
        out.warnings.extend(cut.warnings);
        out.status.extend(cut.status);
        let added = extra.into_iter().map(|e| {
            let kind = match e.kind {
                "brim" => PieceKind::Brim,
                "raft" => PieceKind::Raft,
                _ => PieceKind::RaftInterface,
            };
            (kind, None, e.name, e.slot, e.shape)
        });
        for (kind, region, name, slot, shape) in cut.pieces.into_iter().chain(added) {
            let mesh = shape_mesh(&shape, &name)?;
            let volume = volume_of(&shape);
            out.pieces.push(Piece {
                body: b.name.clone(),
                name,
                kind,
                region,
                slot,
                shape,
                mesh,
                volume,
            });
        }
    }
    // regions that name a body the part no longer has
    for r in &recipe.regions {
        if !built.bodies.iter().any(|b| b.valid() && b.name == r.body) {
            out.status.push(RegionStatus {
                id: r.id,
                volume: 0.0,
                faces_found: 0,
                unsure: 0,
                problem: Some(format!("the part has no body called `{}`", r.body)),
            });
        }
    }
    let _ = RefKind::Face;
    Ok(out)
}
