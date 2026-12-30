//! File writers: binary STL, 3MF, OBJ (+ MTL) and glTF 2.0 binary (.glb).
//!
//! All coordinates are millimetres with Z up, as in the mesh. STL, 3MF and OBJ keep that.
//! glTF fixes metres and Y up, so the .glb writer converts: (x, y, z) mm becomes
//! (x, z, -y) / 1000 (a pure rotation plus scale, the winding stays outward).

use std::fmt;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use serde_json::json;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

use super::{Mesh, P3, cross, norm, sub};

#[derive(Debug)]
pub enum ExportError {
    Io(std::io::Error),
    /// A triangle refers to a point that does not exist.
    BadIndex {
        triangle: usize,
    },
    /// A coordinate is NaN or infinite.
    NotFinite {
        point: usize,
    },
    /// The ZIP container could not be written.
    Archive(String),
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExportError::Io(e) => write!(f, "cannot write the file: {e}"),
            ExportError::BadIndex { triangle } => {
                write!(
                    f,
                    "triangle {triangle} refers to a point that does not exist"
                )
            }
            ExportError::NotFinite { point } => {
                write!(
                    f,
                    "point {point} has a coordinate that is not a finite number"
                )
            }
            ExportError::Archive(m) => write!(f, "cannot write the archive: {m}"),
        }
    }
}

impl std::error::Error for ExportError {}

impl From<std::io::Error> for ExportError {
    fn from(e: std::io::Error) -> Self {
        ExportError::Io(e)
    }
}

/// Surface look for OBJ/MTL and glTF.
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    pub name: String,
    /// Diffuse / base colour, red green blue alpha, each 0..1.
    pub base_color: [f64; 4],
    pub metallic: f64,
    pub roughness: f64,
}

impl Default for Material {
    fn default() -> Self {
        Material {
            name: "default".to_string(),
            base_color: [0.8, 0.8, 0.8, 1.0],
            metallic: 0.0,
            roughness: 0.5,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    Stl,
    ThreeMf,
    Obj,
    Glb,
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            ExportFormat::Stl => "stl",
            ExportFormat::ThreeMf => "3mf",
            ExportFormat::Obj => "obj",
            ExportFormat::Glb => "glb",
        }
    }
}

fn validate(mesh: &Mesh) -> Result<(), ExportError> {
    if let Err(triangle) = mesh.check_indices() {
        return Err(ExportError::BadIndex { triangle });
    }
    if let Some(point) = mesh
        .points
        .iter()
        .position(|p| p.iter().any(|v| !v.is_finite()))
    {
        return Err(ExportError::NotFinite { point });
    }
    Ok(())
}

fn unit_or_zero(n: P3) -> P3 {
    let l = norm(n);
    if l > 0.0 {
        [n[0] / l, n[1] / l, n[2] / l]
    } else {
        [0.0; 3]
    }
}

fn face_normal(mesh: &Mesh, t: usize) -> P3 {
    let [a, b, c] = mesh.corners(t);
    unit_or_zero(cross(sub(b, a), sub(c, a)))
}

