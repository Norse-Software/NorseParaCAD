//! Small readers of the files the export commands write, made to be independent of the writers:
//! they know the file formats, not the code that writes them. They answer with counts, sizes and
//! boxes that a test (or a check after writing) can compare with a hand-worked value. They are
//! not importers: nothing here builds a model.

use std::collections::BTreeMap;
use std::io::Read;

/// What is in a mesh file.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshInfo {
    pub triangles: usize,
    /// Different corner positions (STL repeats every corner for every triangle; this counts
    /// each position once).
    pub corners: usize,
    /// The enclosed volume, from the triangles (signed tetrahedra against the origin), in the
    /// file's own unit cubed.
    pub volume: f64,
    /// The surface area.
    pub area: f64,
    pub min: [f64; 3],
    pub max: [f64; 3],
    /// A text STL (otherwise binary).
    pub ascii: bool,
    /// For 3MF: the unit attribute; for STL, empty.
    pub unit: String,
    /// For 3MF: the display colours of the base materials.
    pub colours: Vec<String>,
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Corners, volume, area, minimum and maximum of a list of triangles.
type Measured = (usize, f64, f64, [f64; 3], [f64; 3]);

fn measure(tris: &[[[f64; 3]; 3]]) -> Result<Measured, String> {
    if tris.is_empty() {
        return Err("the file holds no triangles".to_owned());
    }
    let mut vol = 0.0;
    let mut area = 0.0;
    let mut min = [f64::MAX; 3];
    let mut max = [f64::MIN; 3];
    let mut keys = std::collections::BTreeSet::new();
    for t in tris {
        vol += dot(t[0], cross(t[1], t[2])) / 6.0;
        let c = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        area += 0.5 * dot(c, c).sqrt();
        for p in t {
            for k in 0..3 {
                min[k] = min[k].min(p[k]);
                max[k] = max[k].max(p[k]);
            }
            keys.insert([0, 1, 2].map(|k| (p[k] * 1e5).round() as i64));
        }
    }
    Ok((keys.len(), vol, area, min, max))
}

/// Read an STL, binary or text, as the format says: a binary one is 84 bytes plus 50 for every
/// triangle exactly; anything else must be text starting with `solid`.
pub fn read_stl(bytes: &[u8]) -> Result<MeshInfo, String> {
    let mut tris: Vec<[[f64; 3]; 3]> = Vec::new();
    let binary = bytes.len() >= 84 && {
        let n = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
        bytes.len() == 84 + 50 * n
    };
    if binary {
        let f = |o: usize| {
            f64::from(f32::from_le_bytes([
                bytes[o],
                bytes[o + 1],
                bytes[o + 2],
                bytes[o + 3],
            ]))
        };
        let n = (bytes.len() - 84) / 50;
        for i in 0..n {
            let b = 84 + 50 * i + 12;
            let mut t = [[0.0; 3]; 3];
            for (c, corner) in t.iter_mut().enumerate() {
                for (k, v) in corner.iter_mut().enumerate() {
                    *v = f(b + 12 * c + 4 * k);
                }
            }
            tris.push(t);
        }
    } else {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| "not an STL: neither binary nor text".to_owned())?;
        if !text.trim_start().starts_with("solid") {
            return Err("not an STL: a text STL starts with `solid`".to_owned());
        }
        let mut corners: Vec<[f64; 3]> = Vec::new();
        for line in text.lines() {
            let mut w = line.split_whitespace();
            if w.next() == Some("vertex") {
                let v: Vec<f64> = w.filter_map(|x| x.parse().ok()).collect();
                if v.len() != 3 {
                    return Err(format!("a vertex line with {} numbers", v.len()));
                }
                corners.push([v[0], v[1], v[2]]);
            }
        }
        if !corners.len().is_multiple_of(3) {
            return Err("the vertices do not make whole triangles".to_owned());
        }
        for c in corners.chunks(3) {
            tris.push([c[0], c[1], c[2]]);
        }
    }
    let (corners, volume, area, min, max) = measure(&tris)?;
    Ok(MeshInfo {
        triangles: tris.len(),
        corners,
        volume,
        area,
        min,
        max,
        ascii: !binary,
        unit: String::new(),
        colours: Vec::new(),
    })
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let key = format!(" {name}=\"");
    let at = tag.find(&key)? + key.len();
    let end = tag[at..].find('"')?;
    Some(&tag[at..at + end])
}

