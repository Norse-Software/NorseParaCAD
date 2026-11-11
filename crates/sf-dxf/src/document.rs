//! The document: entities in the order they were added, then the whole file.

use std::fmt::Write;
use std::path::{Path, PathBuf};

/// How finely a spline is approximated, in mm.
pub const DEFLECTION: f64 = 0.01;

const COLOURS: [i32; 7] = [7, 1, 3, 5, 2, 4, 6];

fn pair(out: &mut String, code: i32, value: impl std::fmt::Display) {
    let _ = write!(out, "{code}\n{value}\n");
}

/// Six decimals. A number that rounds to nothing is written as plain zero: the old program wrote
/// "-0.000000" for the fifteenth-decimal noise of a negative sign, which differs from one kernel
/// to the next and means nothing to a machine.
fn n6(v: f64) -> String {
    let s = format!("{v:.6}");
    match s.strip_prefix('-') {
        Some(rest) if rest.bytes().all(|b| b == b'0' || b == b'.') => rest.to_owned(),
        _ => s,
    }
}

/// An angle within one turn, six decimals. An angle that rounds to a whole turn is written as
/// zero, the same direction, so a minus sign on noise does not move it from one end of the circle
/// to the other.
fn angle(degrees: f64) -> String {
    let s = n6(degrees.rem_euclid(360.0));
    if s == "360.000000" {
        "0.000000".to_owned()
    } else {
        s
    }
}

/// Accumulates R12 entities, then renders the whole file.
#[derive(Debug, Clone)]
pub struct DxfDocument {
    entities: Vec<String>,
    min: [f64; 2],
    max: [f64; 2],
    /// Every layer written has to be declared, or strict readers reject the file.
    layers: Vec<String>,
}

impl Default for DxfDocument {
    fn default() -> Self {
        DxfDocument::new()
    }
}

impl DxfDocument {
    pub fn new() -> DxfDocument {
        DxfDocument {
            entities: Vec::new(),
            min: [1e18, 1e18],
            max: [-1e18, -1e18],
            layers: vec!["0".to_owned()],
        }
    }

    /// How many entities have been added.
    pub fn len(&self) -> usize {
        self.entities.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
    }

    /// The layers declared, in the order they first appeared.
    pub fn layers(&self) -> &[String] {
        &self.layers
    }

    fn layer(&mut self, name: &str) -> String {
        if !self.layers.iter().any(|l| l == name) {
            self.layers.push(name.to_owned());
        }
        name.to_owned()
    }

    fn touch(&mut self, x: f64, y: f64) {
        self.min = [self.min[0].min(x), self.min[1].min(y)];
        self.max = [self.max[0].max(x), self.max[1].max(y)];
    }

    pub fn line(&mut self, a: [f64; 2], b: [f64; 2], layer: &str) {
        self.touch(a[0], a[1]);
        self.touch(b[0], b[1]);
        let mut e = String::new();
        pair(&mut e, 0, "LINE");
        pair(&mut e, 8, self.layer(layer));
        pair(&mut e, 10, n6(a[0]));
        pair(&mut e, 20, n6(a[1]));
        pair(&mut e, 30, "0.0");
        pair(&mut e, 11, n6(b[0]));
        pair(&mut e, 21, n6(b[1]));
        pair(&mut e, 31, "0.0");
        self.entities.push(e);
    }

    /// An R12 TEXT entity, placed by its baseline, one entity per line: R12 has no multi-line
    /// text, and a reader that meets a newline inside a TEXT string does something different in
    /// every application. `align` is "left", "centre" (or "center") or "right"; anything else is left.
    pub fn text(&mut self, at: [f64; 2], height: f64, content: &str, layer: &str, align: &str) {
        let content = content.replace('\r', "");
        if content.is_empty() {
            return;
        }
        let justify = match align {
            "centre" | "center" => 1,
            "right" => 2,
            _ => 0,
        };
        for (index, piece) in content.split('\n').enumerate() {
            if piece.is_empty() {
                continue;
            }
            let y = at[1] - index as f64 * height * 1.6;
            self.touch(at[0], y);
            self.touch(
                at[0] + height * 0.7 * piece.chars().count() as f64,
                y + height,
            );
            let mut e = String::new();
            pair(&mut e, 0, "TEXT");
            pair(&mut e, 8, self.layer(layer));
            pair(&mut e, 10, n6(at[0]));
            pair(&mut e, 20, n6(y));
            pair(&mut e, 30, "0.0");
            pair(&mut e, 40, n6(height));
            pair(&mut e, 1, piece);
            if justify != 0 {
                // a justified TEXT needs its alignment point as well, or the code 72 is quietly
                // ignored
                pair(&mut e, 72, justify);
                pair(&mut e, 11, n6(at[0]));
                pair(&mut e, 21, n6(y));
                pair(&mut e, 31, "0.0");
            }
            self.entities.push(e);
        }
    }

