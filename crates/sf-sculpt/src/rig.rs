//! A rig is a frame with its skin, ready to be asked for places: the pair every edit and every
//! look at a sculpt needs. For a box, cylinder or sphere it is made from the document alone.
//! For a sculpt on a real body the geometry lives in the body, which only the part engine can
//! rebuild, so the rig is made by a pair of hooks that `sf-sculpt-brep` installs
//! (`install_brep`). The hooks are process-wide because a registry is built before any
//! session exists and the sculpt crate must not depend on the kernel.

use crate::document::Document;
use crate::frame::{Frame, FrameSpec};
use crate::layer::Reach;
use crate::skin::Skin;
use serde_json::Value;
use sf_core::command::CommandError;
use sf_core::session::Session;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

/// A frame and the skin that hangs on it.
#[derive(Clone)]
pub struct Rig {
    pub frame: Rc<dyn Frame>,
    pub skin: Rc<Skin>,
}

impl Rig {
    /// The rig of a sculpt on a box, cylinder or sphere. None for a sculpt on a body.
    pub fn analytic(d: &Document) -> Option<Rig> {
        if matches!(d.frame, FrameSpec::Brep(_)) {
            return None;
        }
        Some(Rig {
            frame: Rc::new(d.frame),
            skin: Rc::new(d.skin()),
        })
    }

    pub fn is_body(&self) -> bool {
        self.frame.kind() == crate::frame::FrameKind::Brep
    }
}

/// A value shared between the copies of the sculpt that holds it (the binding of a skin to a
/// body, which a stroke never changes): a copy of the sculpt shares it, and two sculpts that
/// share it compare equal without walking it. It is written and read as the value itself.
#[derive(Debug)]
pub struct Shared<T>(Arc<T>);

impl<T> Shared<T> {
    pub fn new(value: T) -> Shared<T> {
        Shared(Arc::new(value))
    }

    /// The value for changing (copied first when another sculpt shares it).
    pub fn make_mut(&mut self) -> &mut T
    where
        T: Clone,
    {
        Arc::make_mut(&mut self.0)
    }

    pub fn ptr_eq(&self, other: &Shared<T>) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Shared(Arc::clone(&self.0))
    }
}

impl<T> std::ops::Deref for Shared<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T> From<T> for Shared<T> {
    fn from(value: T) -> Self {
        Shared::new(value)
    }
}

impl<T: PartialEq> PartialEq for Shared<T> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || *self.0 == *other.0
    }
}

impl<T: serde::Serialize> serde::Serialize for Shared<T> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}

impl<'de, T: serde::Deserialize<'de>> serde::Deserialize<'de> for Shared<T> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        T::deserialize(d).map(Shared::new)
    }
}

/// Everything that is needed to hang a skin on a body: stored in the sculpt so a saved file
/// opens again and finds the body, whatever its parameters have become.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BrepBinding {
    /// The name of the body in the part.
    pub body: String,
    /// Changes whenever the skin is made anew; keys the caches.
    pub uid: u64,
    /// The longest edge of a skin cell in millimetres.
    pub edge_mm: f64,
    /// A stable reference (`sf-naming`, as JSON) for each face the skin was made on.
    pub faces: Vec<Value>,
    /// For each skin point its places `[face number, u, v]` (u and v 0..1 over the face), the
    /// owning face first.
    pub places: Vec<Vec<[f64; 3]>>,
    /// The triangles over the points, wound outwards.
    pub triangles: Vec<[u32; 3]>,
    /// Where the points lay when the skin was made (or last declared at rest): the reference of
    /// the heat map.
    pub rest: Vec<[f64; 3]>,
}

impl BrepBinding {
    /// The skin this binding describes: points `[k, 0, 0]`, each at its owning place.
    pub fn skin(&self, cells: u32) -> Skin {
        let anchors = (0..self.places.len()).map(|k| [k as u32, 0, 0]).collect();
        let params = self
            .places
            .iter()
            .map(|l| l.first().copied().unwrap_or([0.0; 3]))
            .collect();
        Skin::from_parts(
            crate::frame::FrameKind::Brep,
            cells,
            anchors,
            params,
            self.triangles.clone(),
        )
    }
}

