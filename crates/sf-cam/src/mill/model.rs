//! What a part keeps about how it is machined: the setup (work offset, where zero is, the stock
//! round the part, the safe heights), the tools in the machine, the operations in order, and how
//! the program is written. One member of the document's extra map, `extra/machining.json`, so undo,
//! redo, saving and opening carry it; a part without it has no machining.

use serde::{Deserialize, Serialize};
use sf_core::command::CommandError;
use sf_core::model::Document;

use super::tools::Tool;

/// The name of the member in the document's extra map.
pub const MEMBER: &str = "machining.json";
/// The newest layout of the member this build reads and writes.
pub const VERSION: u32 = 1;

/// The kinds of operation.
pub const KINDS: [&str; 9] = [
    "face",
    "pocket",
    "contour",
    "drill",
    "trace",
    "parallel",
    "waterline",
    "trochoidal",
    "adaptive",
];

/// How a pocket's (or an adaptive clearing's) tool gets down into the material.
pub const ENTRIES: [&str; 3] = ["plunge", "helix", "ramp"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Setup {
    /// The work offset the program uses: 54 to 59 (G54 ... G59).
    pub wcs: u32,
    /// Where zero is and which way the axes run: `stock` (the top front left corner of the stock,
    /// the part's own axes), `stock_centre` (the middle of the top of the stock), `plane:<name>`
    /// (a plane of the part: XY, XZ, YZ or a work plane), `sketch:<id>` (the plane of a sketch) or
    /// `ucs:<name>` (a coordinate system of the part).
    pub origin: String,
    /// Stock beyond the part on every side, above its top and below its bottom (mm).
    pub stock_side: f64,
    pub stock_top: f64,
    pub stock_bottom: f64,
    /// Rapid moves between operations happen this far above the top of the stock (mm).
    pub clearance: f64,
    /// Within an operation the tool rises this far above the top of the cut between passes (mm).
    pub retract: f64,
    /// The machine's rapid speed, for the time it takes (mm/min).
    pub rapid_rate: f64,
    /// The material, which picks the cutting data of every tool.
    pub material: String,
    /// The fastest the spindle turns.
    pub max_rpm: f64,
}

impl Default for Setup {
    fn default() -> Setup {
        Setup {
            wcs: 54,
            origin: "stock".into(),
            stock_side: 2.0,
            stock_top: 1.0,
            stock_bottom: 0.0,
            clearance: 10.0,
            retract: 2.0,
            rapid_rate: 3000.0,
            material: "aluminium".into(),
            max_rpm: 24000.0,
        }
    }
}

/// One operation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Operation {
    pub id: i64,
    pub name: String,
    /// face, pocket, contour, drill, trace, parallel, waterline, trochoidal or adaptive.
    pub kind: String,
    /// The number of the tool (in the part's tool table).
    pub tool: u32,
    /// The sketch the geometry comes from (its feature id); none for facing.
    pub sketch: Option<i64>,
    /// Instead of a sketch: faces of the part picked as the geometry (pocket, contour, trace,
    /// trochoidal and adaptive), each a reference (`sf_naming::ShapeRef` as JSON) that finds the face again
    /// after the part changes. Only flat faces that look straight along the work Z axis; faces at
    /// several heights are machined one height after the other, highest first, and faces at one
    /// height that touch are one region (the edges they share are not cut).
    pub faces: Vec<serde_json::Value>,
    /// With picked faces: cut down to each face from the top of the stock above it (the floor of
    /// a pocket), so `top` and `depth` are not used. Off: each face is where the cut starts and
    /// `depth` is measured down from it.
    pub down_to_face: bool,
    pub suppressed: bool,
    /// The height the cut starts at, in the work coordinates; none: the sketch's plane (facing:
    /// the top of the stock).
    pub top: Option<f64>,
    /// How deep below the top (mm). Facing: none means down to the top of the part.
    pub depth: Option<f64>,
    /// Most material taken in one pass downwards (mm); 0 means all at once.
    pub stepdown: f64,
    /// Sideways step between passes (mm).
    pub stepover: f64,
    /// Material left on the walls for a later pass (mm).
    pub leave: f64,
    /// A last pass at the wall with nothing left.
    pub finish: bool,
    /// Contour: `outside` or `inside` the loops.
    pub side: String,
    /// `climb` or `conventional`.
    pub direction: String,
    /// Radius of the arc the tool comes in on and leaves on (mm); 0 for none.
    pub lead_in: f64,
    /// Contour: bridges left standing so the part stays in the stock.
    pub tabs: u32,
    pub tab_width: f64,
    pub tab_height: f64,
    /// Drilling: `drill` (G81) or `peck` (G83).
    pub cycle: String,
    /// Drilling: depth of each peck (mm).
    pub peck: f64,
    /// Parallel and waterline: the height map's spacing (mm) and the step along a row (mm).
    pub resolution: f64,
    /// Pocket, contour and trace: how the tool gets down to each level: `plunge` (straight down),
    /// `helix` (round a circle, going down at `entry_angle`) or `ramp` (along the first pass of a
    /// pocket, or along the end of the path of a contour or trace, at `entry_angle`).
    pub entry: String,
    /// Pocket, contour, trace and trochoidal: the angle the tool goes down at when it does not plunge (degrees).
    pub entry_angle: f64,
    /// Pocket, contour and trace: the diameter of the circle the tool's centre follows on a helix (mm); 0 is half the
    /// tool's diameter.
    pub helix_diameter: f64,
    /// Waterline: the highest scallop wanted on a steep wall (mm); with no stepdown it sets the
    /// stepdown, else it is only checked.
    pub scallop: f64,
    /// Trochoidal: how wide the slot is (mm), more than the tool and at most twice it.
    pub slot_width: f64,
    /// Trochoidal: the most of the tool's edge in the material at once (degrees, below 180).
    pub engagement: f64,
    /// Adaptive: the smallest radius the path turns on (mm); 0 is half the tool's radius.
    pub turn_radius: f64,
}