    pub fn circle(&mut self, centre: [f64; 2], radius: f64, layer: &str) {
        self.touch(centre[0] - radius, centre[1] - radius);
        self.touch(centre[0] + radius, centre[1] + radius);
        let mut e = String::new();
        pair(&mut e, 0, "CIRCLE");
        pair(&mut e, 8, self.layer(layer));
        pair(&mut e, 10, n6(centre[0]));
        pair(&mut e, 20, n6(centre[1]));
        pair(&mut e, 30, "0.0");
        pair(&mut e, 40, n6(radius));
        self.entities.push(e);
    }

    /// An arc, anticlockwise from `start_deg` to `end_deg`.
    pub fn arc(
        &mut self,
        centre: [f64; 2],
        radius: f64,
        start_deg: f64,
        end_deg: f64,
        layer: &str,
    ) {
        self.touch(centre[0] - radius, centre[1] - radius);
        self.touch(centre[0] + radius, centre[1] + radius);
        let mut e = String::new();
        pair(&mut e, 0, "ARC");
        pair(&mut e, 8, self.layer(layer));
        pair(&mut e, 10, n6(centre[0]));
        pair(&mut e, 20, n6(centre[1]));
        pair(&mut e, 30, "0.0");
        pair(&mut e, 40, n6(radius));
        pair(&mut e, 50, angle(start_deg));
        pair(&mut e, 51, angle(end_deg));
        self.entities.push(e);
    }

    /// A polyline; fewer than two points is nothing.
    pub fn polyline(&mut self, points: &[[f64; 2]], closed: bool, layer: &str) {
        if points.len() < 2 {
            return;
        }
        for p in points {
            self.touch(p[0], p[1]);
        }
        let mut e = String::new();
        pair(&mut e, 0, "LWPOLYLINE");
        pair(&mut e, 8, self.layer(layer));
        pair(&mut e, 100, "AcDbEntity");
        pair(&mut e, 100, "AcDbPolyline");
        pair(&mut e, 90, points.len());
        pair(&mut e, 70, i32::from(closed));
        for p in points {
            pair(&mut e, 10, n6(p[0]));
            pair(&mut e, 20, n6(p[1]));
        }
        self.entities.push(e);
    }

    /// The whole file, with `\n` line ends.
    pub fn render(&self) -> String {
        let (min, max) = if self.min[0] > self.max[0] {
            ([0.0; 2], [0.0; 2])
        } else {
            (self.min, self.max)
        };
        let mut out = String::new();
        pair(&mut out, 0, "SECTION");
        pair(&mut out, 2, "HEADER");
        pair(&mut out, 9, "$ACADVER");
        pair(&mut out, 1, "AC1009");
        pair(&mut out, 9, "$INSUNITS");
        pair(&mut out, 70, 4); // millimetres
        pair(&mut out, 9, "$EXTMIN");
        pair(&mut out, 10, n6(min[0]));
        pair(&mut out, 20, n6(min[1]));
        pair(&mut out, 30, "0.0");
        pair(&mut out, 9, "$EXTMAX");
        pair(&mut out, 10, n6(max[0]));
        pair(&mut out, 20, n6(max[1]));
        pair(&mut out, 30, "0.0");
        pair(&mut out, 0, "ENDSEC");

        pair(&mut out, 0, "SECTION");
        pair(&mut out, 2, "TABLES");
        pair(&mut out, 0, "TABLE");
        pair(&mut out, 2, "LAYER");
        pair(&mut out, 70, self.layers.len());
        for (i, name) in self.layers.iter().enumerate() {
            pair(&mut out, 0, "LAYER");
            pair(&mut out, 2, name);
            pair(&mut out, 70, 0);
            pair(&mut out, 62, COLOURS[i % COLOURS.len()]);
            pair(&mut out, 6, "CONTINUOUS");
        }
        pair(&mut out, 0, "ENDTAB");
        pair(&mut out, 0, "ENDSEC");

        pair(&mut out, 0, "SECTION");
        pair(&mut out, 2, "ENTITIES");
        for e in &self.entities {
            out.push_str(e);
        }
        pair(&mut out, 0, "ENDSEC");
        pair(&mut out, 0, "EOF");
        out
    }

    /// The file as it is written: ASCII (anything else becomes `?`) and `\r\n` line ends.
    pub fn file_text(&self) -> String {
        self.render()
            .chars()
            .map(|c| if c.is_ascii() { c } else { '?' })
            .collect::<String>()
            .replace('\n', "\r\n")
    }

    /// Write the file; `.dxf` is added when the name lacks it. Returns the path written.
    pub fn save(&self, path: &Path) -> std::io::Result<PathBuf> {
        let mut path = path.to_path_buf();
        let text = path.to_string_lossy().to_lowercase();
        if !text.ends_with(".dxf") {
            let mut s = path.into_os_string();
            s.push(".dxf");
            path = PathBuf::from(s);
        }
        std::fs::write(&path, self.file_text())?;
        Ok(path)
    }
}
