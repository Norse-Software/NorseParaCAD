//! Selecting more than the one thing a click finds: everything under the pointer, front to back
//! (for "select other"), and everything inside a window or crossing rectangle. Found on the
//! processor from the meshes the view draws (`sf_render::pick`), so it needs no graphics card and
//! gives the same answer with one as without.

use sf_render::pick::{self, Lens, Mesh, Part};

use crate::{Body, Element, OrbitCamera, Pick};

pub use sf_render::pick::{Grain, Mode};

fn lens(cam: &OrbitCamera, width: f64, height: f64) -> Lens {
    Lens::new(&cam.camera(1.0, 2.0), width, height)
}

fn meshes<'a>(bodies: impl IntoIterator<Item = &'a Body>) -> Vec<Mesh<'a>> {
    bodies
        .into_iter()
        .map(|b| Mesh {
            id: b.id,
            faces: b
                .faces
                .iter()
                .map(|f| {
                    f.as_ref()
                        .map(|f| (f.positions.as_slice(), f.indices.as_slice()))
                })
                .collect(),
            edges: &b.edges,
        })
        .collect()
}

fn element(p: Part) -> Element {
    match p {
        Part::Face(k) => Element::Face(k),
        Part::Edge(k) => Element::Edge(k),
    }
}

/// Everything under the pixel (x, y) of a picture `width` by `height`, front to back: every face
/// the ray through it crosses and every edge within `radius` pixels, hidden or not. An edge comes
/// before the face it lies on.
#[allow(clippy::too_many_arguments)]
pub fn picks_under<'a>(
    bodies: impl IntoIterator<Item = &'a Body>,
    cam: &OrbitCamera,
    width: f64,
    height: f64,
    x: f64,
    y: f64,
    radius: f64,
) -> Vec<Pick> {
    let m = meshes(bodies);
    pick::under(&m, &lens(cam, width, height), x, y, radius)
        .into_iter()
        .map(|u| Pick {
            body: u.body,
            element: element(u.part),
        })
        .collect()
}

/// What a rectangle of the picture selects (two opposite corners, pixels, in any order): wholly
/// inside it for `Mode::Window`, inside or crossed by its sides for `Mode::Crossing`; faces, edges
/// or whole bodies (`None` as the element) as `grain` says. Hidden ones count too.
pub fn window_select<'a>(
    bodies: impl IntoIterator<Item = &'a Body>,
    cam: &OrbitCamera,
    width: f64,
    height: f64,
    rect: [f64; 4],
    mode: Mode,
    grain: Grain,
) -> Vec<(u32, Option<Element>)> {
    let m = meshes(bodies);
    pick::in_rect(&m, &lens(cam, width, height), rect, mode, grain)
        .into_iter()
        .map(|(b, p)| (b, p.map(element)))
        .collect()
}

/// The next of the things under the pointer after `current`: the first when `current` is not
/// among them, and round to the first again after the last. `None` when there is nothing.
pub fn next_after<T: PartialEq + Copy>(list: &[T], current: Option<T>) -> Option<T> {
    if list.is_empty() {
        return None;
    }
    let at = current.and_then(|c| list.iter().position(|x| *x == c));
    Some(match at {
        Some(k) => list[(k + 1) % list.len()],
        None => list[0],
    })
}