/// Binary STL: 80 byte header, triangle count, then per triangle the normal, three
/// points (little-endian f32) and a zero attribute word.
pub fn stl_bytes(mesh: &Mesh) -> Result<Vec<u8>, ExportError> {
    validate(mesh)?;
    let mut out = Vec::with_capacity(84 + 50 * mesh.triangles.len());
    let mut header = [0u8; 80];
    let text = b"binary STL written by Norse ParaCAD, millimetres";
    header[..text.len()].copy_from_slice(text);
    out.extend_from_slice(&header);
    out.extend_from_slice(&(mesh.triangles.len() as u32).to_le_bytes());
    for t in 0..mesh.triangles.len() {
        let n = face_normal(mesh, t);
        for v in n {
            out.extend_from_slice(&(v as f32).to_le_bytes());
        }
        for p in mesh.corners(t) {
            for v in p {
                out.extend_from_slice(&(v as f32).to_le_bytes());
            }
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    Ok(out)
}

/// Text STL: `solid <name>`, then a `facet normal` with its `outer loop` of three vertices per
/// triangle, then `endsolid <name>`. Millimetres, as the binary one (STL itself names no unit).
pub fn stl_ascii(mesh: &Mesh, name: &str) -> Result<String, ExportError> {
    validate(mesh)?;
    // the name is one word on the `solid` line
    let name: String = name
        .chars()
        .map(|c| if c.is_ascii_graphic() { c } else { '_' })
        .collect();
    let name = if name.is_empty() {
        "part".to_owned()
    } else {
        name
    };
    let mut out = String::with_capacity(64 + 260 * mesh.triangles.len());
    out.push_str(&format!("solid {name}\n"));
    for t in 0..mesh.triangles.len() {
        let n = face_normal(mesh, t);
        out.push_str(&format!(
            "  facet normal {:e} {:e} {:e}\n    outer loop\n",
            n[0] as f32, n[1] as f32, n[2] as f32
        ));
        for p in mesh.corners(t) {
            out.push_str(&format!(
                "      vertex {:e} {:e} {:e}\n",
                p[0] as f32, p[1] as f32, p[2] as f32
            ));
        }
        out.push_str("    endloop\n  endfacet\n");
    }
    out.push_str(&format!("endsolid {name}\n"));
    Ok(out)
}

/// 3MF: a ZIP with `[Content_Types].xml`, `_rels/.rels` and `3D/3dmodel.model` (unit
/// millimetre, one mesh object, one build item).
pub fn three_mf_bytes(mesh: &Mesh) -> Result<Vec<u8>, ExportError> {
    validate(mesh)?;
    let mut model = String::new();
    model.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    model.push_str("<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n");
    model.push_str("<resources>\n<object id=\"1\" type=\"model\">\n<mesh>\n<vertices>\n");
    for p in &mesh.points {
        model.push_str(&format!(
            "<vertex x=\"{}\" y=\"{}\" z=\"{}\"/>\n",
            p[0], p[1], p[2]
        ));
    }
    model.push_str("</vertices>\n<triangles>\n");
    for t in &mesh.triangles {
        model.push_str(&format!(
            "<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>\n",
            t[0], t[1], t[2]
        ));
    }
    model.push_str("</triangles>\n</mesh>\n</object>\n</resources>\n");
    model.push_str("<build>\n<item objectid=\"1\"/>\n</build>\n</model>\n");

    let content_types = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\n<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\n<Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/>\n</Types>\n";
    let rels = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n<Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/>\n</Relationships>\n";

    let archive = |e: zip::result::ZipError| ExportError::Archive(e.to_string());
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(DateTime::default());
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, body) in [
        ("[Content_Types].xml", content_types),
        ("_rels/.rels", rels),
        ("3D/3dmodel.model", model.as_str()),
    ] {
        zip.start_file(name, options).map_err(archive)?;
        zip.write_all(body.as_bytes())?;
    }
    Ok(zip.finish().map_err(archive)?.into_inner())
}

fn mtl_name(m: &Material) -> String {
    // names are single tokens in these files
    let s: String = m
        .name
        .chars()
        .map(|c| if c.is_whitespace() { '_' } else { c })
        .collect();
    if s.is_empty() {
        "material".to_string()
    } else {
        s
    }
}

/// OBJ text: points, one normal per triangle, faces as `v//vn` (indices from 1). With
/// `mtl_file` the file starts with `mtllib` and uses the material `material`.
pub fn obj_text(mesh: &Mesh, material: Option<(&str, &Material)>) -> Result<String, ExportError> {
    validate(mesh)?;
    let mut s = String::from("# Norse ParaCAD, millimetres\n");
    if let Some((file, m)) = material {
        s.push_str(&format!("mtllib {file}\nusemtl {}\n", mtl_name(m)));
    }
    s.push_str("o mesh\n");
    for p in &mesh.points {
        s.push_str(&format!("v {} {} {}\n", p[0], p[1], p[2]));
    }
    for t in 0..mesh.triangles.len() {
        let n = face_normal(mesh, t);
        s.push_str(&format!("vn {} {} {}\n", n[0], n[1], n[2]));
    }
    for (t, tri) in mesh.triangles.iter().enumerate() {
        s.push_str(&format!(
            "f {}//{} {}//{} {}//{}\n",
            tri[0] + 1,
            t + 1,
            tri[1] + 1,
            t + 1,
            tri[2] + 1,
            t + 1
        ));
    }
    Ok(s)
}

/// The matching MTL: name, diffuse colour `Kd`, opacity `d`, metallic and roughness as
/// the common `Pm` / `Pr` extension keys.
pub fn mtl_text(m: &Material) -> String {
    format!(
        "newmtl {}\nKd {} {} {}\nd {}\nPm {}\nPr {}\n",
        mtl_name(m),
        m.base_color[0],
        m.base_color[1],
        m.base_color[2],
        m.base_color[3],
        m.metallic,
        m.roughness
    )
}

/// glTF 2.0 binary. One mesh primitive with POSITION, NORMAL and indices, one PBR
/// material. Points are written per triangle (3 per triangle) so normals stay flat.
/// Layout: 12 byte header, JSON chunk padded with spaces to 4 bytes, BIN chunk padded
/// with zeros to 4 bytes.
pub fn glb_bytes(mesh: &Mesh, material: &Material) -> Result<Vec<u8>, ExportError> {
    validate(mesh)?;
    const SCALE: f64 = 0.001;
    let conv = |p: P3| -> [f32; 3] {
        [
            (p[0] * SCALE) as f32,
            (p[2] * SCALE) as f32,
            (-p[1] * SCALE) as f32,
        ]
    };
    let nt = mesh.triangles.len();
    let mut positions: Vec<u8> = Vec::with_capacity(nt * 36);
    let mut normals: Vec<u8> = Vec::with_capacity(nt * 36);
    let mut indices: Vec<u8> = Vec::with_capacity(nt * 12);
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for t in 0..nt {
        let n = face_normal(mesh, t);
        let nn = [n[0] as f32, n[2] as f32, (-n[1]) as f32];
        for (k, p) in mesh.corners(t).into_iter().enumerate() {
            let c = conv(p);
            for a in 0..3 {
                lo[a] = lo[a].min(c[a]);
                hi[a] = hi[a].max(c[a]);
                positions.extend_from_slice(&c[a].to_le_bytes());
                normals.extend_from_slice(&nn[a].to_le_bytes());
            }
            indices.extend_from_slice(&((t * 3 + k) as u32).to_le_bytes());
        }
    }
    if nt == 0 {
        lo = [0.0; 3];
        hi = [0.0; 3];
    }
    let mut bin = Vec::new();
    let pos_off = bin.len();
    bin.extend_from_slice(&positions);
    let nor_off = bin.len();
    bin.extend_from_slice(&normals);
    let idx_off = bin.len();
    bin.extend_from_slice(&indices);
    while bin.len() % 4 != 0 {
        bin.push(0);
    }

    let mut primitive = json!({
        "attributes": {"POSITION": 0, "NORMAL": 1},
        "material": 0,
        "mode": 4
    });
    let mut accessors = vec![
        json!({"bufferView": 0, "componentType": 5126, "count": nt * 3, "type": "VEC3",
               "min": lo, "max": hi}),
        json!({"bufferView": 1, "componentType": 5126, "count": nt * 3, "type": "VEC3"}),
    ];
    let mut views = vec![
        json!({"buffer": 0, "byteOffset": pos_off, "byteLength": positions.len(), "target": 34962}),
        json!({"buffer": 0, "byteOffset": nor_off, "byteLength": normals.len(), "target": 34962}),
    ];
    if nt > 0 {
        accessors.push(
            json!({"bufferView": 2, "componentType": 5125, "count": nt * 3, "type": "SCALAR"}),
        );
        views.push(
            json!({"buffer": 0, "byteOffset": idx_off, "byteLength": indices.len(), "target": 34963}),
        );
        primitive["indices"] = json!(2);
    }
    let mut mat = json!({
        "name": material.name,
        "pbrMetallicRoughness": {
            "baseColorFactor": material.base_color,
            "metallicFactor": material.metallic,
            "roughnessFactor": material.roughness
        }
    });
    if material.base_color[3] < 1.0 {
        mat["alphaMode"] = json!("BLEND");
    }
    let doc = json!({
        "asset": {"version": "2.0", "generator": "Norse ParaCAD"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0, "name": "mesh"}],
        "meshes": [{"primitives": [primitive]}],
        "materials": [mat],
        "accessors": accessors,
        "bufferViews": views,
        "buffers": [{"byteLength": bin.len()}]
    });
    let mut jsontext = serde_json::to_vec(&doc).map_err(|e| ExportError::Archive(e.to_string()))?;
    while jsontext.len() % 4 != 0 {
        jsontext.push(b' ');
    }
    let total = 12 + 8 + jsontext.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&0x4654_6C67u32.to_le_bytes()); // "glTF"
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(jsontext.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes()); // "JSON"
    out.extend_from_slice(&jsontext);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x004E_4942u32.to_le_bytes()); // "BIN\0"
    out.extend_from_slice(&bin);
    Ok(out)
}

/// Write the mesh to `path` in the given format and return the files written. The path's
/// extension is replaced by the format's. OBJ also writes a `.mtl` next to it.
pub fn export_all(
    mesh: &Mesh,
    path: &Path,
    format: ExportFormat,
    material: &Material,
) -> Result<Vec<PathBuf>, ExportError> {
    let target = path.with_extension(format.extension());
    let mut written = Vec::new();
    match format {
        ExportFormat::Stl => std::fs::write(&target, stl_bytes(mesh)?)?,
        ExportFormat::ThreeMf => std::fs::write(&target, three_mf_bytes(mesh)?)?,
        ExportFormat::Glb => std::fs::write(&target, glb_bytes(mesh, material)?)?,
        ExportFormat::Obj => {
            let mtl_path = path.with_extension("mtl");
            let mtl_file = mtl_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "material.mtl".to_string());
            let text = obj_text(mesh, Some((&mtl_file, material)))?;
            std::fs::write(&target, text)?;
            std::fs::write(&mtl_path, mtl_text(material))?;
            written.push(mtl_path);
        }
    }
    written.insert(0, target);
    Ok(written)
}
