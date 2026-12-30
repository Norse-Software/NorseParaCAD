//! 3MF: a ZIP with one or more model files (XML). The build says which objects are made and where
//! each stands; an object is a mesh, or components: other objects, each with a transform. An
//! object may be in another model file of the same package (the production extension).
//!
//! Only meshes are read. Colours, materials, slices and lattices are left out, and an extension
//! the file says it cannot do without is named in a warning.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use zip::ZipArchive;

use super::{
    MAX_POINTS, MAX_TRIANGLES, MAX_UNPACKED_BYTES, MeshFileError, Raw, Read3, damaged,
    too_many_triangles,
};
use crate::exportfmt::ThreeMfUnit;

const CORE: &str = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02";
const MODEL_RELATION: &str = "http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel";
const USUAL_MODEL: &str = "3D/3dmodel.model";
/// Extensions a mesh reads the same without: where objects are kept, and how they are coloured.
const HARMLESS: [&str; 2] = ["/production/", "/material/"];
/// The most model files in one package.
const MAX_PARTS: usize = 2000;
/// How deep components may lie in components.
const MAX_DEPTH: usize = 32;
/// The most objects placed, all levels counted: components of components can multiply.
const MAX_PLACED: usize = 100_000;

/// Rows of a 3MF transform: a point is a row, `p' = (x, y, z, 1) M`.
type Matrix = [[f64; 3]; 4];

const IDENTITY: Matrix = [
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, 1.0],
    [0.0, 0.0, 0.0],
];

fn moved(p: [f64; 3], m: &Matrix) -> [f64; 3] {
    [0, 1, 2].map(|k| p[0] * m[0][k] + p[1] * m[1][k] + p[2] * m[2][k] + m[3][k])
}

/// First `a`, then `b`.
fn then(a: &Matrix, b: &Matrix) -> Matrix {
    let mut out = [[0.0; 3]; 4];
    for (r, row) in out.iter_mut().enumerate() {
        for (k, v) in row.iter_mut().enumerate() {
            *v = a[r][0] * b[0][k] + a[r][1] * b[1][k] + a[r][2] * b[2][k];
            if r == 3 {
                *v += b[3][k];
            }
        }
    }
    out
}

/// Whether a transform mirrors: the triangles must then be wound the other way.
fn mirrors(m: &Matrix) -> bool {
    let [a, b, c, _] = m;
    a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
        + a[2] * (b[0] * c[1] - b[1] * c[0])
        < 0.0
}

/// An object placed: the model file (by its place in the list), the object, the transform.
struct Placed {
    part: usize,
    id: u32,
    transform: Matrix,
}

#[derive(Default)]
struct Object {
    name: String,
    /// `support` and `other` objects are not part of what is made.
    helper: bool,
    points: Vec<[f64; 3]>,
    triangles: Vec<[u32; 3]>,
    components: Vec<Placed>,
}

#[derive(Default)]
struct Package {
    /// The model files, the one the package names first. A file is added when one names it.
    names: Vec<String>,
    objects: HashMap<(usize, u32), Object>,
    build: Vec<Placed>,
    unit: Option<ThreeMfUnit>,
    /// Points and triangles in all objects so far.
    points: usize,
    triangles: usize,
    warnings: Vec<String>,
}

pub(super) fn read(bytes: &[u8]) -> Read3<Raw> {
    if !bytes.starts_with(b"PK") {
        return damaged("this is not a 3MF: a 3MF is a ZIP archive, and this file is not");
    }
    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|e| {
        MeshFileError::Damaged(format!("the ZIP archive is damaged or cut short ({e})"))
    })?;
    let mut left = MAX_UNPACKED_BYTES;
    let start = match member(&mut zip, "_rels/.rels", &mut left)? {
        Some(rels) => start_of(&text_of(rels, "_rels/.rels")?)?,
        None => None,
    };
    let mut package = Package {
        names: vec![start.unwrap_or_else(|| USUAL_MODEL.to_owned())],
        ..Package::default()
    };
    let mut at = 0;
    while at < package.names.len() {
        let name = package.names[at].clone();
        let Some(model) = member(&mut zip, &name, &mut left)? else {
            return damaged(format!("the model file `{name}` is missing in the archive"));
        };
        let model = text_of(model, &name)?;
        package.read_model(at, &model).map_err(|e| match e {
            MeshFileError::Damaged(t) => MeshFileError::Damaged(format!("{name}: {t}")),
            other => other,
        })?;
        at += 1;
    }
    package.made()
}

