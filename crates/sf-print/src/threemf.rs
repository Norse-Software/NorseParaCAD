//! 3MF with several objects (F16.3), by the 3MF Core Specification: a ZIP package with
//! `[Content_Types].xml`, `_rels/.rels` and `3D/3dmodel.model`. Each body is one mesh object
//! (in the part's own coordinates) with its name, its filament slot as a base material (the
//! core `basematerials` group, one `base` per slot with its display colour) and its role, and
//! one build item that puts it on the plate with the recipe's transform.
//!
//! What a slicer does with the file beyond the core specification is not decided here: the
//! slicer-specific extras are written by [`crate::slicer_hints`], kept apart on purpose.
//!
//! [`read`] reads such a package back (any core 3MF with mesh objects and base materials), so
//! the tests can check what was written.

use std::io::{Cursor, Read, Write};

use sf_sculpt::export::Mesh;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipArchive, ZipWriter};

use crate::model::{Role, colour_text};
use crate::xml::{self, Event, escape, local};

pub const CORE_NS: &str = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02";
/// The namespace of Norse ParaCAD's own object metadata (role, slot, colour).
pub const PARACAD_NS: &str = "urn:norseparacad:print:2026";
pub const MODEL_PATH: &str = "3D/3dmodel.model";
const REL_TYPE: &str = "http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel";

/// One object to write.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportObject {
    pub name: String,
    pub role: Role,
    /// From 1.
    pub slot: u32,
    pub colour: [u8; 3],
    /// In the part's own coordinates.
    pub mesh: Mesh,
    /// The build item's transform (`m00 m01 m02 m10 m11 m12 m20 m21 m22 m30 m31 m32`).
    pub transform: [f64; 12],
    /// More object metadata in Norse ParaCAD's namespace (`paracad:<key>`), e.g. the region.
    pub meta: Vec<(String, String)>,
}

/// Objects printed as one: a body with the solids it is cut into, its brim or raft and its
/// supports. The file holds them as one object made of components (the 3MF core's
/// `<components>`), so a slicer keeps them where they are to each other: a piece that does not
/// rest on the plate (a body on its raft, a support's contact layers) is not dropped onto it,
/// and the pieces move together.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub name: String,
    /// The slot of the whole (the body's).
    pub slot: u32,
    /// The objects in it (indices into the objects), each placed by its own transform.
    pub members: Vec<usize>,
}

/// The id a group gets in the file: after the objects'.
pub fn group_id(objects: usize, g: usize) -> u32 {
    (objects + g + 2) as u32
}

/// One filament slot as a base material.
#[derive(Debug, Clone, PartialEq)]
pub struct SlotMaterial {
    pub name: String,
    pub colour: [u8; 3],
}