/// Read a 3MF (a ZIP with `3D/3dmodel.model`): the unit, the triangles and the colours of its
/// base materials. The numbers are in the file's unit.
pub fn read_3mf(bytes: &[u8]) -> Result<MeshInfo, String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| format!("not a 3MF (not a ZIP): {e}"))?;
    for needed in ["[Content_Types].xml", "_rels/.rels"] {
        if zip.by_name(needed).is_err() {
            return Err(format!("not a 3MF: `{needed}` is missing"));
        }
    }
    let mut model = String::new();
    zip.by_name("3D/3dmodel.model")
        .map_err(|_| "not a 3MF: `3D/3dmodel.model` is missing".to_owned())?
        .read_to_string(&mut model)
        .map_err(|e| e.to_string())?;
    let head = model.split('>').nth(1).and_then(|_| {
        let s = model.find("<model")?;
        let e = model[s..].find('>')?;
        Some(&model[s..s + e])
    });
    let unit = head
        .and_then(|h| attr(h, "unit"))
        .unwrap_or("millimeter")
        .to_owned();
    let mut points: Vec<[f64; 3]> = Vec::new();
    let mut idx: Vec<[usize; 3]> = Vec::new();
    let mut colours = Vec::new();
    let (mut material_id, mut object_pid) = (None, None);
    for tag in model.split('<').skip(1) {
        let tag = format!(" {}", tag.split('>').next().unwrap_or(""));
        if tag.split_whitespace().next() == Some("vertex") {
            let g = |n| attr(&tag, n).and_then(|v| v.parse::<f64>().ok());
            match (g("x"), g("y"), g("z")) {
                (Some(x), Some(y), Some(z)) => points.push([x, y, z]),
                _ => return Err("a vertex without three numbers".to_owned()),
            }
        } else if tag.split_whitespace().next() == Some("triangle") {
            let g = |n| attr(&tag, n).and_then(|v| v.parse::<usize>().ok());
            match (g("v1"), g("v2"), g("v3")) {
                (Some(a), Some(b), Some(c)) => idx.push([a, b, c]),
                _ => return Err("a triangle without three indices".to_owned()),
            }
        } else if tag.split_whitespace().next() == Some("basematerials") {
            material_id = attr(&tag, "id").map(str::to_owned);
        } else if tag.split_whitespace().next() == Some("object") {
            object_pid = attr(&tag, "pid").map(str::to_owned);
        } else if tag.split_whitespace().next() == Some("base")
            && let Some(c) = attr(&tag, "displaycolor")
        {
            colours.push(c.to_owned());
        }
    }
    if !colours.is_empty() && (material_id.is_none() || material_id != object_pid) {
        return Err("a colour is defined but the object does not use it".to_owned());
    }
    let mut tris = Vec::new();
    for t in &idx {
        if t.iter().any(|&i| i >= points.len()) {
            return Err("a triangle uses a vertex that is not in the file".to_owned());
        }
        tris.push([points[t[0]], points[t[1]], points[t[2]]]);
    }
    let (corners, volume, area, min, max) = measure(&tris)?;
    Ok(MeshInfo {
        triangles: tris.len(),
        corners,
        volume,
        area,
        min,
        max,
        ascii: false,
        unit,
        colours,
    })
}

/// What is in a DXF.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DxfInfo {
    /// `$ACADVER`, for example `AC1009` (R12).
    pub version: String,
    /// The layers declared in the LAYER table.
    pub layers_declared: Vec<String>,
    /// Entities by `(type, layer)`.
    pub entities: BTreeMap<(String, String), usize>,
    /// `$INSUNITS`.
    pub units_code: Option<i32>,
}

impl DxfInfo {
    /// How many entities of this type, on every layer.
    pub fn count(&self, kind: &str) -> usize {
        self.entities
            .iter()
            .filter(|((k, _), _)| k == kind)
            .map(|(_, n)| n)
            .sum()
    }

    /// How many entities of this type on this layer.
    pub fn count_on(&self, kind: &str, layer: &str) -> usize {
        self.entities
            .get(&(kind.to_owned(), layer.to_owned()))
            .copied()
            .unwrap_or(0)
    }

    /// How many entities (any type) on this layer.
    pub fn on_layer(&self, layer: &str) -> usize {
        self.entities
            .iter()
            .filter(|((_, l), _)| l == layer)
            .map(|(_, n)| n)
            .sum()
    }
}

