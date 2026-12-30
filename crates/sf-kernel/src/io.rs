//! Reading and writing CAD files: STEP, IGES, BREP, and STL (write only).
//!
//! What is read comes back as one shape: a file with several roots becomes a
//! compound. What is written follows the old app: STEP as AP214 in millimetres,
//! IGES in millimetres, STL meshed to 0.05 mm and 0.3 rad unless told otherwise.
//! A STEP file that holds an assembly is read as one body here; reading it as an
//! assembly of parts is a separate step.

use std::path::Path;
use std::sync::{Mutex, PoisonError};

use crate::error::{KernelError, fail};
use crate::ffi;
use crate::shape::Shape;

/// OpenCASCADE's STEP and IGES translators keep their settings in global state
/// and are not safe to run from two threads at once: eight threads reading and
/// writing files together crashed the process every time without this. So they
/// take turns. Everything else in the kernel runs in parallel as before.
static TRANSLATORS: Mutex<()> = Mutex::new(());

pub(crate) fn one_at_a_time<T>(work: impl FnOnce() -> T) -> T {
    let _turn = TRANSLATORS.lock().unwrap_or_else(PoisonError::into_inner);
    work()
}

fn extension(path: &Path) -> String {
    path.extension().map_or_else(String::new, |e| {
        format!(".{}", e.to_string_lossy().to_lowercase())
    })
}

fn path_text(path: &Path) -> Result<&str, KernelError> {
    path.to_str()
        .ok_or_else(|| KernelError("the path is not valid text".to_owned()))
}

fn wrap(p: cxx::UniquePtr<ffi::Shape>) -> Shape {
    Shape::from_ptr(p)
}

pub fn read_step(path: &Path) -> Result<Shape, KernelError> {
    let text = path_text(path)?;
    Ok(wrap(one_at_a_time(|| ffi::read_step(text))?))
}

pub fn read_iges(path: &Path) -> Result<Shape, KernelError> {
    let text = path_text(path)?;
    Ok(wrap(one_at_a_time(|| ffi::read_iges(text))?))
}

pub fn read_brep(path: &Path) -> Result<Shape, KernelError> {
    Ok(wrap(ffi::read_brep_file(path_text(path)?)?))
}

/// Read a shape from a file, by its extension.
pub fn read_shape(path: &Path) -> Result<Shape, KernelError> {
    if !path.exists() {
        return Err(KernelError(format!("file not found: {}", path.display())));
    }
    match extension(path).as_str() {
        ".step" | ".stp" => read_step(path),
        ".iges" | ".igs" => read_iges(path),
        ".brep" | ".brp" => read_brep(path),
        other => Err(KernelError(format!("unsupported import format: {other}"))),
    }
}

pub fn write_step(shape: &Shape, path: &Path) -> Result<(), KernelError> {
    let text = path_text(path)?;
    Ok(one_at_a_time(|| ffi::write_step(shape.raw(), text))?)
}

pub fn write_iges(shape: &Shape, path: &Path) -> Result<(), KernelError> {
    let text = path_text(path)?;
    Ok(one_at_a_time(|| ffi::write_iges(shape.raw(), text))?)
}

/// How an STL file is meshed and written.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StlOptions {
    /// Largest distance from the surface, in millimetres.
    pub deflection: f64,
    /// Largest angle between neighbouring facets, in radians.
    pub angular: f64,
    /// Text instead of binary.
    pub ascii: bool,
}

impl Default for StlOptions {
    fn default() -> Self {
        StlOptions {
            deflection: 0.05,
            angular: 0.3,
            ascii: false,
        }
    }
}

/// Write the shape as STL. This meshes the shape in place at the quality asked.
pub fn write_stl(shape: &Shape, path: &Path, options: StlOptions) -> Result<(), KernelError> {
    if options.deflection <= 0.0 || options.angular <= 0.0 {
        return fail("STL deflection and angle must be positive");
    }
    Ok(ffi::write_stl(
        shape.raw(),
        path_text(path)?,
        options.deflection,
        options.angular,
        options.ascii,
    )?)
}

pub fn write_brep(shape: &Shape, path: &Path) -> Result<(), KernelError> {
    Ok(ffi::write_brep_file(shape.raw(), path_text(path)?)?)
}

/// Write a shape to a file, by its extension.
pub fn write_shape(shape: &Shape, path: &Path) -> Result<(), KernelError> {
    match extension(path).as_str() {
        ".step" | ".stp" => write_step(shape, path),
        ".iges" | ".igs" => write_iges(shape, path),
        ".stl" => write_stl(shape, path, StlOptions::default()),
        ".brep" | ".brp" => write_brep(shape, path),
        other => Err(KernelError(format!("unsupported export format: {other}"))),
    }
}
