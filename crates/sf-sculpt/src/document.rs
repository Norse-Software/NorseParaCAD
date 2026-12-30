//! The document form of a sculpt: the frame parameters, the skin resolution and the layers
//! (with their strokes). It round-trips through JSON; the skin itself is rebuilt from the
//! frame kind and the resolution, never stored.

use crate::V3;
use crate::frame::{Frame, FrameSpec};
use crate::layer::{Layer, evaluate};
use crate::remesh::remesh;
use crate::rig::{BrepBinding, Shared};
use crate::skin::Skin;
use serde::{Deserialize, Serialize};

pub const DOCUMENT_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub version: u32,
    pub frame: FrameSpec,
    pub n: u32,
    pub layers: Vec<Layer>,
    /// A sculpt on a body: what binds the skin to the body (see `rig`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brep: Option<Shared<BrepBinding>>,
    /// The frame the layers were made on, the reference of the heat map. Without one the
    /// frame itself is the reference (nothing has been stretched).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rest: Option<FrameSpec>,
}

#[derive(Debug)]
pub enum DocumentError {
    Json(serde_json::Error),
    /// The file was written by a newer version.
    Version(u32),
    /// The resolution is zero.
    Resolution,
    /// A frame of another kind was offered (the skin cannot follow).
    WrongKind,
}

impl std::fmt::Display for DocumentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DocumentError::Json(e) => write!(f, "sculpt document is not valid: {e}"),
            DocumentError::Version(v) => write!(f, "sculpt document version {v} is too new"),
            DocumentError::Resolution => write!(f, "sculpt document has resolution zero"),
            DocumentError::WrongKind => write!(f, "the new frame is of another kind"),
        }
    }
}

impl std::error::Error for DocumentError {}

impl Document {
    pub fn new(frame: FrameSpec, n: u32) -> Document {
        Document {
            version: DOCUMENT_VERSION,
            frame,
            n,
            layers: Vec::new(),
            brep: None,
            rest: None,
        }
    }

    /// The skin. For a sculpt on a body it is read from the binding (no body needed).
    pub fn skin(&self) -> Skin {
        match (&self.frame, &self.brep) {
            (FrameSpec::Brep(_), Some(b)) => b.skin(self.n),
            _ => Skin::on_frame(&self.frame, self.n),
        }
    }

    /// The shape: the bare frame plus the visible layers. Only for a box, cylinder or sphere;
    /// a sculpt on a body needs its rig (`evaluate_on`).
    pub fn evaluate(&self) -> Vec<V3> {
        evaluate(&self.skin(), &self.frame, &self.layers)
    }

    /// The shape on a rig: the bare frame plus the visible layers.
    pub fn evaluate_on(&self, rig: &crate::rig::Rig) -> Vec<V3> {
        evaluate(&rig.skin, &*rig.frame, &self.layers)
    }

    /// Replace the frame by one of the same kind (a change of dimensions or of faces).
    pub fn set_frame(&mut self, frame: FrameSpec) -> Result<(), DocumentError> {
        if frame.kind() != self.frame.kind() {
            return Err(DocumentError::WrongKind);
        }
        self.frame = frame;
        Ok(())
    }

    /// A finer or coarser skin; the layers are carried over by position.
    pub fn remesh(&mut self, new_n: u32) -> Result<(), DocumentError> {
        if new_n == 0 {
            return Err(DocumentError::Resolution);
        }
        let skin = self.skin();
        let (_, layers) = remesh(&skin, &self.frame, &self.layers, new_n);
        self.layers = layers;
        self.n = new_n;
        Ok(())
    }

    pub fn to_json(&self) -> Result<String, DocumentError> {
        serde_json::to_string(self).map_err(DocumentError::Json)
    }

    pub fn from_json(text: &str) -> Result<Document, DocumentError> {
        let d: Document = serde_json::from_str(text).map_err(DocumentError::Json)?;
        if d.version > DOCUMENT_VERSION {
            return Err(DocumentError::Version(d.version));
        }
        if d.n == 0 {
            return Err(DocumentError::Resolution);
        }
        Ok(d)
    }
}