/// A member of the archive, unpacked, with the budget of bytes it takes from. `None` when there
/// is no such member.
fn member(
    zip: &mut ZipArchive<Cursor<&[u8]>>,
    name: &str,
    left: &mut u64,
) -> Read3<Option<Vec<u8>>> {
    let entry = match zip.by_name(name) {
        Ok(e) => e,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return damaged(format!("`{name}` cannot be unpacked ({e})")),
    };
    // the size the archive gives is not believed: what comes out is counted
    let mut out = Vec::new();
    let result = entry.take(*left + 1).read_to_end(&mut out);
    if out.len() as u64 > *left {
        return Err(MeshFileError::TooLarge(format!(
            "it unpacks to more than {} MB, the most that is read",
            MAX_UNPACKED_BYTES / (1024 * 1024)
        )));
    }
    if let Err(e) = result {
        return damaged(format!("`{name}` cannot be unpacked ({e})"));
    }
    *left -= out.len() as u64;
    Ok(Some(out))
}

fn text_of(bytes: Vec<u8>, name: &str) -> Read3<String> {
    String::from_utf8(bytes)
        .map_err(|_| MeshFileError::Damaged(format!("`{name}` is not text in UTF-8")))
}

/// The model file the package starts with.
fn start_of(rels: &str) -> Read3<Option<String>> {
    let mut xml = Xml::new(rels);
    while let Some(e) = xml.next()? {
        if let Event::Open { name, attrs, .. } = e
            && local(name) == "Relationship"
            && value(attrs, "Type").is_some_and(|t| t == MODEL_RELATION)
            && let Some(target) = value(attrs, "Target")
        {
            return Ok(Some(target.trim_start_matches('/').to_owned()));
        }
    }
    Ok(None)
}

impl Package {
    /// The place of a model file in the list, added when it is new.
    fn part(&mut self, name: &str) -> Read3<usize> {
        let name = name.trim_start_matches('/');
        if let Some(i) = self.names.iter().position(|n| n == name) {
            return Ok(i);
        }
        if self.names.len() >= MAX_PARTS {
            return Err(MeshFileError::TooLarge(format!(
                "it has more than {MAX_PARTS} model files"
            )));
        }
        self.names.push(name.to_owned());
        Ok(self.names.len() - 1)
    }

    fn placed(&mut self, part: usize, attrs: &str) -> Read3<Placed> {
        let id = value(attrs, "objectid")
            .and_then(|v| v.trim().parse().ok())
            .ok_or_else(|| {
                MeshFileError::Damaged("an object is placed without saying which".to_owned())
            })?;
        // the path belongs to the production extension, whatever prefix the file gives that
        let part = match pairs(attrs).find(|(n, _)| n.contains(':') && local(n) == "path") {
            Some((_, path)) => self.part(path)?,
            None => part,
        };
        let transform = match value(attrs, "transform") {
            None => IDENTITY,
            Some(t) => matrix(t)?,
        };
        Ok(Placed {
            part,
            id,
            transform,
        })
    }

