//! What every export has in common: a clear error when a file cannot be written (what failed,
//! which file, what to do), a generic 3MF writer with a unit and a colour, and the resolution
//! chunk of a PNG. The commands that make the files live in the crates that know the models;
//! they call these.

use std::io::{Cursor, Write};
use std::path::Path;

use sf_core::command::CommandError;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

// ------------------------------------------------------------------ errors

/// The error for a file that could not be written: names the kind of file, the path and the
/// reason in words, and says what to do about it.
pub fn write_failure(what: &str, path: &Path, e: &std::io::Error) -> CommandError {
    use std::io::ErrorKind as K;
    let dir = path
        .parent()
        .map_or_else(String::new, |p| p.display().to_string());
    let (reason, hint) = match e.kind() {
        K::NotFound => (
            "the folder does not exist".to_owned(),
            format!("Create the folder {dir} first, or choose a file in a folder that exists."),
        ),
        K::PermissionDenied => (
            "you are not allowed to write there".to_owned(),
            "Choose a folder you can write to, or change who may write to this one.".to_owned(),
        ),
        K::IsADirectory => (
            "the name is a folder".to_owned(),
            "Give the file a name that is not a folder's.".to_owned(),
        ),
        K::StorageFull => (
            "the disk is full".to_owned(),
            "Free some space, or choose another disk.".to_owned(),
        ),
        K::ReadOnlyFilesystem => (
            "the disk is read-only".to_owned(),
            "Choose a folder on a disk that can be written to.".to_owned(),
        ),
        K::NotADirectory => (
            "a part of the path is a file, not a folder".to_owned(),
            "Check the path: every part before the file name has to be a folder.".to_owned(),
        ),
        _ => (
            e.to_string(),
            "Check the path and try again, or choose another place.".to_owned(),
        ),
    };
    CommandError::new(
        "file_error",
        format!(
            "Could not write the {what} file {}: {reason}.",
            path.display()
        ),
    )
    .with_hint(hint)
}

/// Check, before the work of making a file, that it can have somewhere to go: the folder
/// exists and is a folder, and the name is not a folder.
pub fn check_destination(what: &str, path: &Path) -> Result<(), CommandError> {
    use std::io::{Error, ErrorKind};
    if path.is_dir() {
        return Err(write_failure(
            what,
            path,
            &Error::from(ErrorKind::IsADirectory),
        ));
    }
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        if !parent.exists() {
            return Err(write_failure(what, path, &Error::from(ErrorKind::NotFound)));
        }
        if !parent.is_dir() {
            return Err(write_failure(
                what,
                path,
                &Error::from(ErrorKind::NotADirectory),
            ));
        }
    }
    Ok(())
}

/// Write the bytes of an export, with the clear error when it fails.
pub fn write_export(what: &str, path: &Path, bytes: &[u8]) -> Result<(), CommandError> {
    check_destination(what, path)?;
    std::fs::write(path, bytes).map_err(|e| write_failure(what, path, &e))
}

/// The error for an export of nothing: what was asked for, why there is nothing, what to do.
pub fn nothing_to_write(what: &str, why: &str, hint: &str) -> CommandError {
    CommandError::new(
        "nothing_to_export",
        format!("There is nothing to write as {what}: {why}"),
    )
    .with_hint(hint)
}

// ------------------------------------------------------------------ 3MF

/// The units a 3MF file can say its numbers are in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThreeMfUnit {
    Micron,
    #[default]
    Millimeter,
    Centimeter,
    Meter,
    Inch,
    Foot,
}

impl ThreeMfUnit {
    pub const ALL: [ThreeMfUnit; 6] = [
        ThreeMfUnit::Micron,
        ThreeMfUnit::Millimeter,
        ThreeMfUnit::Centimeter,
        ThreeMfUnit::Meter,
        ThreeMfUnit::Inch,
        ThreeMfUnit::Foot,
    ];

    /// The word the file's `unit` attribute holds.
    pub fn attribute(self) -> &'static str {
        match self {
            ThreeMfUnit::Micron => "micron",
            ThreeMfUnit::Millimeter => "millimeter",
            ThreeMfUnit::Centimeter => "centimeter",
            ThreeMfUnit::Meter => "meter",
            ThreeMfUnit::Inch => "inch",
            ThreeMfUnit::Foot => "foot",
        }
    }

    /// Millimetres in one of the unit.
    pub fn mm(self) -> f64 {
        match self {
            ThreeMfUnit::Micron => 0.001,
            ThreeMfUnit::Millimeter => 1.0,
            ThreeMfUnit::Centimeter => 10.0,
            ThreeMfUnit::Meter => 1000.0,
            ThreeMfUnit::Inch => 25.4,
            ThreeMfUnit::Foot => 304.8,
        }
    }

    /// The unit by a name as a person writes it (`mm`, `inch`, `in`, `um` ...).
    pub fn parse(text: &str) -> Option<ThreeMfUnit> {
        Some(match text.trim().to_lowercase().as_str() {
            "micron" | "um" | "µm" => ThreeMfUnit::Micron,
            "mm" | "millimeter" | "millimetre" | "millimeters" | "millimetres" => {
                ThreeMfUnit::Millimeter
            }
            "cm" | "centimeter" | "centimetre" => ThreeMfUnit::Centimeter,
            "m" | "meter" | "metre" => ThreeMfUnit::Meter,
            "in" | "inch" | "inches" => ThreeMfUnit::Inch,
            "ft" | "foot" | "feet" => ThreeMfUnit::Foot,
            _ => return None,
        })
    }
}

