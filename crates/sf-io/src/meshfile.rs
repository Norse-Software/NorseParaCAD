//! Reading triangle meshes other programs and scanners write: STL (binary and text), 3MF (units,
//! several objects, components and build transforms, models split over several files) and OBJ.
//!
//! What comes back is one list of points and triangles, in the file's own numbers, split in
//! groups (the solids of a text STL, the build items of a 3MF, the objects of an OBJ). Points at
//! exactly the same place within a group are made one, triangles that name one point twice are
//! dropped, and nothing else is changed: holes stay holes and a mesh that is inside out stays so
//! (see [`check`], which says what is wrong).
//!
//! A file can come from anywhere, so every reader works within fixed limits and answers a damaged
//! file with an error that says what is wrong and where:
//!
//! * a file is at most [`MAX_FILE_BYTES`], and what a 3MF unpacks to at most
//!   [`MAX_UNPACKED_BYTES`] in all;
//! * at most [`MAX_TRIANGLES`] triangles, also counted after the components of a 3MF are placed;
//! * a coordinate is a finite number no further from zero than [`MAX_COORDINATE`];
//! * a count in the file is never believed: memory follows the bytes that are there.
//!
//! These readers share no code with `crate::readback`, on purpose: the tests use that module to
//! check what this one reads and what the exporters write.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

use sf_core::command::CommandError;

use crate::exportfmt::ThreeMfUnit;

pub mod check;
mod obj;
mod stl;
mod threemf;

pub use check::{MeshCheck, check};

/// The largest file read: 512 MiB.
pub const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;
/// The most a 3MF may unpack to, all its model files together: 256 MiB.
pub const MAX_UNPACKED_BYTES: u64 = 256 * 1024 * 1024;
/// The most triangles in one mesh.
pub const MAX_TRIANGLES: usize = 2_000_000;
/// The most points in one mesh (three for each triangle, when no two share a corner).
pub const MAX_POINTS: usize = 3 * MAX_TRIANGLES;
/// The largest coordinate, in the file's own unit.
pub const MAX_COORDINATE: f64 = 1e9;
/// The most groups told apart; what comes after belongs to the last one.
pub const MAX_GROUPS: usize = 1000;

/// The kinds of mesh file read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeshKind {
    Stl,
    ThreeMf,
    Obj,
}

impl MeshKind {
    /// The kind by the file's extension.
    pub fn of(path: &Path) -> Option<MeshKind> {
        let e = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match e.as_str() {
            "stl" => MeshKind::Stl,
            "3mf" => MeshKind::ThreeMf,
            "obj" => MeshKind::Obj,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            MeshKind::Stl => "STL",
            MeshKind::ThreeMf => "3MF",
            MeshKind::Obj => "OBJ",
        }
    }
}

/// A run of triangles that belong together: a solid, an object, a build item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeshGroup {
    pub name: String,
    /// The number of its first triangle, and how many there are.
    pub first: u32,
    pub count: u32,
}

/// A mesh as a file holds it, in the file's own numbers.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshFile {
    pub kind: MeshKind,
    /// The unit the file says its numbers are in. Only a 3MF says.
    pub unit: Option<ThreeMfUnit>,
    pub points: Vec<[f64; 3]>,
    /// Three point numbers each, counter-clockwise seen from outside.
    pub triangles: Vec<[u32; 3]>,
    /// In order, together covering every triangle.
    pub groups: Vec<MeshGroup>,
    /// What was left out or looked wrong, in plain words.
    pub warnings: Vec<String>,
}

/// Why a mesh file was not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MeshFileError {
    /// The file is not there, or may not be read.
    Unreadable(String),
    /// The file is not the kind its name says, or it is damaged.
    Damaged(String),
    /// The file is past one of the limits.
    TooLarge(String),
    /// The file is in order but holds no triangles.
    Empty(String),
    /// The name ends in something that is not a mesh file.
    UnknownKind(String),
}