/// Make the binding and the frame of a new sculpt on a body: the session, the document id, the
/// body (a name, or its number in the part, or none for the only body) and the number of
/// cells along the longest edge of the body.
pub type BindFn = fn(
    &mut Session,
    &str,
    Option<&Value>,
    u32,
) -> Result<(BrepBinding, Rc<dyn Frame>), CommandError>;

/// The frame of an existing sculpt on a body, found again in the part as it is now: the
/// session, the document id, the sculpt name and its binding.
pub type FrameFn =
    fn(&mut Session, &str, &str, &BrepBinding) -> Result<Rc<dyn Frame>, CommandError>;

/// Make a new binding and frame for a sculpt whose body is known (a remesh): as `BindFn` with
/// the body name.
pub type RebindFn =
    fn(&mut Session, &str, &str, u32) -> Result<(BrepBinding, Rc<dyn Frame>), CommandError>;

#[derive(Clone, Copy)]
pub struct BrepHooks {
    pub bind: BindFn,
    pub frame: FrameFn,
    pub rebind: RebindFn,
}

static HOOKS: OnceLock<BrepHooks> = OnceLock::new();

/// Install the hooks for sculpts on bodies (once; later calls do nothing).
pub fn install_brep(h: BrepHooks) {
    let _ = HOOKS.set(h);
}

pub fn brep_hooks() -> Result<BrepHooks, CommandError> {
    HOOKS.get().copied().ok_or_else(|| {
        CommandError::new(
            "no_body_frames",
            "This program was started without support for sculpts on bodies.",
        )
        .with_hint("The embedding program must call sf_sculpt_brep::install().")
    })
}

/// What a skin is made from: the kind of frame and the resolution, or for a skin on a body the
/// number of the binding (which changes whenever the skin is made anew) and its size.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SkinKey {
    Kind(crate::frame::FrameKind, u32),
    Body {
        uid: u64,
        n: u32,
        points: usize,
        triangles: usize,
    },
}

/// What the session has made lately for the rigs of sculpts, so that a command does not build
/// the skin of a sculpt (its anchors, their index and the triangles), its frame or the places of
/// its anchors (`Reach`) again each time. Every entry holds what it was made for, so a pointer
/// in a key is never one of something new.
#[derive(Default)]
struct Kept {
    skins: Vec<(SkinKey, Rc<Skin>)>,
    frames: Vec<(FrameSpec, Rc<dyn Frame>)>,
    reaches: Vec<Made<Reach>>,
    arounds: Vec<Made<Around>>,
}

/// Something made for a skin on a frame, with the two it was made for.
type Made<T> = (Rc<Skin>, Rc<dyn Frame>, Rc<T>);

/// The triangles of a skin whose corners all exist on a frame (in the order `live_triangles`
/// gives them), and for each anchor the ones it is a corner of.
pub struct Around {
    pub tris: Vec<[u32; 3]>,
    start: Vec<u32>,
    list: Vec<u32>,
}

impl Around {
    pub fn of_rig(rig: &Rig) -> Around {
        let tris = rig.skin.live_triangles(&*rig.frame);
        let mut start = vec![0u32; rig.skin.len() + 1];
        for t in &tris {
            for &i in t {
                start[i as usize + 1] += 1;
            }
        }
        for i in 0..rig.skin.len() {
            start[i + 1] += start[i];
        }
        let mut fill = start.clone();
        let mut list = vec![0u32; tris.len() * 3];
        for (k, t) in tris.iter().enumerate() {
            for &i in t {
                list[fill[i as usize] as usize] = k as u32;
                fill[i as usize] += 1;
            }
        }
        Around { tris, start, list }
    }