impl Default for Operation {
    fn default() -> Operation {
        Operation {
            id: 0,
            name: String::new(),
            kind: "pocket".into(),
            tool: 1,
            sketch: None,
            faces: Vec::new(),
            down_to_face: false,
            suppressed: false,
            top: None,
            depth: None,
            stepdown: 0.0,
            stepover: 0.0,
            leave: 0.0,
            finish: true,
            side: "outside".into(),
            direction: "climb".into(),
            lead_in: 0.0,
            tabs: 0,
            tab_width: 4.0,
            tab_height: 1.0,
            cycle: "drill".into(),
            peck: 0.0,
            resolution: 0.25,
            entry: "plunge".into(),
            entry_angle: 3.0,
            helix_diameter: 0.0,
            scallop: 0.0,
            slot_width: 0.0,
            engagement: 90.0,
            turn_radius: 0.0,
        }
    }
}

/// How the program is written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PostSettings {
    /// generic, grbl, mach3, linuxcnc or marlin.
    pub dialect: String,
    /// mm or inch.
    pub units: String,
    pub line_numbers: bool,
    pub comments: bool,
    /// Arcs as G2/G3; off writes them as short lines.
    pub arcs: bool,
    pub program_number: u32,
}

impl Default for PostSettings {
    fn default() -> PostSettings {
        PostSettings {
            dialect: "generic".into(),
            units: "mm".into(),
            line_numbers: false,
            comments: true,
            arcs: true,
            program_number: 1000,
        }
    }
}

/// Everything a part keeps about how it is machined.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Machining {
    pub version: u32,
    pub setup: Setup,
    pub tools: Vec<Tool>,
    pub operations: Vec<Operation>,
    pub post: PostSettings,
    pub next_id: i64,
}

impl Default for Machining {
    fn default() -> Machining {
        Machining {
            version: VERSION,
            setup: Setup::default(),
            tools: Vec::new(),
            operations: Vec::new(),
            post: PostSettings::default(),
            next_id: 1,
        }
    }
}

fn bad_data(detail: impl std::fmt::Display) -> CommandError {
    CommandError::new(
        "bad_machining_data",
        format!("The machining of this part cannot be read: {detail}"),
    )
    .with_hint("The member `extra/machining.json` of the file is damaged or was written by a newer version.")
}

impl Machining {
    /// What the document holds (the default when it holds nothing).
    pub fn read(doc: &Document) -> Result<Machining, CommandError> {
        let Some(v) = doc.extra.get(MEMBER) else {
            return Ok(Machining::default());
        };
        let m: Machining = serde_json::from_value(v.clone()).map_err(bad_data)?;
        if m.version > VERSION {
            return Err(bad_data(format!(
                "version {} is newer than {VERSION}",
                m.version
            )));
        }
        Ok(m)
    }

    pub fn write(&self, doc: &mut Document) {
        if let Ok(v) = serde_json::to_value(self) {
            doc.extra.insert(MEMBER.to_owned(), v);
        }
    }

    pub fn new_id(&mut self) -> i64 {
        let known = self.operations.iter().map(|o| o.id).max().unwrap_or(0);
        let id = self.next_id.max(known + 1);
        self.next_id = id + 1;
        id
    }

    pub fn tool(&self, number: u32) -> Option<&Tool> {
        self.tools.iter().find(|t| t.number == number)
    }

    /// `Pocket 1`, `Pocket 2` ...: the first free name for a kind.
    pub fn unique_name(&self, kind: &str) -> String {
        let base = match kind {
            "face" => "Facing",
            "pocket" => "Pocket",
            "contour" => "Contour",
            "drill" => "Drilling",
            "trace" => "Trace",
            "parallel" => "Parallel",
            "waterline" => "Waterline",
            "trochoidal" => "Trochoidal",
            "adaptive" => "Adaptive",
            other => other,
        };
        let mut i = 1;
        while self
            .operations
            .iter()
            .any(|o| o.name == format!("{base} {i}"))
        {
            i += 1;
        }
        format!("{base} {i}")
    }
}
