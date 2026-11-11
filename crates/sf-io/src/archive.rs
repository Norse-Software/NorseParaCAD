//! Shared ZIP helpers and the error type.

use std::io::{Read, Write};
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipArchive, ZipWriter};

#[derive(Debug, thiserror::Error)]
pub enum IoError {
    #[error("cannot open {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("{path} is not a document (it is not a ZIP archive)")]
    NotArchive { path: String },
    #[error("{path} is damaged: {detail}")]
    Damaged { path: String, detail: String },
    #[error("{path} has no manifest, so it is not a document this program reads")]
    NoManifest { path: String },
    #[error("{path}: the manifest is unreadable: {detail}")]
    BadManifest { path: String, detail: String },
    #[error("{path} declares format {found:?}, which this program does not read")]
    WrongFormat { path: String, found: String },
    #[error("{path} has no schema version in its manifest")]
    NoVersion { path: String },
    #[error(
        "{path} was written by a newer version (file schema {found}, this build reads up to {supported}). Update to open it."
    )]
    NewerSchema {
        path: String,
        found: u32,
        supported: u32,
    },
    #[error("{path} declares an unknown document type {found:?}")]
    UnknownType { path: String, found: String },
    #[error("{path} has a manifest but no model data")]
    NoModel { path: String },
    #[error("{path}: the model data is unreadable: {detail}")]
    BadModel { path: String, detail: String },
    #[error("{path} is a {found}, not a {expected}")]
    WrongKind {
        path: String,
        found: String,
        expected: String,
    },
    #[error("could not write {path}: {detail}")]
    Write { path: String, detail: String },
}

pub(crate) fn shown(path: &Path) -> String {
    path.display().to_string()
}

pub(crate) fn open_archive(path: &Path) -> Result<ZipArchive<std::fs::File>, IoError> {
    let file = std::fs::File::open(path).map_err(|source| IoError::Io {
        path: shown(path),
        source,
    })?;
    ZipArchive::new(file).map_err(|e| match e {
        zip::result::ZipError::InvalidArchive(_) | zip::result::ZipError::UnsupportedArchive(_) => {
            let bytes = std::fs::metadata(path).map_or(0, |m| m.len());
            if bytes == 0 || std::fs::read(path).is_ok_and(|b| !b.starts_with(b"PK")) {
                IoError::NotArchive { path: shown(path) }
            } else {
                IoError::Damaged {
                    path: shown(path),
                    detail: e.to_string(),
                }
            }
        }
        other => IoError::Damaged {
            path: shown(path),
            detail: other.to_string(),
        },
    })
}

pub(crate) fn read_member(
    archive: &mut ZipArchive<std::fs::File>,
    name: &str,
    path: &Path,
) -> Result<Option<Vec<u8>>, IoError> {
    let mut entry = match archive.by_name(name) {
        Ok(entry) => entry,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => {
            return Err(IoError::Damaged {
                path: shown(path),
                detail: e.to_string(),
            });
        }
    };
    let mut bytes = Vec::new();
    entry
        .read_to_end(&mut bytes)
        .map_err(|e| IoError::Damaged {
            path: shown(path),
            detail: format!("{name}: {e}"),
        })?;
    Ok(Some(bytes))
}

/// JSON text, indented one space, as the old app wrote it.
pub(crate) fn to_json_bytes(value: &serde_json::Value) -> Vec<u8> {
    let mut out = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(b" ");
    let mut ser = serde_json::Serializer::with_formatter(&mut out, fmt);
    serde::Serialize::serialize(value, &mut ser).expect("a JSON value always serialises");
    out
}

/// Fixed member time (the ZIP epoch), so the same document always gives the
/// same bytes.
fn member_time() -> DateTime {
    DateTime::default()
}

/// Names of everything in the archive, in archive order.
pub(crate) fn member_names(
    archive: &ZipArchive<std::fs::File>,
    path: &Path,
) -> Result<Vec<String>, IoError> {
    archive
        .file_names()
        .map(|n| n.map(std::borrow::Cow::into_owned))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| IoError::Damaged {
            path: shown(path),
            detail: e.to_string(),
        })
}

pub(crate) fn json_options() -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(1))
        .last_modified_time(member_time())
}

pub(crate) fn stored_options() -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .last_modified_time(member_time())
}

pub(crate) fn add_member(
    zip: &mut ZipWriter<std::fs::File>,
    name: &str,
    bytes: &[u8],
    options: SimpleFileOptions,
) -> Result<(), String> {
    zip.start_file(name, options)
        .map_err(|e| format!("{name}: {e}"))?;
    zip.write_all(bytes).map_err(|e| format!("{name}: {e}"))
}

/// Write beside the target, then swap into place, so a failure never destroys
/// the file already on disk.
pub(crate) fn write_atomically(
    target: &Path,
    fill: impl FnOnce(&mut ZipWriter<std::fs::File>) -> Result<(), String>,
) -> Result<(), IoError> {
    let mut temp = target.as_os_str().to_owned();
    temp.push(".saving");
    let temp = std::path::PathBuf::from(temp);
    let fail = |detail: String| IoError::Write {
        path: shown(target),
        detail,
    };
    let result = (|| {
        let file = std::fs::File::create(&temp).map_err(|e| e.to_string())?;
        let mut zip = ZipWriter::new(file);
        fill(&mut zip)?;
        let file = zip.finish().map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        std::fs::rename(&temp, target).map_err(|e| e.to_string())
    })();
    if let Err(detail) = result {
        let _ = std::fs::remove_file(&temp);
        return Err(fail(detail));
    }
    Ok(())
}