    /// The live triangles anchor number `i` is a corner of.
    pub fn of(&self, i: u32) -> &[u32] {
        let i = i as usize;
        match (self.start.get(i), self.start.get(i + 1)) {
            (Some(&a), Some(&b)) => &self.list[a as usize..b as usize],
            _ => &[],
        }
    }
}

/// The live triangles of the rig's skin and who they are around (see `Around`), made once per
/// skin and frame.
pub fn around_of(s: &mut Session, rig: &Rig) -> Rc<Around> {
    let kept = s.ext::<Kept>();
    if let Some((_, _, a)) = kept
        .arounds
        .iter()
        .find(|(sk, f, _)| Rc::ptr_eq(sk, &rig.skin) && Rc::ptr_eq(f, &rig.frame))
    {
        return Rc::clone(a);
    }
    let a = Rc::new(Around::of_rig(rig));
    keep(
        &mut kept.arounds,
        (Rc::clone(&rig.skin), Rc::clone(&rig.frame), Rc::clone(&a)),
    );
    a
}

/// How many of each the session keeps.
const KEPT: usize = 8;

fn keep<T>(list: &mut Vec<T>, item: T) {
    if list.len() >= KEPT {
        list.remove(0);
    }
    list.push(item);
}

fn skin_of(s: &mut Session, key: SkinKey, make: impl FnOnce() -> Skin) -> Rc<Skin> {
    let kept = s.ext::<Kept>();
    if let Some((_, skin)) = kept.skins.iter().find(|(k, _)| *k == key) {
        return Rc::clone(skin);
    }
    let skin = Rc::new(make());
    keep(&mut kept.skins, (key, Rc::clone(&skin)));
    skin
}

fn frame_of(s: &mut Session, spec: FrameSpec) -> Rc<dyn Frame> {
    let kept = s.ext::<Kept>();
    if let Some((_, f)) = kept.frames.iter().find(|(k, _)| *k == spec) {
        return Rc::clone(f);
    }
    let f: Rc<dyn Frame> = Rc::new(spec);
    keep(&mut kept.frames, (spec, Rc::clone(&f)));
    f
}

/// Where every anchor of the rig's skin is on its frame (see `Reach`), made once per skin and
/// frame.
pub fn reach_of(s: &mut Session, rig: &Rig) -> Rc<Reach> {
    let kept = s.ext::<Kept>();
    if let Some((_, _, r)) = kept
        .reaches
        .iter()
        .find(|(sk, f, _)| Rc::ptr_eq(sk, &rig.skin) && Rc::ptr_eq(f, &rig.frame))
    {
        return Rc::clone(r);
    }
    let r = Rc::new(Reach::of(&rig.skin, &*rig.frame));
    keep(
        &mut kept.reaches,
        (Rc::clone(&rig.skin), Rc::clone(&rig.frame), Rc::clone(&r)),
    );
    r
}

/// The rig of a sculpt of a document in the session.
pub fn rig_of(s: &mut Session, doc: &str, sculpt: &str, d: &Document) -> Result<Rig, CommandError> {
    if !matches!(d.frame, FrameSpec::Brep(_)) {
        let skin = skin_of(s, SkinKey::Kind(d.frame.kind(), d.n), || d.skin());
        return Ok(Rig {
            frame: frame_of(s, d.frame),
            skin,
        });
    }
    let Some(binding) = &d.brep else {
        return Err(CommandError::new(
            "bad_sculpt_data",
            format!("The sculpt `{sculpt}` is on a body but has no binding to it."),
        ));
    };
    let hooks = brep_hooks()?;
    let frame = (hooks.frame)(s, doc, sculpt, binding)?;
    let key = SkinKey::Body {
        uid: binding.uid,
        n: d.n,
        points: binding.places.len(),
        triangles: binding.triangles.len(),
    };
    let skin = skin_of(s, key, || binding.skin(d.n));
    Ok(Rig { frame, skin })
}