/// Read a DXF by its group codes: the pairs of a code line and a value line.
pub fn read_dxf(text: &str) -> Result<DxfInfo, String> {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    if !lines.len().is_multiple_of(2) {
        return Err("the group code lines do not come in pairs".to_owned());
    }
    let pairs: Vec<(i32, &str)> = lines
        .chunks(2)
        .map(|c| {
            c[0].parse::<i32>()
                .map(|code| (code, c[1]))
                .map_err(|_| format!("`{}` is not a group code", c[0]))
        })
        .collect::<Result<_, _>>()?;
    if pairs.last() != Some(&(0, "EOF")) {
        return Err("the file does not end with EOF".to_owned());
    }
    let mut info = DxfInfo::default();
    let mut section = "";
    let mut table = "";
    let mut i = 0;
    let mut variable = "";
    while i < pairs.len() {
        let (code, value) = pairs[i];
        match (code, value) {
            (0, "SECTION") => {
                section = pairs.get(i + 1).map_or("", |p| p.1);
                i += 1;
            }
            (0, "ENDSEC") => section = "",
            (9, v) => variable = v,
            (1, v) if section == "HEADER" && variable == "$ACADVER" => info.version = v.to_owned(),
            (70, v) if section == "HEADER" && variable == "$INSUNITS" => {
                info.units_code = v.parse().ok();
            }
            (0, "TABLE") => table = pairs.get(i + 1).map_or("", |p| p.1),
            (0, "ENDTAB") => table = "",
            (0, "LAYER") if section == "TABLES" && table == "LAYER" => {
                let name = pairs[i + 1..]
                    .iter()
                    .take_while(|p| p.0 != 0)
                    .find(|p| p.0 == 2)
                    .map(|p| p.1.to_owned());
                info.layers_declared.extend(name);
            }
            (0, kind) if section == "ENTITIES" => {
                let layer = pairs[i + 1..]
                    .iter()
                    .take_while(|p| p.0 != 0)
                    .find(|p| p.0 == 8)
                    .map_or("0", |p| p.1)
                    .to_owned();
                *info.entities.entry((kind.to_owned(), layer)).or_default() += 1;
            }
            _ => {}
        }
        i += 1;
    }
    if info.version.is_empty() {
        return Err("the header has no $ACADVER".to_owned());
    }
    Ok(info)
}

/// What is in a PDF.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfInfo {
    pub pages: usize,
    /// The MediaBox of each page, in points.
    pub media_boxes: Vec<[f64; 4]>,
    /// Whether every entry of the cross-reference table points at `N 0 obj`.
    pub xref_ok: bool,
    /// Drawing operators found in the page contents (strokes `S`, fills `f`).
    pub has_vector_content: bool,
}

/// Read the structure of a PDF as far as a check needs: header, pages, boxes, cross-reference.
pub fn read_pdf(bytes: &[u8]) -> Result<PdfInfo, String> {
    if !bytes.starts_with(b"%PDF-") {
        return Err("not a PDF: no %PDF- header".to_owned());
    }
    // every byte one character, so offsets in the text are offsets in the file
    let text: String = bytes
        .iter()
        .map(|&b| if b.is_ascii() { b as char } else { '?' })
        .collect();
    if !text.trim_end().ends_with("%%EOF") {
        return Err("the PDF does not end with %%EOF".to_owned());
    }
    let mut boxes = Vec::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find("/MediaBox [") {
        let s = &rest[at + "/MediaBox [".len()..];
        let e = s.find(']').ok_or("an unclosed MediaBox")?;
        let v: Vec<f64> = s[..e]
            .split_whitespace()
            .filter_map(|x| x.parse().ok())
            .collect();
        if v.len() != 4 {
            return Err("a MediaBox without four numbers".to_owned());
        }
        boxes.push([v[0], v[1], v[2], v[3]]);
        rest = &s[e..];
    }
    let start = text
        .rfind("startxref")
        .and_then(|a| {
            text[a + 9..]
                .split_whitespace()
                .next()?
                .parse::<usize>()
                .ok()
        })
        .ok_or("no startxref")?;
    let table = text.get(start..).ok_or("startxref is outside the file")?;
    let mut xref_ok = table.starts_with("xref");
    let mut it = table.lines().skip(1);
    let count: usize = it
        .next()
        .and_then(|l| l.split_whitespace().nth(1)?.parse().ok())
        .unwrap_or(0);
    for (k, l) in it.take(count).enumerate() {
        if k == 0 {
            continue;
        }
        let off: usize = l
            .split_whitespace()
            .next()
            .and_then(|x| x.parse().ok())
            .unwrap_or(usize::MAX);
        let want = format!("{k} 0 obj");
        xref_ok &= bytes.get(off..off + want.len()) == Some(want.as_bytes());
    }
    let pages = text.matches("/Type /Page ").count();
    Ok(PdfInfo {
        pages,
        media_boxes: boxes,
        xref_ok,
        has_vector_content: text.contains(" l\n") || text.contains(" re ") || text.contains(" m "),
    })
}