/// A mesh given in millimetres as a 3MF file in `unit`: the numbers are divided by the unit's
/// size in millimetres, and the file says the unit. With `colour` ("#rrggbb") the object gets a
/// base material of that display colour. One mesh object, one build item.
pub fn three_mf(
    points_mm: &[[f64; 3]],
    triangles: &[[u32; 3]],
    unit: ThreeMfUnit,
    colour: Option<&str>,
    name: &str,
) -> Result<Vec<u8>, CommandError> {
    let bad = |m: String| CommandError::new("export_failed", m);
    if let Some(t) = triangles
        .iter()
        .position(|t| t.iter().any(|&i| i as usize >= points_mm.len()))
    {
        return Err(bad(format!(
            "Triangle {} points at a vertex that is not there.",
            t + 1
        )));
    }
    if let Some(p) = points_mm
        .iter()
        .position(|p| p.iter().any(|v| !v.is_finite()))
    {
        return Err(bad(format!("Vertex {} is not a finite number.", p + 1)));
    }
    let colour = match colour {
        None => None,
        Some(c) => {
            let h = c.trim().trim_start_matches('#');
            if h.len() != 6 || !h.chars().all(|ch| ch.is_ascii_hexdigit()) {
                return Err(
                    CommandError::new("invalid_input", format!("`{c}` is not a colour."))
                        .with_hint("Write the colour as #rrggbb, for example #c0392b."),
                );
            }
            Some(format!("#{}", h.to_uppercase()))
        }
    };
    let k = 1.0 / unit.mm();
    let safe: String = name
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | '&' | '"' | '\''))
        .collect();
    let mut model = String::new();
    model.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    model.push_str(&format!(
        "<model unit=\"{}\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n",
        unit.attribute()
    ));
    model.push_str("<resources>\n");
    let object = if let Some(c) = &colour {
        model.push_str(&format!(
            "<basematerials id=\"2\"><base name=\"colour\" displaycolor=\"{c}\"/></basematerials>\n"
        ));
        "<object id=\"1\" type=\"model\" pid=\"2\" pindex=\"0\""
    } else {
        "<object id=\"1\" type=\"model\""
    };
    model.push_str(object);
    if !safe.is_empty() {
        model.push_str(&format!(" name=\"{safe}\""));
    }
    model.push_str(">\n<mesh>\n<vertices>\n");
    for p in points_mm {
        model.push_str(&format!(
            "<vertex x=\"{}\" y=\"{}\" z=\"{}\"/>\n",
            p[0] * k,
            p[1] * k,
            p[2] * k
        ));
    }
    model.push_str("</vertices>\n<triangles>\n");
    for t in triangles {
        model.push_str(&format!(
            "<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>\n",
            t[0], t[1], t[2]
        ));
    }
    model.push_str("</triangles>\n</mesh>\n</object>\n</resources>\n");
    model.push_str("<build>\n<item objectid=\"1\"/>\n</build>\n</model>\n");

    let content_types = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\n<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\n<Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/>\n</Types>\n";
    let rels = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n<Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/>\n</Relationships>\n";
    let zipped = |e: zip::result::ZipError| bad(e.to_string());
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(DateTime::default());
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (file, body) in [
        ("[Content_Types].xml", content_types),
        ("_rels/.rels", rels),
        ("3D/3dmodel.model", model.as_str()),
    ] {
        zip.start_file(file, options).map_err(zipped)?;
        zip.write_all(body.as_bytes())
            .map_err(|e| bad(e.to_string()))?;
    }
    Ok(zip.finish().map_err(zipped)?.into_inner())
}

// ------------------------------------------------------------------ PNG resolution

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// A PNG with its resolution written into it (a `pHYs` chunk, dots to the inch), so a program
/// that prints or places it knows the size on paper. The picture is not touched. A PNG that
/// already has the chunk, or is not a PNG, comes back as it was.
pub fn png_with_dpi(png: &[u8], dpi: f64) -> Vec<u8> {
    const SIG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    // signature, then IHDR: 4 length + 4 type + 13 data + 4 crc
    let after_ihdr = SIG.len() + 4 + 4 + 13 + 4;
    if png.len() < after_ihdr || &png[..SIG.len()] != SIG || &png[12..16] != b"IHDR" {
        return png.to_vec();
    }
    if png.windows(4).any(|w| w == b"pHYs") {
        return png.to_vec();
    }
    let per_metre = (dpi / 0.0254).round() as u32;
    let mut chunk = Vec::with_capacity(21);
    chunk.extend_from_slice(&9u32.to_be_bytes());
    chunk.extend_from_slice(b"pHYs");
    chunk.extend_from_slice(&per_metre.to_be_bytes());
    chunk.extend_from_slice(&per_metre.to_be_bytes());
    chunk.push(1);
    let crc = crc32(&chunk[4..]);
    chunk.extend_from_slice(&crc.to_be_bytes());
    let mut out = Vec::with_capacity(png.len() + chunk.len());
    out.extend_from_slice(&png[..after_ihdr]);
    out.extend_from_slice(&chunk);
    out.extend_from_slice(&png[after_ihdr..]);
    out
}