/// Extra files for the package (path inside it, content type by extension, bytes).
#[derive(Debug, Clone, PartialEq)]
pub struct ExtraPart {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// A number as 3MF wants it: plain decimal, no exponent, enough digits to round-trip a float32
/// position closely (9 significant digits at most past the point).
fn num(x: f64) -> String {
    if x == 0.0 || !x.is_finite() {
        return "0".to_owned();
    }
    let s = format!("{x:.9}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".to_owned()
    } else {
        s.to_owned()
    }
}

/// Norse ParaCAD and its version: the `Application` of a plain core file, and `paracad:writer`
/// in every file.
pub fn writer() -> String {
    sf_core::application_id()
}

/// The text of `3D/3dmodel.model`.
pub fn model_xml(
    title: &str,
    application: &str,
    slots: &[SlotMaterial],
    objects: &[ExportObject],
) -> Result<String, String> {
    model_xml_grouped(title, application, slots, objects, &[])
}

/// The text of `3D/3dmodel.model` with some objects put together in [`Group`]s: a grouped object
/// has no build item of its own; its group is an object of components (each with the object's
/// transform) with one build item that does not move it further.
pub fn model_xml_grouped(
    title: &str,
    application: &str,
    slots: &[SlotMaterial],
    objects: &[ExportObject],
    groups: &[Group],
) -> Result<String, String> {
    let mut m = String::new();
    m.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    m.push_str(&format!(
        "<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"{CORE_NS}\" xmlns:paracad=\"{PARACAD_NS}\">\n"
    ));
    m.push_str(&format!(
        "<metadata name=\"Title\">{}</metadata>\n",
        escape(title)
    ));
    m.push_str(&format!(
        "<metadata name=\"Application\">{}</metadata>\n",
        escape(application)
    ));
    // who really wrote it, whatever `Application` has to say for a slicer to take the file
    m.push_str(&format!(
        "<metadata name=\"paracad:writer\">{}</metadata>\n",
        escape(&writer())
    ));
    m.push_str("<resources>\n");
    m.push_str("<basematerials id=\"1\">\n");
    for s in slots {
        m.push_str(&format!(
            "<base name=\"{}\" displaycolor=\"{}\"/>\n",
            escape(&s.name),
            colour_text(s.colour)
        ));
    }
    m.push_str("</basematerials>\n");
    for (k, o) in objects.iter().enumerate() {
        if let Err(t) = o.mesh.check_indices() {
            return Err(format!(
                "the body `{}`: triangle {t} refers to a point that does not exist",
                o.name
            ));
        }
        if o.mesh.points.iter().flatten().any(|v| !v.is_finite()) {
            return Err(format!(
                "the body `{}` has a point that is not a number",
                o.name
            ));
        }
        if o.mesh.triangles.is_empty() {
            return Err(format!("the body `{}` has no triangles", o.name));
        }
        if o.slot == 0 || o.slot as usize > slots.len() {
            return Err(format!(
                "the body `{}` is in slot {}, but there are {} slots",
                o.name,
                o.slot,
                slots.len()
            ));
        }
        m.push_str(&format!(
            "<object id=\"{}\" type=\"model\" name=\"{}\" pid=\"1\" pindex=\"{}\">\n",
            k + 2,
            escape(&o.name),
            o.slot - 1
        ));
        m.push_str("<metadatagroup>\n");
        for (key, value) in [
            ("role", o.role.as_str().to_owned()),
            ("filament_slot", o.slot.to_string()),
            ("colour", colour_text(o.colour)),
        ]
        .into_iter()
        .chain(o.meta.iter().map(|(k, v)| (k.as_str(), v.clone())))
        {
            m.push_str(&format!(
                "<metadata name=\"paracad:{key}\" preserve=\"1\">{}</metadata>\n",
                escape(&value)
            ));
        }
        m.push_str("</metadatagroup>\n<mesh>\n<vertices>\n");
        for p in &o.mesh.points {
            m.push_str(&format!(
                "<vertex x=\"{}\" y=\"{}\" z=\"{}\"/>\n",
                num(p[0]),
                num(p[1]),
                num(p[2])
            ));
        }
        m.push_str("</vertices>\n<triangles>\n");
        for t in &o.mesh.triangles {
            m.push_str(&format!(
                "<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>\n",
                t[0], t[1], t[2]
            ));
        }
        m.push_str("</triangles>\n</mesh>\n</object>\n");
    }
    for (g, group) in groups.iter().enumerate() {
        if group.members.iter().any(|&k| k >= objects.len()) {
            return Err(format!(
                "the group `{}` names an object that is not there",
                group.name
            ));
        }
        m.push_str(&format!(
            "<object id=\"{}\" type=\"model\" name=\"{}\">\n<components>\n",
            group_id(objects.len(), g),
            escape(&group.name)
        ));
        for &k in &group.members {
            let t: Vec<String> = objects[k].transform.iter().map(|&v| num(v)).collect();
            m.push_str(&format!(
                "<component objectid=\"{}\" transform=\"{}\"/>\n",
                k + 2,
                t.join(" ")
            ));
        }
        m.push_str("</components>\n</object>\n");
    }
    m.push_str("</resources>\n<build>\n");
    for (g, _) in groups.iter().enumerate() {
        m.push_str(&format!(
            "<item objectid=\"{}\" transform=\"1 0 0 0 1 0 0 0 1 0 0 0\" printable=\"1\"/>\n",
            group_id(objects.len(), g)
        ));
    }
    for (k, o) in objects.iter().enumerate() {
        if groups.iter().any(|g| g.members.contains(&k)) {
            continue;
        }
        let t: Vec<String> = o.transform.iter().map(|&v| num(v)).collect();
        m.push_str(&format!(
            "<item objectid=\"{}\" transform=\"{}\" printable=\"1\"/>\n",
            k + 2,
            t.join(" ")
        ));
    }
    m.push_str("</build>\n</model>\n");
    Ok(m)
}

/// The whole package: the core parts and any `extra` parts.
pub fn package(model: &str, extra: &[ExtraPart]) -> Result<Vec<u8>, String> {
    let mut exts: Vec<String> = Vec::new();
    for e in extra {
        if let Some(x) = e.path.rsplit_once('.').map(|(_, x)| x.to_ascii_lowercase())
            && x != "rels"
            && x != "model"
            && !exts.contains(&x)
        {
            exts.push(x);
        }
    }
    let mut types = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\n<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\n<Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/>\n",
    );
    for x in &exts {
        let ct = match x.as_str() {
            "png" => "image/png",
            "json" => "application/json",
            _ => "application/xml",
        };
        types.push_str(&format!(
            "<Default Extension=\"{}\" ContentType=\"{ct}\"/>\n",
            escape(x)
        ));
    }
    types.push_str("</Types>\n");
    let rels = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n<Relationship Target=\"/{MODEL_PATH}\" Id=\"rel0\" Type=\"{REL_TYPE}\"/>\n</Relationships>\n"
    );
    let archive = |e: zip::result::ZipError| e.to_string();
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(DateTime::default());
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let mut parts: Vec<(&str, &[u8])> = vec![
        ("[Content_Types].xml", types.as_bytes()),
        ("_rels/.rels", rels.as_bytes()),
        (MODEL_PATH, model.as_bytes()),
    ];
    for e in extra {
        parts.push((e.path.as_str(), &e.bytes));
    }
    for (name, body) in parts {
        zip.start_file(name, options).map_err(archive)?;
        zip.write_all(body).map_err(|e| e.to_string())?;
    }
    Ok(zip.finish().map_err(archive)?.into_inner())
}