impl MeshFileError {
    pub fn text(&self) -> &str {
        match self {
            MeshFileError::Unreadable(t)
            | MeshFileError::Damaged(t)
            | MeshFileError::TooLarge(t)
            | MeshFileError::Empty(t)
            | MeshFileError::UnknownKind(t) => t,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            MeshFileError::Unreadable(_) => "file_unreadable",
            MeshFileError::Damaged(_) => "mesh_damaged",
            MeshFileError::TooLarge(_) => "mesh_too_large",
            MeshFileError::Empty(_) => "mesh_empty",
            MeshFileError::UnknownKind(_) => "mesh_format",
        }
    }

    fn hint(&self) -> String {
        match self {
            MeshFileError::Unreadable(_) => {
                "Check the path and that you may read the file.".to_owned()
            }
            MeshFileError::Damaged(_) => {
                "Write the file again from the program it came from, or try another mesh format."
                    .to_owned()
            }
            MeshFileError::TooLarge(_) => format!(
                "The limits are {MAX_TRIANGLES} triangles, a file of {} MB, and 3MF contents of {} MB. Reduce the mesh in the program it came from.",
                MAX_FILE_BYTES / (1024 * 1024),
                MAX_UNPACKED_BYTES / (1024 * 1024)
            ),
            MeshFileError::Empty(_) => {
                "Check that the file was written with the model in it.".to_owned()
            }
            MeshFileError::UnknownKind(_) => {
                "Mesh files are .stl, .3mf and .obj. A STEP, IGES or BREP file comes in as a solid with feature.add_import."
                    .to_owned()
            }
        }
    }

    /// As a command answers it, with the file's name in front.
    pub fn command_error(&self, path: &Path) -> CommandError {
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        CommandError::new(self.code(), format!("{name}: {}", self.text())).with_hint(self.hint())
    }
}

impl std::fmt::Display for MeshFileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.text())
    }
}

impl std::error::Error for MeshFileError {}

type Read3<T> = Result<T, MeshFileError>;

fn damaged<T>(text: impl Into<String>) -> Read3<T> {
    Err(MeshFileError::Damaged(text.into()))
}

fn too_many_triangles() -> MeshFileError {
    MeshFileError::TooLarge(format!(
        "it has more than {MAX_TRIANGLES} triangles, the most that is read"
    ))
}

/// Read a mesh file, by its extension.
pub fn read(path: &Path) -> Read3<MeshFile> {
    let Some(kind) = MeshKind::of(path) else {
        return Err(MeshFileError::UnknownKind(
            "this is not a mesh file (the name does not end in .stl, .3mf or .obj)".to_owned(),
        ));
    };
    let unreadable = |e: std::io::Error| {
        MeshFileError::Unreadable(match e.kind() {
            std::io::ErrorKind::NotFound => "there is no such file".to_owned(),
            std::io::ErrorKind::PermissionDenied => "you may not read this file".to_owned(),
            _ => format!("the file cannot be read ({e})"),
        })
    };
    // asked before it is opened: opening a pipe would wait for somebody to write to it
    let meta = std::fs::metadata(path).map_err(unreadable)?;
    if !meta.is_file() {
        return Err(MeshFileError::Unreadable(
            "this is not an ordinary file".to_owned(),
        ));
    }
    let too_large = || {
        MeshFileError::TooLarge(format!(
            "the file is larger than {} MB, the most that is read",
            MAX_FILE_BYTES / (1024 * 1024)
        ))
    };
    if meta.len() > MAX_FILE_BYTES {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    // (the file may grow while it is read)
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(unreadable)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(too_large());
    }
    read_bytes(&bytes, kind)
}