/// What is in a PNG.
#[derive(Debug, Clone, PartialEq)]
pub struct PngInfo {
    pub width: u32,
    pub height: u32,
    /// Dots to the inch from the `pHYs` chunk, if there is one.
    pub dpi: Option<f64>,
}

/// Read a PNG's chunks (every chunk's checksum is verified).
pub fn read_png(bytes: &[u8]) -> Result<PngInfo, String> {
    const SIG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if !bytes.starts_with(SIG) {
        return Err("not a PNG: wrong signature".to_owned());
    }
    let mut at = SIG.len();
    let (mut w, mut h, mut dpi, mut idat, mut end) = (0u32, 0u32, None, false, false);
    while at + 12 <= bytes.len() {
        let len = be32(&bytes[at..at + 4]) as usize;
        let kind = &bytes[at + 4..at + 8];
        let data = bytes
            .get(at + 8..at + 8 + len)
            .ok_or("a chunk runs past the end")?;
        let crc = bytes
            .get(at + 8 + len..at + 12 + len)
            .ok_or("a chunk has no checksum")?;
        let mut check = kind.to_vec();
        check.extend_from_slice(data);
        if crc32(&check).to_be_bytes() != crc {
            return Err(format!(
                "the {} chunk has a wrong checksum",
                String::from_utf8_lossy(kind)
            ));
        }
        match kind {
            b"IHDR" => {
                w = be32(&data[0..4]);
                h = be32(&data[4..8]);
            }
            b"pHYs" if data[8] == 1 => {
                dpi = Some(f64::from(be32(&data[0..4])) * 0.0254);
            }
            b"IDAT" => idat = true,
            b"IEND" => end = true,
            _ => {}
        }
        at += 12 + len;
    }
    if !idat || !end {
        return Err("the PNG has no picture data or no end".to_owned());
    }
    Ok(PngInfo {
        width: w,
        height: h,
        dpi,
    })
}

fn be32(b: &[u8]) -> u32 {
    b.iter().take(4).fold(0, |a, &x| (a << 8) | u32::from(x))
}

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (n, t) in table.iter_mut().enumerate() {
        let mut c = n as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *t = c;
    }
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c = table[((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

/// What is in an SVG.
#[derive(Debug, Clone, PartialEq)]
pub struct SvgInfo {
    /// The `width` and `height` in millimetres.
    pub width_mm: f64,
    pub height_mm: f64,
    pub view_box: [f64; 4],
    /// Elements by tag name.
    pub elements: BTreeMap<String, usize>,
}

/// Read an SVG's root and count its elements; the tags must be balanced.
pub fn read_svg(text: &str) -> Result<SvgInfo, String> {
    let s = text.find("<svg").ok_or("not an SVG: no <svg> element")?;
    let e = text[s..].find('>').ok_or("the <svg> tag is not closed")?;
    let root = &text[s..s + e];
    let mm = |name: &str| -> Result<f64, String> {
        let v = attr(root, name).ok_or_else(|| format!("the root has no {name}"))?;
        v.strip_suffix("mm")
            .ok_or_else(|| format!("{name} `{v}` is not in mm"))?
            .parse::<f64>()
            .map_err(|_| format!("{name} `{v}` is not a number"))
    };
    let vb: Vec<f64> = attr(root, "viewBox")
        .ok_or("the root has no viewBox")?
        .split_whitespace()
        .filter_map(|x| x.parse().ok())
        .collect();
    if vb.len() != 4 {
        return Err("viewBox does not have four numbers".to_owned());
    }
    let mut elements: BTreeMap<String, usize> = BTreeMap::new();
    let mut depth = 0i32;
    for tag in text.split('<').skip(1) {
        let body = tag.split('>').next().unwrap_or("");
        if body.starts_with('?') || body.starts_with('!') {
            continue;
        }
        if let Some(close) = body.strip_prefix('/') {
            depth -= 1;
            let _ = close;
        } else {
            let name = body
                .split(|c: char| c.is_whitespace() || c == '/')
                .next()
                .unwrap_or("");
            *elements.entry(name.to_owned()).or_default() += 1;
            if !body.ends_with('/') {
                depth += 1;
            }
        }
    }
    if depth != 0 {
        return Err("the tags are not balanced".to_owned());
    }
    Ok(SvgInfo {
        width_mm: mm("width")?,
        height_mm: mm("height")?,
        view_box: [vb[0], vb[1], vb[2], vb[3]],
        elements,
    })
}