// ---------------------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------------------

/// A mesh object as read.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReadObject {
    pub id: u32,
    pub name: String,
    pub kind: String,
    pub pid: Option<u32>,
    pub pindex: Option<u32>,
    pub metadata: Vec<(String, String)>,
    pub mesh: Mesh,
}

impl ReadObject {
    pub fn meta(&self, name: &str) -> Option<&str> {
        self.metadata
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReadItem {
    pub objectid: u32,
    pub transform: [f64; 12],
}

impl ReadItem {
    /// A point of the object as the item places it.
    pub fn apply(&self, p: [f64; 3]) -> [f64; 3] {
        let m = &self.transform;
        [
            p[0] * m[0] + p[1] * m[3] + p[2] * m[6] + m[9],
            p[0] * m[1] + p[1] * m[4] + p[2] * m[7] + m[10],
            p[0] * m[2] + p[1] * m[5] + p[2] * m[8] + m[11],
        ]
    }
}

/// An object of components, as read.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReadGroup {
    pub id: u32,
    pub name: String,
    pub components: Vec<(u32, [f64; 12])>,
}

/// `a` then `b` (both for row vectors: `p' = p a b`).
pub fn compose(a: &[f64; 12], b: &[f64; 12]) -> [f64; 12] {
    let mut out = [0.0; 12];
    for i in 0..4 {
        for j in 0..3 {
            let row = |k: usize| if i < 3 { a[i * 3 + k] } else { a[9 + k] };
            let mut v: f64 = (0..3).map(|k| row(k) * b[k * 3 + j]).sum();
            if i == 3 {
                v += b[9 + j];
            }
            out[i * 3 + j] = v;
        }
    }
    out
}

fn transform_of(e: &Event) -> Result<[f64; 12], String> {
    match e.attr("transform") {
        Some(t) => {
            let v: Vec<f64> = t
                .split_whitespace()
                .map(|x| x.parse::<f64>().map_err(|_| "a transform value"))
                .collect::<Result<_, _>>()?;
            v.try_into()
                .map_err(|_| "a transform needs 12 numbers".to_owned())
        }
        None => Ok([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]),
    }
}

/// A 3MF package as read.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ThreeMf {
    pub unit: String,
    pub metadata: Vec<(String, String)>,
    /// Base material groups: id and (name, displaycolor).
    pub materials: Vec<(u32, Vec<(String, String)>)>,
    pub objects: Vec<ReadObject>,
    /// Every mesh object as it is placed: a build item of it, or of a group it is a component
    /// of (the transforms put together).
    pub items: Vec<ReadItem>,
    /// Objects made of components: id, name and (component object, transform).
    pub groups: Vec<ReadGroup>,
    /// Every file in the package.
    pub files: Vec<String>,
}

