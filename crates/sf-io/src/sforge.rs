//! The `.sforge` container.
//!
//! A ZIP archive of open formats, so any tool that reads ZIP and JSON can look
//! inside, and a file manager can show the preview:
//!
//! ```text
//! manifest.json          format, schema, kind, units, times, references
//! model/document.json    the model, every key in order
//! extra/<name>           further JSON members a document kind keeps apart
//! preview/thumbnail.png  256x256 preview
//! ```
//!
//! Reading starts with the manifest. A file that does not declare itself as
//! this format is refused by name, and one written by a newer schema is
//! refused outright rather than half read. Members this version does not know
//! are kept as bytes and written back. Writing goes to a temporary file that
//! replaces the target only once it is complete.

use std::path::Path;

use indexmap::IndexMap;
use serde_json::{Map, Value};
use sf_core::model::{DocKind, Document};

use crate::archive::{
    IoError, add_member, json_options, member_names, open_archive, read_member, shown,
    stored_options, to_json_bytes, write_atomically,
};

/// The `format` string this build writes into the manifest and requires when it reads one: a
/// fixed identifier of the format (see `sf_core::names`).
pub const FORMAT: &str = sf_core::names::DOCUMENT_FORMAT;

/// Newest schema this build writes and reads.
pub const SCHEMA: u32 = 1;

/// File extension, without the dot.
pub const EXTENSION: &str = "sforge";

/// Media type, for desktop file association.
pub const MIME: &str = "application/vnd.norseparacad.project+zip";

const MANIFEST: &str = "manifest.json";
const MODEL: &str = "model/document.json";
const THUMBNAIL: &str = "preview/thumbnail.png";
const EXTRA_DIR: &str = "extra/";

const KNOWN_MANIFEST_KEYS: [&str; 8] = [
    "format",
    "schema",
    "type",
    "units",
    "created",
    "modified",
    "application",
    "references",
];

/// Add the extension if the path has none of its own.
pub fn with_extension(path: &Path) -> std::path::PathBuf {
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
    {
        path.to_path_buf()
    } else {
        let mut s = path.as_os_str().to_owned();
        s.push(".");
        s.push(EXTENSION);
        s.into()
    }
}

fn manifest_value(doc: &Document) -> Value {
    let mut m = Map::new();
    m.insert("format".into(), FORMAT.into());
    m.insert("schema".into(), SCHEMA.into());
    m.insert("type".into(), doc.kind.as_str().into());
    m.insert("units".into(), doc.units.clone().into());
    m.insert("created".into(), doc.created.clone().into());
    m.insert("modified".into(), doc.modified.clone().into());
    m.insert("application".into(), doc.application.clone().into());
    m.insert("references".into(), Value::Array(doc.references.clone()));
    for (k, v) in &doc.manifest_extra {
        m.insert(k.clone(), v.clone());
    }
    Value::Object(m)
}

/// Write a document, replacing any file already at `path`.
pub fn write(path: &Path, doc: &Document) -> Result<(), IoError> {
    write_atomically(path, |zip| {
        add_member(
            zip,
            MANIFEST,
            &to_json_bytes(&manifest_value(doc)),
            json_options(),
        )?;
        add_member(
            zip,
            MODEL,
            &to_json_bytes(&Value::Object(doc.model.clone())),
            json_options(),
        )?;
        for (name, value) in &doc.extra {
            add_member(
                zip,
                &format!("{EXTRA_DIR}{name}"),
                &to_json_bytes(value),
                json_options(),
            )?;
        }
        if let Some(png) = &doc.thumbnail {
            add_member(zip, THUMBNAIL, png, stored_options())?;
        }
        for (name, bytes) in &doc.unknown_members {
            add_member(zip, name, bytes, stored_options())?;
        }
        Ok(())
    })
}

fn manifest_of(text: &[u8], path: &Path) -> Result<(Map<String, Value>, DocKind), IoError> {
    let raw: Map<String, Value> =
        serde_json::from_slice(text).map_err(|e| IoError::BadManifest {
            path: shown(path),
            detail: e.to_string(),
        })?;
    let format = raw.get("format").and_then(Value::as_str).unwrap_or("");
    if format != FORMAT {
        return Err(IoError::WrongFormat {
            path: shown(path),
            found: format.to_owned(),
        });
    }
    let schema = raw.get("schema").and_then(Value::as_u64).unwrap_or(0);
    if schema == 0 {
        return Err(IoError::NoVersion { path: shown(path) });
    }
    if schema > u64::from(SCHEMA) {
        return Err(IoError::NewerSchema {
            path: shown(path),
            found: schema as u32,
            supported: SCHEMA,
        });
    }
    let kind_text = raw.get("type").and_then(Value::as_str).unwrap_or("");
    let kind = DocKind::parse(kind_text).ok_or_else(|| IoError::UnknownType {
        path: shown(path),
        found: kind_text.to_owned(),
    })?;
    Ok((raw, kind))
}

/// The kind a file declares, without reading the model.
pub fn peek_kind(path: &Path) -> Result<DocKind, IoError> {
    let mut archive = open_archive(path)?;
    let text = read_member(&mut archive, MANIFEST, path)?
        .ok_or_else(|| IoError::NoManifest { path: shown(path) })?;
    Ok(manifest_of(&text, path)?.1)
}

/// Read a document. Fails if the file is not of the expected kind, when given.
pub fn read(path: &Path, expected: Option<DocKind>) -> Result<Document, IoError> {
    let mut archive = open_archive(path)?;
    let text = read_member(&mut archive, MANIFEST, path)?
        .ok_or_else(|| IoError::NoManifest { path: shown(path) })?;
    let (raw, kind) = manifest_of(&text, path)?;
    if let Some(want) = expected
        && want != kind
    {
        return Err(IoError::WrongKind {
            path: shown(path),
            found: kind.label().to_owned(),
            expected: want.label().to_owned(),
        });
    }
    let model_bytes = read_member(&mut archive, MODEL, path)?
        .ok_or_else(|| IoError::NoModel { path: shown(path) })?;
    let model: Map<String, Value> =
        serde_json::from_slice(&model_bytes).map_err(|e| IoError::BadModel {
            path: shown(path),
            detail: e.to_string(),
        })?;

    let mut doc = Document::new(kind);
    doc.model = model;
    doc.thumbnail = read_member(&mut archive, THUMBNAIL, path)?;
    let text_of = |k: &str| raw.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
    doc.units = text_of("units");
    doc.created = text_of("created");
    doc.modified = text_of("modified");
    doc.application = text_of("application");
    doc.references = raw
        .get("references")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    doc.manifest_extra = raw
        .iter()
        .filter(|(k, _)| !KNOWN_MANIFEST_KEYS.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();

    let names = member_names(&archive, path)?;
    let mut extra: IndexMap<String, Value> = IndexMap::new();
    let mut unknown: IndexMap<String, Vec<u8>> = IndexMap::new();
    for name in names {
        if matches!(name.as_str(), MANIFEST | MODEL | THUMBNAIL) || name.ends_with('/') {
            continue;
        }
        let Some(bytes) = read_member(&mut archive, &name, path)? else {
            continue;
        };
        match name.strip_prefix(EXTRA_DIR) {
            Some(short) => match serde_json::from_slice::<Value>(&bytes) {
                Ok(value) => {
                    extra.insert(short.to_owned(), value);
                }
                Err(_) => {
                    unknown.insert(name, bytes);
                }
            },
            None => {
                unknown.insert(name, bytes);
            }
        }
    }
    doc.extra = extra.into();
    doc.unknown_members = unknown;
    Ok(doc)
}