    fn read_model(&mut self, part: usize, text: &str) -> Read3<()> {
        let mut xml = Xml::new(text);
        let mut core: Option<String> = None;
        let mut open: Vec<&str> = Vec::new();
        let mut object: Option<(u32, Object)> = None;
        while let Some(event) = xml.next()? {
            match event {
                Event::Close(name) => {
                    if open.pop() != Some(name) {
                        return damaged(format!(
                            "the XML is damaged: `</{}>` closes nothing",
                            clip(name)
                        ));
                    }
                    if is(name, "object", core.as_deref())
                        && let Some((id, o)) = object.take()
                    {
                        self.objects.insert((part, id), o);
                    }
                }
                Event::Open { name, attrs, empty } => {
                    if open.is_empty() {
                        if local(name) != "model" {
                            return damaged(format!(
                                "the model file starts with `{}`, not `model`",
                                clip(name)
                            ));
                        }
                        core = Some(self.model_tag(part, name, attrs)?);
                    }
                    if is(name, "object", core.as_deref()) {
                        let id = value(attrs, "id")
                            .and_then(|v| v.trim().parse().ok())
                            .ok_or_else(|| {
                                MeshFileError::Damaged("an object has no number".to_owned())
                            })?;
                        let o = Object {
                            name: value(attrs, "name").map(unescaped).unwrap_or_default(),
                            helper: matches!(
                                value(attrs, "type"),
                                Some("support" | "solidsupport" | "other")
                            ),
                            ..Object::default()
                        };
                        if empty {
                            self.objects.insert((part, id), o);
                        } else {
                            object = Some((id, o));
                        }
                    } else if is(name, "vertex", core.as_deref()) {
                        if let Some((_, o)) = &mut object {
                            self.points += 1;
                            if self.points > MAX_POINTS {
                                return Err(MeshFileError::TooLarge(format!(
                                    "it has more than {MAX_POINTS} points, the most that is read"
                                )));
                            }
                            o.points.push(numbers(attrs, ["x", "y", "z"]).ok_or_else(|| {
                                MeshFileError::Damaged(format!(
                                    "point {} of an object does not have three numbers that can be used",
                                    o.points.len() + 1
                                ))
                            })?);
                        }
                    } else if is(name, "triangle", core.as_deref()) {
                        if let Some((_, o)) = &mut object {
                            self.triangles += 1;
                            if self.triangles > MAX_TRIANGLES {
                                return Err(too_many_triangles());
                            }
                            o.triangles
                                .push(numbers(attrs, ["v1", "v2", "v3"]).ok_or_else(|| {
                                    MeshFileError::Damaged(format!(
                                        "triangle {} of an object does not name three points",
                                        o.triangles.len() + 1
                                    ))
                                })?);
                        }
                    } else if is(name, "component", core.as_deref()) {
                        let c = self.placed(part, attrs)?;
                        if let Some((_, o)) = &mut object {
                            o.components.push(c);
                        }
                    } else if is(name, "item", core.as_deref()) && part == 0 {
                        let item = self.placed(part, attrs)?;
                        self.build.push(item);
                    }
                    if !empty {
                        open.push(name);
                    }
                }
            }
        }
        if core.is_none() || !open.is_empty() {
            return damaged("the model file is cut short: the XML ends before `</model>`");
        }
        Ok(())
    }

    /// The first tag of a model file: the unit, and the prefix of the names that are 3MF's own.
    fn model_tag(&mut self, part: usize, name: &str, attrs: &str) -> Read3<String> {
        let unit = match value(attrs, "unit") {
            None => ThreeMfUnit::Millimeter,
            Some(u) => ThreeMfUnit::ALL
                .into_iter()
                .find(|k| k.attribute() == u)
                .ok_or_else(|| {
                    MeshFileError::Damaged(format!("`{}` is not a unit of the format", clip(u)))
                })?,
        };
        if part == 0 {
            self.unit = Some(unit);
        } else if self.unit != Some(unit) {
            return damaged(
                "the model files of the package are in different units, which is not read",
            );
        }
        let prefix = name.rsplit_once(':').map_or("", |(p, _)| p);
        let space = pairs(attrs)
            .find(|(n, _)| match prefix {
                "" => *n == "xmlns",
                p => n.strip_prefix("xmlns:") == Some(p),
            })
            .map(|(_, v)| v);
        if space.is_some_and(|s| s != CORE) {
            return damaged("the model file is of another version of the format than this reads");
        }
        for wanted in value(attrs, "requiredextensions")
            .unwrap_or("")
            .split_whitespace()
        {
            let uri = pairs(attrs)
                .find(|(n, _)| n.strip_prefix("xmlns:") == Some(wanted))
                .map_or("", |(_, v)| v);
            if !HARMLESS.iter().any(|h| uri.contains(h)) {
                self.warnings.push(format!(
                    "The file uses an extension of the format that is not read (`{}`): some of the model may be missing.",
                    clip(if uri.is_empty() { wanted } else { uri })
                ));
            }
        }
        Ok(prefix.to_owned())
    }