impl ThreeMf {
    pub fn object(&self, id: u32) -> Option<&ReadObject> {
        self.objects.iter().find(|o| o.id == id)
    }

    /// The base material (name, colour) an object is in.
    pub fn material_of(&self, o: &ReadObject) -> Option<&(String, String)> {
        let (pid, k) = (o.pid?, o.pindex?);
        self.materials
            .iter()
            .find(|(id, _)| *id == pid)
            .and_then(|(_, b)| b.get(k as usize))
    }

    /// The mesh of an item as it stands on the plate.
    pub fn placed_mesh(&self, item: &ReadItem) -> Option<Mesh> {
        let o = self.object(item.objectid)?;
        Some(Mesh::new(
            o.mesh.points.iter().map(|&p| item.apply(p)).collect(),
            o.mesh.triangles.clone(),
        ))
    }
}

fn file_text<R: Read + std::io::Seek>(z: &mut ZipArchive<R>, name: &str) -> Result<String, String> {
    let mut f = z
        .by_name(name)
        .map_err(|_| format!("the package has no `{name}`"))?;
    let mut s = String::new();
    f.read_to_string(&mut s)
        .map_err(|e| format!("`{name}` cannot be read: {e}"))?;
    Ok(s)
}

fn number<T: std::str::FromStr>(e: &Event, key: &str) -> Result<T, String> {
    e.attr(key)
        .ok_or_else(|| format!("an attribute `{key}` is missing"))?
        .trim()
        .parse()
        .map_err(|_| format!("`{key}` is not a number"))
}