/// Read a mesh from the bytes of a file of this kind.
pub fn read_bytes(bytes: &[u8], kind: MeshKind) -> Read3<MeshFile> {
    if bytes.is_empty() {
        return damaged("the file is empty (0 bytes)");
    }
    let raw = match kind {
        MeshKind::Stl => stl::read(bytes)?,
        MeshKind::Obj => obj::read(bytes)?,
        MeshKind::ThreeMf => threemf::read(bytes)?,
    };
    raw.finish(kind)
}

/// What a reader hands over before the points are made one: each group with its own triangles.
#[derive(Default)]
struct Raw {
    unit: Option<ThreeMfUnit>,
    points: Vec<[f64; 3]>,
    triangles: Vec<[u32; 3]>,
    groups: Vec<(String, usize)>,
    warnings: Vec<String>,
}

impl Raw {
    /// The triangles from here on belong to a new group. A group without triangles is not kept.
    fn group(&mut self, name: &str) {
        let at = self.triangles.len();
        let name = short_name(name);
        let full = self.groups.len() >= MAX_GROUPS;
        match self.groups.last_mut() {
            Some(last) if last.1 == at => last.0 = name,
            _ if full => {}
            _ => self.groups.push((name, at)),
        }
    }

    fn finish(self, kind: MeshKind) -> Read3<MeshFile> {
        let Raw {
            unit,
            points,
            triangles,
            mut groups,
            mut warnings,
        } = self;
        if triangles.is_empty() {
            return Err(MeshFileError::Empty(
                "the file holds no triangles".to_owned(),
            ));
        }
        if let Some(i) = points
            .iter()
            .position(|p| p.iter().any(|c| !c.is_finite() || c.abs() > MAX_COORDINATE))
        {
            return damaged(format!(
                "point {} is ({}, {}, {}): a coordinate must be a number between -{MAX_COORDINATE:e} and {MAX_COORDINATE:e}",
                i + 1,
                points[i][0],
                points[i][1],
                points[i][2]
            ));
        }
        if groups.first().is_none_or(|g| g.1 > 0) {
            groups.insert(0, (String::new(), 0));
        }
        let mut out = MeshFile {
            kind,
            unit,
            points: Vec::new(),
            triangles: Vec::with_capacity(triangles.len()),
            groups: Vec::with_capacity(groups.len()),
            warnings: Vec::new(),
        };
        let mut dropped = 0usize;
        for (k, (name, first)) in groups.iter().enumerate() {
            let end = groups.get(k + 1).map_or(triangles.len(), |g| g.1);
            let start = out.triangles.len();
            // one number for each place, within the group: objects that touch stay apart
            let mut at: HashMap<[u64; 3], u32> = HashMap::new();
            for t in &triangles[*first..end] {
                let n = t.map(|i| {
                    let p = points[i as usize];
                    // (0 and -0 are the same place)
                    let key = p.map(|c| (c + 0.0).to_bits());
                    *at.entry(key).or_insert_with(|| {
                        out.points.push(p.map(|c| c + 0.0));
                        (out.points.len() - 1) as u32
                    })
                });
                if n[0] == n[1] || n[1] == n[2] || n[2] == n[0] {
                    dropped += 1;
                } else {
                    out.triangles.push(n);
                }
            }
            if out.triangles.len() > start {
                out.groups.push(MeshGroup {
                    name: if name.is_empty() {
                        format!("Object {}", out.groups.len() + 1)
                    } else {
                        name.clone()
                    },
                    first: start as u32,
                    count: (out.triangles.len() - start) as u32,
                });
            }
        }
        if out.triangles.is_empty() {
            return Err(MeshFileError::Empty(
                "every triangle in the file is only a line or a point".to_owned(),
            ));
        }
        if dropped > 0 {
            warnings.push(format!(
                "{dropped} triangle(s) that were only a line or a point were left out."
            ));
        }
        out.warnings = warnings;
        Ok(out)
    }
}

/// A name from a file as it is kept: one line, without control characters, 60 characters at most.
fn short_name(text: &str) -> String {
    text.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(60)
        .collect::<String>()
        .trim()
        .to_owned()
}
