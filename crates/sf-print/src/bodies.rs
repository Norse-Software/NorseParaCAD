//! The bodies of a part as triangle meshes, in the part's own coordinates: the geometry kernel
//! tessellates each body, and the corners the faces share are welded into one point, so a closed
//! body is a closed mesh (a 3MF file wants that).

use sf_core::command::CommandError;
use sf_core::session::Session;
use sf_part::commands::rebuilt;
use sf_sculpt::commands::store;
use sf_sculpt::export::{Mesh, drop_degenerate, weld_vertices};

/// The welding distance for a mesh of this size.
pub fn weld_tolerance(m: &Mesh) -> f64 {
    let diag = m.bounding_box().map_or(0.0, |(lo, hi)| {
        (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt()
    });
    1e-7 * diag.max(1.0)
}

/// Weld a tessellation and drop the triangles that collapse.
pub fn welded(raw: &Mesh) -> Mesh {
    let tol = weld_tolerance(raw);
    let w = weld_vertices(raw, tol);
    drop_degenerate(&w, 0.0)
}

/// The kernel's tessellation of a body, welded into a closed mesh.
fn cad_mesh(b: &sf_part::Body) -> Result<Mesh, CommandError> {
    let data = sf_kernel::mesh::mesh_data(&b.shape, None).map_err(|e| {
        CommandError::new(
            "mesh_failed",
            format!(
                "The body `{}` could not be made into triangles: {e}",
                b.name
            ),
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

/// The evaluated shape of a sculpt (the same data as `sculpt.mesh`: closed, wound outwards),
/// in the part's own coordinates, welded like the CAD bodies are.
fn sculpt_mesh(s: &mut Session, doc: &str, sculpt: &str) -> Result<Mesh, CommandError> {
    let fail = |e: CommandError| {
        CommandError::new(
            "sculpt_failed",
            format!(
                "The sculpt `{sculpt}` could not be evaluated for printing: {}",
                e.message
            ),
        )
        .with_hint("Switch `Use sculpt shape` off (print.set_sculpt) to print the CAD body.")
    };
    let rig = store::rig_for(s, Some(doc), Some(sculpt)).map_err(fail)?;
    let s: &Session = s;
    let m = store::look(s, Some(doc), Some(sculpt), |e| {
        Ok(store::mesh_of(&e.sculpt, &rig))
    })
    .map_err(fail)?;
    Ok(welded(&m))
}

/// THE place where the shape that is printed for a body is chosen: with `skin` (the name of a
/// sculpt on the body) its sculpted shape, else the CAD body. Print check, placing, supports,
/// colour regions and the 3MF all take their triangles from here (through [`part_bodies`]).
pub fn mesh_of_body(
    s: &mut Session,
    doc: &str,
    body: &sf_part::Body,
    skin: Option<&str>,
) -> Result<Mesh, CommandError> {
    match skin {
        Some(sc) => sculpt_mesh(s, doc, sc),
        None => cad_mesh(body),
    }
}

/// The mesh printed for one body by name: the sculpted shape when `use_sculpt` is true and the
/// body has a sculpt skin in the document, else the CAD body.
pub fn body_mesh(
    s: &mut Session,
    doc: Option<&str>,
    body: &str,
    use_sculpt: bool,
) -> Result<Mesh, CommandError> {
    let (id, built) = rebuilt(s, doc)?;
    let b = built
        .bodies
        .iter()
        .find(|b| b.valid() && b.name == body)
        .ok_or_else(|| {
            CommandError::new(
                "unknown_body",
                format!("The part has no body called `{body}`."),
            )
        })?;
    let skins = {
        let (_, entry) = s.entry(Some(&id))?;
        crate::store::skins_of(&entry.doc)?
    };
    let skin = skins
        .iter()
        .find(|(bn, _)| bn == body)
        .filter(|_| use_sculpt)
        .map(|(_, sc)| sc.clone());
    let (_, recipe, _) = crate::store::load(s, Some(&id))?;
    Ok(scaled(
        mesh_of_body(s, &id, b, skin.as_deref())?,
        recipe.plan(body).scale,
    ))
}

/// A mesh made `factor` times as large about the model origin (the print scale of a body).
pub fn scaled(mut m: Mesh, factor: f64) -> Mesh {
    if (factor - 1.0).abs() > 1e-12 {
        for p in &mut m.points {
            *p = [p[0] * factor, p[1] * factor, p[2] * factor];
        }
    }
    m
}

/// Every body of the part (valid ones, in the part's order) with its mesh. The document id is
/// given back too. A body with a sculpt skin whose `use_sculpt` is on (the default) comes as
/// its sculpted shape, not as the CAD body.
pub fn part_bodies(
    s: &mut Session,
    doc: Option<&str>,
) -> Result<(String, Vec<(String, Mesh)>), CommandError> {
    let (id, built) = rebuilt(s, doc)?;
    let (_, recipe, _) = crate::store::load(s, Some(&id))?;
    let mut out = Vec::new();
    for b in built.bodies.iter().filter(|b| b.valid()) {
        let skin = recipe.sculpt_printed(&b.name).map(str::to_owned);
        let mesh = mesh_of_body(s, &id, b, skin.as_deref())?;
        out.push((b.name.clone(), scaled(mesh, recipe.plan(&b.name).scale)));
    }
    Ok((id, out))
}

/// The names of the part's bodies, without making meshes.
pub fn body_names(s: &mut Session, doc: Option<&str>) -> Result<Vec<String>, CommandError> {
    let (_, built) = rebuilt(s, doc)?;
    Ok(built
        .bodies
        .iter()
        .filter(|b| b.valid())
        .map(|b| b.name.clone())
        .collect())
}

/// Smooth (area-weighted) normals per vertex, unit length, for drawing a mesh.
pub fn vertex_normals(m: &Mesh) -> Vec<[f64; 3]> {
    let mut n = vec![[0.0f64; 3]; m.points.len()];
    for t in &m.triangles {
        let [a, b, c] = t.map(|i| m.points[i as usize]);
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        // not normalised: the length is twice the area, which weights the corner
        let w = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        for &i in t {
            for (k, x) in w.iter().enumerate() {
                n[i as usize][k] += x;
            }
        }
    }
    for v in &mut n {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if l > 1e-300 {
            *v = [v[0] / l, v[1] / l, v[2] / l];
        }
    }
    n
}