    /// The build: every item with its components, placed.
    fn made(mut self) -> Read3<Raw> {
        let mut out = Raw {
            unit: self.unit,
            warnings: std::mem::take(&mut self.warnings),
            ..Raw::default()
        };
        let mut build = std::mem::take(&mut self.build);
        if build.is_empty() && self.triangles > 0 {
            out.warnings.push(
                "The file does not say what is made of it, so every object is read where it is."
                    .to_owned(),
            );
            let mut all: Vec<(usize, u32)> = self
                .objects
                .iter()
                .filter(|(_, o)| !o.triangles.is_empty())
                .map(|(k, _)| *k)
                .collect();
            all.sort_unstable();
            build = all
                .into_iter()
                .map(|(part, id)| Placed {
                    part,
                    id,
                    transform: IDENTITY,
                })
                .collect();
        }
        let mut seen = Seen::default();
        for item in &build {
            let name = self
                .objects
                .get(&(item.part, item.id))
                .map_or("", |o| o.name.as_str());
            out.group(name);
            self.place(item, &IDENTITY, 0, &mut seen, &mut out)?;
        }
        if seen.helpers > 0 {
            out.warnings.push(format!(
                "{} support or helper object(s) were left out.",
                seen.helpers
            ));
        }
        Ok(out)
    }

    fn place(
        &self,
        item: &Placed,
        outer: &Matrix,
        depth: usize,
        seen: &mut Seen,
        out: &mut Raw,
    ) -> Read3<()> {
        if depth > MAX_DEPTH {
            return damaged(format!(
                "its components lie more than {MAX_DEPTH} deep, or an object is a component of itself"
            ));
        }
        seen.placed += 1;
        if seen.placed > MAX_PLACED {
            return Err(MeshFileError::TooLarge(format!(
                "it places more than {MAX_PLACED} objects"
            )));
        }
        let Some(o) = self.objects.get(&(item.part, item.id)) else {
            return damaged(format!(
                "object {} is placed, and it is not in the file",
                item.id
            ));
        };
        if o.helper {
            seen.helpers += 1;
            return Ok(());
        }
        let m = then(&item.transform, outer);
        if out.triangles.len() + o.triangles.len() > MAX_TRIANGLES {
            return Err(too_many_triangles());
        }
        if out.points.len() + o.points.len() > MAX_POINTS {
            return Err(MeshFileError::TooLarge(format!(
                "it has more than {MAX_POINTS} points when its components are placed"
            )));
        }
        let first = out.points.len() as u32;
        let count = o.points.len() as u32;
        let flip = mirrors(&m);
        for (i, t) in o.triangles.iter().enumerate() {
            if t.iter().any(|v| *v >= count) {
                return damaged(format!(
                    "triangle {} of object {} uses a point that is not there (the object has {count})",
                    i + 1,
                    item.id
                ));
            }
            let [a, b, c] = t.map(|v| v + first);
            out.triangles.push(if flip { [a, c, b] } else { [a, b, c] });
        }
        out.points.extend(o.points.iter().map(|p| moved(*p, &m)));
        for c in &o.components {
            self.place(c, &m, depth + 1, seen, out)?;
        }
        Ok(())
    }
}

#[derive(Default)]
struct Seen {
    placed: usize,
    helpers: usize,
}

