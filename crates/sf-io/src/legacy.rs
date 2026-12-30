//! Reading documents written by the old Python app.
//!
//! These files say `"format": "DATUM"`, use the extensions below, and keep the
//! model in `geometry.json`. They are read forever and never written. This
//! module is on the branding guard's allow-list because the old names are
//! data, not product text.

use std::path::Path;

use indexmap::IndexMap;
use serde::Deserialize;
use serde_json::{Map, Value};
use sf_core::model::{DocKind, Document};

use crate::archive::{IoError, member_names, open_archive, read_member, shown};

/// The format string the old app (now called InventCraft) wrote into every manifest.
pub const LEGACY_FORMAT: &str = "DATUM";

/// Newest schema the old app wrote, and the newest this reader accepts.
pub const LEGACY_SCHEMA: u32 = 1;

/// Extensions of the four old document types, lower case.
pub const LEGACY_EXTENSIONS: [&str; 4] = ["pdat", "adat", "cdat", "ddat"];

/// Extension of the oldest layout: a plain JSON part.
pub const OLDEST_EXTENSION: &str = "forge";

/// What a legacy `manifest.json` carries that the first version needed.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct LegacyManifest {
    pub format: String,
    pub version: u32,
    #[serde(rename = "type", default = "default_type")]
    pub doc_type: String,
    #[serde(default = "default_units")]
    pub units: String,
}

fn default_type() -> String {
    "part".to_owned()
}

fn default_units() -> String {
    "mm".to_owned()
}

/// A legacy document, with how far it had to be brought forward.
#[derive(Debug, Clone, PartialEq)]
pub struct LegacyFile {
    pub document: Document,
    /// The schema it was written under, when that was older than current.
    pub migrated_from: Option<u32>,
}

fn parse_manifest(
    text: &[u8],
    path: &Path,
) -> Result<(LegacyManifest, Map<String, Value>), IoError> {
    let raw: Map<String, Value> =
        serde_json::from_slice(text).map_err(|e| IoError::BadManifest {
            path: shown(path),
            detail: e.to_string(),
        })?;
    let manifest: LegacyManifest =
        serde_json::from_value(Value::Object(raw.clone())).map_err(|e| IoError::BadManifest {
            path: shown(path),
            detail: e.to_string(),
        })?;
    if manifest.format != LEGACY_FORMAT {
        return Err(IoError::WrongFormat {
            path: shown(path),
            found: manifest.format,
        });
    }
    if manifest.version == 0 {
        return Err(IoError::NoVersion { path: shown(path) });
    }
    if manifest.version > LEGACY_SCHEMA {
        return Err(IoError::NewerSchema {
            path: shown(path),
            found: manifest.version,
            supported: LEGACY_SCHEMA,
        });
    }
    if DocKind::parse(&manifest.doc_type).is_none() {
        return Err(IoError::UnknownType {
            path: shown(path),
            found: manifest.doc_type,
        });
    }
    Ok((manifest, raw))
}

/// Read and validate only the manifest, enough to decide whether to open.
pub fn read_manifest(path: &Path) -> Result<LegacyManifest, IoError> {
    let mut archive = open_archive(path)?;
    let text = read_member(&mut archive, "manifest.json", path)?
        .ok_or_else(|| IoError::NoManifest { path: shown(path) })?;
    Ok(parse_manifest(&text, path)?.0)
}

fn text_of(raw: &Map<String, Value>, key: &str) -> String {
    raw.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

/// Open an old document of any of the four kinds, or the oldest `.forge` part.
pub fn read(path: &Path) -> Result<LegacyFile, IoError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    if ext == OLDEST_EXTENSION {
        return read_oldest(path);
    }
    let mut archive = open_archive(path)?;
    let text = read_member(&mut archive, "manifest.json", path)?
        .ok_or_else(|| IoError::NoManifest { path: shown(path) })?;
    let (manifest, raw) = parse_manifest(&text, path)?;
    let kind = DocKind::parse(&manifest.doc_type).expect("checked in parse_manifest");

    let geometry = read_member(&mut archive, "geometry.json", path)?
        .ok_or_else(|| IoError::NoModel { path: shown(path) })?;
    let model: Map<String, Value> =
        serde_json::from_slice(&geometry).map_err(|e| IoError::BadModel {
            path: shown(path),
            detail: e.to_string(),
        })?;
    let thumbnail = read_member(&mut archive, "thumbnail.png", path)?;

    // other JSON members, in archive order; anything else is not carried
    let mut extra: IndexMap<String, Value> = IndexMap::new();
    let names = member_names(&archive, path)?;
    for name in names {
        if matches!(
            name.as_str(),
            "manifest.json" | "geometry.json" | "thumbnail.png"
        ) || !name.ends_with(".json")
        {
            continue;
        }
        if let Some(bytes) = read_member(&mut archive, &name, path)?
            && let Ok(value) = serde_json::from_slice::<Value>(&bytes)
        {
            extra.insert(name, value);
        }
    }

    let known = [
        "format",
        "version",
        "type",
        "units",
        "created",
        "modified",
        "application",
        "references",
    ];
    let manifest_extra: Map<String, Value> = raw
        .iter()
        .filter(|(k, _)| !known.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();

    Ok(LegacyFile {
        document: Document {
            kind,
            units: manifest.units,
            created: text_of(&raw, "created"),
            modified: text_of(&raw, "modified"),
            application: text_of(&raw, "application"),
            references: raw
                .get("references")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
            model,
            extra: extra.into(),
            unknown_members: IndexMap::new(),
            manifest_extra,
            thumbnail,
        },
        migrated_from: None,
    })
}

/// The oldest layout: one plain JSON object, always a part.
fn read_oldest(path: &Path) -> Result<LegacyFile, IoError> {
    let bytes = std::fs::read(path).map_err(|source| IoError::Io {
        path: shown(path),
        source,
    })?;
    let mut data: Map<String, Value> =
        serde_json::from_slice(&bytes).map_err(|e| IoError::BadModel {
            path: shown(path),
            detail: e.to_string(),
        })?;
    if data.get("format").and_then(Value::as_str) != Some("forge-part") {
        return Err(IoError::WrongFormat {
            path: shown(path),
            found: text_of(&data, "format"),
        });
    }
    // 0 -> 1: the flat JSON becomes the model; fill what newer code expects
    data.shift_remove("format");
    data.shift_remove("version");
    data.entry("parameters")
        .or_insert_with(|| Value::Array(vec![]));
    data.entry("features")
        .or_insert_with(|| Value::Array(vec![]));
    data.entry("hidden_planes")
        .or_insert_with(|| Value::Array(vec![]));
    data.entry("origin_autohidden")
        .or_insert(Value::Bool(false));
    let mut doc = Document::new(DocKind::Part);
    doc.units = data
        .get("units")
        .and_then(Value::as_str)
        .unwrap_or("mm")
        .to_owned();
    doc.model = data;
    Ok(LegacyFile {
        document: doc,
        migrated_from: Some(0),
    })
}