/// Read a 3MF package: the model part the root relationship points at.
pub fn read(bytes: &[u8]) -> Result<ThreeMf, String> {
    let mut z = ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("not a ZIP: {e}"))?;
    let files: Vec<String> = z
        .file_names()
        .filter_map(|n| n.ok().map(|c| c.into_owned()))
        .collect();
    let types = file_text(&mut z, "[Content_Types].xml")?;
    if !types.contains("application/vnd.ms-package.3dmanufacturing-3dmodel+xml") {
        return Err("the content types do not name the 3D model type".to_owned());
    }
    let rels = file_text(&mut z, "_rels/.rels")?;
    let target = xml::events(&rels)?
        .into_iter()
        .find(|e| e.attr("Type") == Some(REL_TYPE))
        .and_then(|e| e.attr("Target").map(str::to_owned))
        .ok_or("no relationship points at a 3D model")?;
    let model = file_text(&mut z, target.trim_start_matches('/'))?;
    let ev = xml::events(&model)?;
    let mut out = ThreeMf {
        files,
        ..ThreeMf::default()
    };
    let mut i = 0;
    let mut current: Option<ReadObject> = None;
    let mut group: Option<(u32, Vec<(String, String)>)> = None;
    let mut meta_name: Option<String> = None;
    while i < ev.len() {
        let e = &ev[i];
        match e {
            Event::Start { name, empty, .. } => match local(name) {
                "model" => {
                    out.unit = e.attr("unit").unwrap_or("millimeter").to_owned();
                }
                "metadata" => {
                    let n = e.attr("name").unwrap_or_default().to_owned();
                    if *empty {
                        push_meta(&mut out, &mut current, n, String::new());
                    } else {
                        meta_name = Some(n);
                    }
                }
                "basematerials" => group = Some((number(e, "id")?, Vec::new())),
                "base" => {
                    if let Some((_, g)) = &mut group {
                        g.push((
                            e.attr("name").unwrap_or_default().to_owned(),
                            e.attr("displaycolor").unwrap_or_default().to_owned(),
                        ));
                    }
                }
                "object" => {
                    current = Some(ReadObject {
                        id: number(e, "id")?,
                        name: e.attr("name").unwrap_or_default().to_owned(),
                        kind: e.attr("type").unwrap_or("model").to_owned(),
                        pid: e.attr("pid").and_then(|v| v.parse().ok()),
                        pindex: e.attr("pindex").and_then(|v| v.parse().ok()),
                        ..ReadObject::default()
                    });
                }
                "vertex" => {
                    let o = current.as_mut().ok_or("a vertex outside an object")?;
                    o.mesh
                        .points
                        .push([number(e, "x")?, number(e, "y")?, number(e, "z")?]);
                }
                "triangle" => {
                    let o = current.as_mut().ok_or("a triangle outside an object")?;
                    o.mesh
                        .triangles
                        .push([number(e, "v1")?, number(e, "v2")?, number(e, "v3")?]);
                }
                "component" => {
                    let o = current.as_ref().ok_or("a component outside an object")?;
                    let (id, name) = (o.id, o.name.clone());
                    let c = (number(e, "objectid")?, transform_of(e)?);
                    match out.groups.iter_mut().find(|g| g.id == id) {
                        Some(g) => g.components.push(c),
                        None => out.groups.push(ReadGroup {
                            id,
                            name,
                            components: vec![c],
                        }),
                    }
                }
                "item" => {
                    let transform = transform_of(e)?;
                    out.items.push(ReadItem {
                        objectid: number(e, "objectid")?,
                        transform,
                    });
                }
                _ => {}
            },
            Event::Text(t) => {
                if let Some(n) = meta_name.take() {
                    push_meta(&mut out, &mut current, n, t.clone());
                }
            }
            Event::End { name } => match local(name) {
                "metadata" => {
                    if let Some(n) = meta_name.take() {
                        push_meta(&mut out, &mut current, n, String::new());
                    }
                }
                "object" => {
                    if let Some(o) = current.take() {
                        if out.groups.iter().any(|g| g.id == o.id) {
                            i += 1;
                            continue;
                        }
                        if let Err(t) = o.mesh.check_indices() {
                            return Err(format!(
                                "object {}: triangle {t} refers to a missing vertex",
                                o.id
                            ));
                        }
                        out.objects.push(o);
                    }
                }
                "basematerials" => {
                    if let Some(g) = group.take() {
                        out.materials.push(g);
                    }
                }
                _ => {}
            },
        }
        i += 1;
    }
    // an item of a group places each of its components
    let mut items = Vec::new();
    for it in std::mem::take(&mut out.items) {
        match out.groups.iter().find(|g| g.id == it.objectid) {
            Some(g) => items.extend(g.components.iter().map(|(id, t)| ReadItem {
                objectid: *id,
                transform: compose(t, &it.transform),
            })),
            None => items.push(it),
        }
    }
    out.items = items;
    for it in &out.items {
        if out.object(it.objectid).is_none() {
            return Err(format!(
                "a build item points at object {}, which is not there",
                it.objectid
            ));
        }
    }
    Ok(out)
}

fn push_meta(out: &mut ThreeMf, current: &mut Option<ReadObject>, name: String, value: String) {
    match current {
        Some(o) => o.metadata.push((name, value)),
        None => out.metadata.push((name, value)),
    }
}