fn matrix(text: &str) -> Read3<Matrix> {
    let v: Vec<f64> = text
        .split_whitespace()
        .filter_map(|w| w.parse::<f64>().ok().filter(|x| x.is_finite()))
        .collect();
    if v.len() != 12 || text.split_whitespace().count() != 12 {
        return damaged(format!("`{}` is not a transform of 12 numbers", clip(text)));
    }
    let mut m = IDENTITY;
    for (k, x) in v.into_iter().enumerate() {
        m[k / 3][k % 3] = x;
    }
    Ok(m)
}

/// Three attributes as numbers.
fn numbers<T: std::str::FromStr + Copy>(attrs: &str, names: [&str; 3]) -> Option<[T; 3]> {
    let mut out = [None; 3];
    for (n, v) in pairs(attrs) {
        if let Some(k) = names.iter().position(|w| *w == n) {
            out[k] = v.trim().parse().ok();
        }
    }
    Some([out[0]?, out[1]?, out[2]?])
}

fn local(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, l)| l)
}

/// Whether a tag is 3MF's own `what` (an extension may have a tag of the same name).
fn is(name: &str, what: &str, core: Option<&str>) -> bool {
    match (name.rsplit_once(':'), core) {
        (None, Some("")) => name == what,
        (Some((p, l)), Some(c)) => p == c && l == what,
        _ => false,
    }
}

fn clip(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(60).collect()
}

/// The few entities a name may hold.
fn unescaped(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// The attributes of a tag, in order.
fn pairs(attrs: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut rest = attrs;
    std::iter::from_fn(move || {
        let (name, after) = rest.split_once('=')?;
        let after = after.trim_start();
        let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (value, tail) = after[1..].split_once(quote)?;
        rest = tail;
        Some((name.trim(), value))
    })
}

fn value<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    pairs(attrs).find(|(n, _)| *n == name).map(|(_, v)| v)
}

// ------------------------------------------------------------------ the XML of a model file

enum Event<'a> {
    Open {
        name: &'a str,
        attrs: &'a str,
        /// `<vertex ... />`: it is closed already.
        empty: bool,
    },
    Close(&'a str),
}

/// The tags of an XML text, one after the other. Text between tags, comments and processing
/// instructions are passed over. A document type is refused: 3MF has none, and entities defined
/// in one can unfold to any size.
struct Xml<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Xml<'a> {
    fn new(text: &'a str) -> Xml<'a> {
        Xml { text, at: 0 }
    }

    fn next(&mut self) -> Read3<Option<Event<'a>>> {
        let cut = || MeshFileError::Damaged("the XML is cut short: a tag does not end".to_owned());
        loop {
            let Some(open) = self.text[self.at..].find('<') else {
                return Ok(None);
            };
            let rest = &self.text[self.at + open..];
            let start = self.at + open;
            let skip = [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<?", "?>")]
                .into_iter()
                .find(|(from, _)| rest.starts_with(from));
            if let Some((from, to)) = skip {
                let end = rest[from.len()..].find(to).ok_or_else(cut)?;
                self.at = start + from.len() + end + to.len();
                continue;
            }
            if rest.starts_with("<!") {
                return damaged("the XML has a document type, which a 3MF may not have");
            }
            // the end of the tag, past the quoted values
            let mut quote = None;
            let end = rest
                .bytes()
                .position(|b| match quote {
                    Some(q) => {
                        if b == q {
                            quote = None;
                        }
                        false
                    }
                    None => {
                        if matches!(b, b'"' | b'\'') {
                            quote = Some(b);
                        }
                        b == b'>'
                    }
                })
                .ok_or_else(cut)?;
            self.at = start + end + 1;
            let inside = &rest[1..end];
            if let Some(name) = inside.strip_prefix('/') {
                return Ok(Some(Event::Close(name.trim())));
            }
            let (inside, empty) = match inside.strip_suffix('/') {
                Some(i) => (i, true),
                None => (inside, false),
            };
            let (name, attrs) = inside
                .split_once(|c: char| c.is_ascii_whitespace())
                .unwrap_or((inside, ""));
            return Ok(Some(Event::Open { name, attrs, empty }));
        }
    }
}
