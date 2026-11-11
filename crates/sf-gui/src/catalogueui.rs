//! The parts catalogue in the window: bolts, screws, nuts and washers to their standards, looked up
//! by words and group, with the size, length and thread of each chosen and its main sizes read
//! out. A part is made with `catalog.make`, the command an agent gives; in an assembly it is saved
//! beside the assembly and placed in it with `assembly.place`, as a file is placed. The window
//! only draws what `catalog.list` and `catalog.dimensions` say, with the source of the numbers and
//! whether they were verified under them.
//!
//! Gears, springs and the chain sprocket have no sizes: they are made from parameters typed in a
//! form (the module and the number of teeth of a gear, the wire and coil of a spring), and the
//! numbers that follow from them (pitch, tip and root diameter, rate) are read out as they are
//! typed, by `catalog.dimensions` with `params`, which also names a parameter that is wrong.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::shell::Shell;

/// The ways a thread is shown: what `catalog.make` is told, and what the window says.
pub const THREADS: [(&str, &str); 3] = [
    ("none", "None"),
    ("cosmetic", "Marked only (cosmetic)"),
    ("modelled", "Cut as shape (modelled)"),
];

/// The id of the window (its place on the screen is kept under it).
pub const WINDOW: &str = "catalogue_window";

/// The thread a part gets when nothing else was chosen: marked, not cut.
const DEFAULT_THREAD: usize = 1;

/// A kind of standard part, as `catalog.list` gives it: its sizes with the lengths of each.
#[derive(Debug, Clone, PartialEq)]
pub struct KindRow {
    pub id: String,
    pub name: String,
    pub standard: String,
    pub group: String,
    pub has_length: bool,
    pub sizes: Vec<(String, Vec<f64>)>,
    /// Made from parameters (a gear, a spring), not in sizes.
    pub generator: bool,
    /// The parameters of a kind made from them, in the order of the form.
    pub params: Vec<ParamRow>,
}

/// A parameter of a kind made from parameters, as `catalog.list` gives it.
#[derive(Debug, Clone, PartialEq)]
pub struct ParamRow {
    pub name: String,
    /// `mm`, `deg`, `MPa`, `N` or nothing.
    pub unit: String,
    /// `number`, `whole` or `choice`.
    pub kind: String,
    /// The default as it is first written in the form.
    pub default: String,
    pub choices: Vec<String>,
    pub what: String,
}

impl ParamRow {
    fn from_json(v: &Value) -> Option<ParamRow> {
        let default = match &v["default"] {
            Value::String(w) => w.clone(),
            d => num(d.as_f64()?),
        };
        Some(ParamRow {
            name: v["name"].as_str()?.to_owned(),
            unit: v["unit"].as_str().unwrap_or("").to_owned(),
            kind: v["kind"].as_str().unwrap_or("number").to_owned(),
            default,
            choices: v["choices"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| c.as_str().map(str::to_owned))
                .collect(),
            what: v["what"].as_str().unwrap_or("").to_owned(),
        })
    }

    /// The name in the form: `Pressure angle` for `pressure_angle`.
    pub fn label(&self) -> String {
        words_of(&self.name)
    }
}

/// A name with its underscores as spaces and a capital first: `Face width`.
fn words_of(name: &str) -> String {
    let w = name.replace('_', " ");
    let mut c = w.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => w,
    }
}

/// The words a choice is shown in.
pub fn choice_words(word: &str) -> String {
    match word {
        "iso54" => "ISO 54 series".to_owned(),
        "free" => "Any module".to_owned(),
        "din6885" => "DIN 6885 key".to_owned(),
        "closed_ground" => "Closed and ground".to_owned(),
        other => words_of(other),
    }
}

impl KindRow {
    fn from_json(v: &Value) -> Option<KindRow> {
        Some(KindRow {
            id: v["id"].as_str()?.to_owned(),
            name: v["name"].as_str().unwrap_or("").to_owned(),
            standard: v["standard"].as_str().unwrap_or("").to_owned(),
            group: v["group"].as_str().unwrap_or("").to_owned(),
            has_length: v["has_length"].as_bool().unwrap_or(false),
            sizes: v["sizes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| {
                    Some((
                        s["size"].as_str()?.to_owned(),
                        s["lengths"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_f64)
                            .collect(),
                    ))
                })
                .collect(),
            generator: v["generator"].as_bool().unwrap_or(false),
            params: v["params"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(ParamRow::from_json)
                .collect(),
        })
    }

    /// It has a thread, which can be marked, cut or left out: a bolt, a screw or a nut.
    pub fn threaded(&self) -> bool {
        matches!(self.group.as_str(), "Bolts" | "Screws" | "Nuts")
    }

    /// What the header of the kind says: `ISO 4017 Hex head bolt, full thread`.
    pub fn title(&self) -> String {
        format!("{} {}", self.standard, self.name)
    }

    fn lengths(&self, size: &str) -> &[f64] {
        self.sizes
            .iter()
            .find(|(s, _)| s == size)
            .map_or(&[], |(_, l)| l.as_slice())
    }
}

/// What is chosen for a kind: kept while the window lives, whatever the list shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Pick {
    pub size: String,
    pub length: Option<f64>,
    /// Index into [`THREADS`].
    pub thread: usize,
    /// What is written for each parameter of a kind made from them (name, text), in order.
    pub values: Vec<(String, String)>,
}

impl Pick {
    /// What is written for a parameter.
    pub fn value(&self, name: &str) -> Option<&str> {
        self.values
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

/// A part being added to the assembly: made and saved, placed, then its own tab closed.
#[derive(Debug, Clone, PartialEq)]
pub enum Adding {
    Making { assembly: String },
    Placing { assembly: String, part: String },
    Closing { assembly: String },
    Showing,
}

/// What the window of the catalogue keeps.
#[derive(Debug, Clone, PartialEq)]
pub struct CatalogueUi {
    pub open: bool,
    pub query: String,
    /// The group shown; `None` is all of them.
    pub group: Option<String>,
    pub groups: Vec<String>,
    pub kinds: Vec<KindRow>,
    pub loaded: bool,
    /// The list is not what the search and the group say: ask again when nothing is on its way.
    pub want: bool,
    /// Lists asked for and not yet answered, and the most there ever were at once.
    pub in_flight: usize,
    pub most_in_flight: usize,
    /// The kind whose header is open (one at a time).
    pub expanded: Option<String>,
    pub picks: HashMap<String, Pick>,
    /// The read-outs of the main sizes, by kind, size and length.
    pub dims: HashMap<String, String>,
    /// Where the numbers of each read-out come from, by the same key as `dims`.
    pub sources: HashMap<String, String>,
    /// The source line last read out for each kind, shown while a new size is being read (so
    /// the buttons above it do not jump).
    pub last_source: HashMap<String, String>,
    /// The numbers last read out for each kind made from parameters, shown while new ones are
    /// read (so the form does not jump as it is typed in).
    pub last_dims: HashMap<String, String>,
    /// The read-out asked for and not yet answered.
    pub dims_asking: Option<String>,
    /// A part being made with Make a part.
    pub making: bool,
    pub adding: Option<Adding>,
    pub note: String,
    pub note_is_error: bool,
    /// The folder the session keeps to, if it keeps to one.
    pub project: Option<PathBuf>,
}

impl CatalogueUi {
    fn new(project: Option<PathBuf>) -> CatalogueUi {
        CatalogueUi {
            open: true,
            query: String::new(),
            group: None,
            groups: Vec::new(),
            kinds: Vec::new(),
            loaded: false,
            want: true,
            in_flight: 0,
            most_in_flight: 0,
            expanded: None,
            picks: HashMap::new(),
            dims: HashMap::new(),
            sources: HashMap::new(),
            last_source: HashMap::new(),
            last_dims: HashMap::new(),
            dims_asking: None,
            making: false,
            adding: None,
            note: String::new(),
            note_is_error: false,
            project,
        }
    }

    fn busy(&self) -> bool {
        self.making || self.adding.is_some()
    }

    fn say(&mut self, text: impl Into<String>, error: bool) {
        self.note = text.into();
        self.note_is_error = error;
    }

    /// The pick of every kind listed made to fit what it is made in.
    fn fit_picks(&mut self) {
        for k in &self.kinds {
            let p = self.picks.entry(k.id.clone()).or_insert_with(|| Pick {
                size: String::new(),
                length: None,
                thread: DEFAULT_THREAD,
                values: Vec::new(),
            });
            fit(k, p);
        }
    }
}

/// The nominal diameter of a metric size: `M8` is 8.
fn diameter(size: &str) -> Option<f64> {
    size.trim_start_matches(['M', 'm']).parse().ok()
}

/// A number as a person writes it: `40`, `5.3`.
pub fn num(x: f64) -> String {
    let r = (x * 1e6).round() / 1e6;
    if (r - r.round()).abs() < 1e-9 {
        format!("{}", r.round() as i64)
    } else {
        format!("{r}")
    }
}

/// The size of a pick made one the kind is listed in (M8, or the middle one), and its length one
/// that size is made in: the same if it can be, else the nearest; four diameters long at first.
pub fn fit(k: &KindRow, p: &mut Pick) {
    if k.generator {
        // every parameter has a value, the default when nothing was written; what was written
        // for one is kept
        let mut values = Vec::with_capacity(k.params.len());
        for q in &k.params {
            let v = p
                .value(&q.name)
                .map_or_else(|| q.default.clone(), str::to_owned);
            values.push((q.name.clone(), v));
        }
        p.values = values;
        p.length = None;
        return;
    }
    if !k.sizes.iter().any(|(s, _)| *s == p.size) {
        let pick = k
            .sizes
            .iter()
            .find(|(s, _)| s == "M8")
            .or_else(|| k.sizes.get(k.sizes.len() / 2));
        if let Some((s, _)) = pick {
            p.size.clone_from(s);
        }
    }
    if !k.has_length {
        p.length = None;
        return;
    }
    let lengths = k.lengths(&p.size);
    if p.length
        .is_some_and(|l| lengths.iter().any(|x| (x - l).abs() < 1e-9))
    {
        return;
    }
    let want = p
        .length
        .or_else(|| diameter(&p.size).map(|d| 4.0 * d))
        .unwrap_or(0.0);
    p.length = lengths
        .iter()
        .copied()
        .min_by(|a, b| (a - want).abs().total_cmp(&(b - want).abs()));
}

/// The parameters of a pick as `catalog.make` and `catalog.dimensions` take them, or what is
/// wrong with one of them, named: `Teeth: write a number.`
pub fn params_of(k: &KindRow, p: &Pick) -> Result<Value, String> {
    let mut out = serde_json::Map::new();
    for q in &k.params {
        let text = p.value(&q.name).unwrap_or(&q.default).trim();
        let v = if q.kind == "choice" {
            json!(text)
        } else {
            match text.replace(',', ".").parse::<f64>() {
                Ok(x) if x.is_finite() => json!(x),
                _ => return Err(format!("{}: write a number.", q.label())),
            }
        };
        out.insert(q.name.clone(), v);
    }
    Ok(Value::Object(out))
}

/// A short, stable mark of a set of parameters, for the name of the file a part is saved in.
fn mark(params: &Value) -> String {
    let mut h: u32 = 0x811c_9dc5;
    for b in params.to_string().bytes() {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    format!("{h:08x}")
}

/// The name a part is given: `ISO 4017 M8x30`, `ISO 4032 M10`, `Spur gear`.
pub fn title_of(k: &KindRow, p: &Pick) -> String {
    if k.generator {
        return k.name.clone();
    }
    match p.length {
        Some(l) => format!("{} {}x{}", k.standard, p.size, num(l)),
        None => format!("{} {}", k.standard, p.size),
    }
}

fn dims_key(id: &str, size: &str, length: Option<f64>) -> String {
    format!("{id}|{size}|{}", length.map(num).unwrap_or_default())
}

/// The key of a read-out: by kind, size and length, or by kind and parameters.
fn key_of(k: &KindRow, p: &Pick) -> Result<String, String> {
    if k.generator {
        params_of(k, p).map(|v| format!("{}|{v}", k.id))
    } else {
        Ok(dims_key(&k.id, &p.size, p.length))
    }
}

/// The numbers that follow from the parameters, one line each (`Pitch diameter: 40 mm`), from
/// what `catalog.dimensions` answered.
pub fn results_text(r: &Value) -> String {
    let mut lines = Vec::new();
    for (name, x) in r["results"].as_object().into_iter().flatten() {
        let Some(v) = x["value"].as_f64() else {
            continue;
        };
        let v = num((v * 1000.0).round() / 1000.0);
        let line = match x["unit"].as_str().unwrap_or("") {
            "" => format!("{}: {v}", words_of(name)),
            "deg" => format!("{}: {v} degrees", words_of(name)),
            u => format!("{}: {v} {u}", words_of(name)),
        };
        lines.push(line);
    }
    lines.join("\n")
}

/// The main sizes in words, from what `catalog.dimensions` answered.
pub fn dims_text(r: &Value) -> String {
    const WORDS: [(&str, &str); 10] = [
        ("pitch", "pitch"),
        ("s", "across flats"),
        ("e", "across corners"),
        ("k", "head height"),
        ("dk", "head diameter"),
        ("t", "socket depth"),
        ("m", "nut height"),
        ("d1", "hole"),
        ("d2", "outside diameter"),
        ("h", "thickness"),
    ];
    let d = &r["dimensions"];
    let mut parts = Vec::new();
    if r["thread"].is_string() {
        // a bolt, screw, nut or washer: its sizes have names a person knows
        for (key, word) in WORDS {
            if let Some(x) = d[key].as_f64() {
                parts.push(format!("{word} {}", num(x)));
            }
        }
    } else {
        // another standard part: the sizes as its standard names them
        for (key, x) in d.as_object().into_iter().flatten() {
            if let Some(x) = x.as_f64() {
                parts.push(format!("{key} {}", num(x)));
            }
        }
    }
    if let Some(t) = r["thread_length"].as_f64() {
        parts.push(format!("thread length {}", num(t)));
    }
    format!("In mm: {}", parts.join(", "))
}

/// Where the numbers of a read-out come from, from what `catalog.dimensions` answered:
/// `Source: ISO 4017 (values re-keyed). Status: unverified.` `None` when it does not say.
pub fn source_text(r: &Value) -> Option<String> {
    let summary = r["source"]["summary"].as_str().filter(|s| !s.is_empty())?;
    let flag = r["verified"].as_str().unwrap_or("unverified");
    Some(format!("Source: {summary}. Status: {flag}."))
}

fn error_words(result: &Value) -> String {
    let e = &result["error"];
    let mut text = e["message"]
        .as_str()
        .unwrap_or("That did not work.")
        .to_owned();
    if let Some(h) = e["hint"].as_str().filter(|h| !h.is_empty()) {
        text.push(' ');
        text.push_str(h);
    }
    text
}

/// Whether `dir` is in `project` (or there is no project to keep to).
fn inside(dir: &Path, project: Option<&Path>) -> bool {
    let Some(project) = project else {
        return true;
    };
    let canon = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    canon(dir).starts_with(canon(project))
}

impl Shell {
    /// Open the window of the parts catalogue (it remembers what was chosen).
    pub fn catalogue_open(&mut self) {
        let Some(l) = &self.live else {
            self.status = "Catalogue: there is no session".into();
            return;
        };
        match &mut self.catalogue {
            Some(c) => {
                c.open = true;
                c.want = true;
            }
            None => {
                let project = l.host.run(|s, _| s.project_dir.clone()).flatten();
                self.catalogue = Some(CatalogueUi::new(project));
            }
        }
    }

    /// The folder a part for the assembly in front is saved in: the assembly's own, the one used
    /// last, or the session's project folder; one outside the project folder is not written to.
    fn catalogue_folder(&self) -> Option<PathBuf> {
        let project = self.catalogue.as_ref().and_then(|c| c.project.clone());
        let own = self
            .docs
            .get(self.active)
            .and_then(|d| d.path.as_deref())
            .and_then(|p| Path::new(p).parent())
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf);
        [own, self.last_folder.clone(), project.clone()]
            .into_iter()
            .flatten()
            .find(|d| inside(d, project.as_deref()))
    }

    /// An answer to a command of the catalogue window. True when it was one.
    pub fn catalogue_answered(&mut self, name: &str, result: &Value) -> bool {
        let Some(c) = &mut self.catalogue else {
            return false;
        };
        let ok = result["ok"] == json!(true);
        let r = &result["result"];
        match name {
            "catalog.list" => {
                c.in_flight = c.in_flight.saturating_sub(1);
                if ok {
                    c.loaded = true;
                    c.kinds = r["kinds"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(KindRow::from_json)
                        .collect();
                    c.groups = r["groups"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|g| g.as_str().map(str::to_owned))
                        .collect();
                    c.fit_picks();
                    if c.note_is_error {
                        c.note.clear();
                    }
                } else {
                    c.say(error_words(result), true);
                }
                true
            }
            "catalog.dimensions" => {
                if let Some(key) = c.dims_asking.take() {
                    let text = if ok && r["results"].is_object() {
                        let t = results_text(r);
                        let kind = key.split('|').next().unwrap_or_default().to_owned();
                        c.last_dims.insert(kind, t.clone());
                        t
                    } else if ok {
                        dims_text(r)
                    } else {
                        error_words(result)
                    };
                    match source_text(r).filter(|_| ok) {
                        Some(s) => {
                            let kind = key.split('|').next().unwrap_or_default().to_owned();
                            c.last_source.insert(kind, s.clone());
                            c.sources.insert(key.clone(), s)
                        }
                        None => c.sources.remove(&key),
                    };
                    c.dims.insert(key, text);
                }
                true
            }
            "catalog.make" => {
                let adding = c.adding.clone();
                c.making = false;
                if !ok {
                    c.adding = None;
                    c.say(error_words(result), true);
                    return true;
                }
                let title = r["title"].as_str().unwrap_or("The part").to_owned();
                match adding {
                    Some(Adding::Making { assembly }) => {
                        let part = r["doc"].as_str().unwrap_or_default().to_owned();
                        let path = r["saved"]["path"].as_str().unwrap_or_default().to_owned();
                        c.adding = Some(Adding::Placing {
                            assembly: assembly.clone(),
                            part,
                        });
                        c.say(format!("{title} is saved; placing it..."), false);
                        if let Some(l) = &self.live {
                            l.command("assembly.place", json!({"doc": assembly, "path": path}));
                        }
                    }
                    _ => c.say(format!("{title} is made, in a tab of its own."), false),
                }
                true
            }
            "assembly.place" | "document.close" | "document.activate" => {
                let Some(stage) = c.adding.clone() else {
                    return false;
                };
                match (name, stage) {
                    ("assembly.place", Adding::Placing { assembly, part }) => {
                        if !ok {
                            c.adding = None;
                            c.say(error_words(result), true);
                            return true;
                        }
                        let placed = r["name"].as_str().unwrap_or("The part");
                        c.say(format!("{placed} is in the assembly."), false);
                        self.status = format!("{placed} placed");
                        if part.is_empty() {
                            // a file that was there already: no tab was opened for it
                            c.adding = None;
                            return true;
                        }
                        c.adding = Some(Adding::Closing { assembly });
                        // the part is saved: its own tab is not needed
                        if let Some(l) = &self.live {
                            l.command("document.close", json!({"doc": part}));
                        }
                        true
                    }
                    ("document.close", Adding::Closing { assembly }) => {
                        c.adding = Some(Adding::Showing);
                        if let Some(l) = &self.live {
                            l.command("document.activate", json!({"doc": assembly}));
                        }
                        true
                    }
                    ("document.activate", Adding::Showing) => {
                        c.adding = None;
                        true
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// Ask for the list or a read-out when they are wanted and nothing is on its way.
    fn catalogue_ask(&mut self) {
        let Some(l) = &self.live else {
            return;
        };
        let Some(c) = &mut self.catalogue else {
            return;
        };
        if c.want && c.in_flight == 0 {
            c.want = false;
            let mut args = json!({});
            let q = c.query.trim();
            if !q.is_empty() {
                args["query"] = json!(q);
            }
            if let Some(g) = &c.group {
                args["group"] = json!(g);
            }
            c.in_flight += 1;
            c.most_in_flight = c.most_in_flight.max(c.in_flight);
            l.command("catalog.list", args);
        }
        if c.dims_asking.is_none()
            && let Some(id) = &c.expanded
            && let Some(p) = c.picks.get(id)
            && let Some(k) = c.kinds.iter().find(|k| k.id == *id)
            && let Ok(key) = key_of(k, p)
            && !c.dims.contains_key(&key)
        {
            let mut args = json!({"kind": id});
            if k.generator {
                args["params"] = params_of(k, p).unwrap_or_default();
            } else {
                args["size"] = json!(p.size);
                if let Some(len) = p.length {
                    args["length"] = json!(len);
                }
            }
            c.dims_asking = Some(key);
            l.command("catalog.dimensions", args);
        }
    }

    /// Make the part chosen of a kind: on its own, or saved and placed in the assembly in front.
    fn catalogue_make(&mut self, id: &str, to_assembly: bool) {
        let folder = to_assembly.then(|| self.catalogue_folder());
        let assembly = self.docs.get(self.active).and_then(|d| d.id.clone());
        let Some(l) = &self.live else {
            return;
        };
        let Some(c) = &mut self.catalogue else {
            return;
        };
        let (Some(k), Some(p)) = (c.kinds.iter().find(|k| k.id == id), c.picks.get(id)) else {
            return;
        };
        let mut args = json!({"kind": k.id});
        let mut generated = None;
        if k.generator {
            match params_of(k, p) {
                Ok(v) => {
                    args["params"] = v.clone();
                    generated = Some(v);
                }
                Err(why) => {
                    c.say(why, true);
                    return;
                }
            }
        } else {
            args["size"] = json!(p.size);
        }
        if k.threaded() {
            args["thread"] = json!(THREADS[p.thread.min(2)].0);
        }
        if let Some(len) = p.length {
            args["length"] = json!(len);
        }
        let title = title_of(k, p);
        match folder {
            None => {
                c.making = true;
                c.say(format!("Making {title}..."), false);
            }
            Some(None) => {
                c.say(
                    "Save the assembly first: the part is saved beside it, and it has no folder yet.",
                    true,
                );
                return;
            }
            Some(Some(dir)) => {
                let Some(assembly) = assembly else {
                    return;
                };
                // a part with its thread cut is not the same file as one with it marked, and a
                // gear of other parameters not the same as this one
                let file = match (&generated, THREADS[p.thread.min(2)].0) {
                    (Some(v), _) => format!("{title} {}.sforge", mark(v)),
                    (None, other) if k.threaded() && other != "cosmetic" => {
                        format!("{title} ({other}).sforge")
                    }
                    _ => format!("{title}.sforge"),
                };
                let path = dir.join(file);
                if path.exists() {
                    // the same standard part is there already: place that one
                    c.adding = Some(Adding::Placing {
                        assembly: assembly.clone(),
                        part: String::new(),
                    });
                    c.say(format!("{title} was saved before; placing it..."), false);
                    l.command(
                        "assembly.place",
                        json!({"doc": assembly, "path": path.to_string_lossy()}),
                    );
                    return;
                }
                args["path"] = json!(path.to_string_lossy());
                c.adding = Some(Adding::Making { assembly });
                c.say(format!("Making {title} for the assembly..."), false);
            }
        }
        l.command("catalog.make", args);
    }

    /// The window of the parts catalogue.
    pub fn catalogue_ui(&mut self, ctx: &egui::Context) {
        if !self.catalogue.as_ref().is_some_and(|c| c.open) {
            return;
        }
        self.catalogue_ask();
        let in_assembly = self.assembly_in_front();
        let Some(mut c) = self.catalogue.take() else {
            return;
        };
        if c.want || c.in_flight > 0 || c.dims_asking.is_some() || c.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        let mut open = true;
        let mut make: Option<(String, bool)> = None;
        self.centred_tall(egui::Window::new("Parts catalogue"))
            .id(egui::Id::new(WINDOW))
            .open(&mut open)
            .default_width(420.0)
            .max_width(420.0)
            .show(ctx, |ui| {
                ui.set_max_width(400.0);
                let s = ui.add(
                    egui::TextEdit::singleline(&mut c.query)
                        .hint_text("Search the catalogue")
                        .desired_width(f32::INFINITY),
                );
                s.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::TextEdit, true, "Search the catalogue")
                });
                if s.changed() {
                    c.want = true;
                }
                ui.horizontal_wrapped(|ui| {
                    let mut chosen: Option<Option<String>> = None;
                    let all = std::iter::once(None).chain(c.groups.iter().cloned().map(Some));
                    for g in all {
                        let label = g.clone().unwrap_or_else(|| "All".to_owned());
                        let on = c.group == g;
                        let b = ui.selectable_label(on, &label);
                        b.widget_info(|| {
                            WidgetInfo::selected(WidgetType::Button, true, on, label.clone())
                        });
                        if crate::tips::on(b, "catalogue:Group", &label, None).clicked() && !on {
                            chosen = Some(g);
                        }
                    }
                    if let Some(g) = chosen {
                        c.group = g;
                        c.want = true;
                    }
                });
                ui.separator();
                if !c.loaded {
                    ui.label("Reading the catalogue...");
                } else if c.kinds.is_empty() {
                    ui.label("Nothing in the catalogue fits these words.");
                }
                let busy = c.busy();
                let kinds = c.kinds.clone();
                // the list takes most of the height of the screen, so the form of a gear and
                // the numbers read out under it are in sight together
                let room = (ui.ctx().content_rect().height() * 0.8 - 150.0).max(140.0);
                egui::ScrollArea::vertical()
                    .max_height(room)
                    .min_scrolled_height(room)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for k in &kinds {
                            let is_open = c.expanded.as_deref() == Some(k.id.as_str());
                            let h = egui::CollapsingHeader::new(k.title())
                                .id_salt(("catalogue_kind", &k.id))
                                .open(Some(is_open))
                                .show(ui, |ui| {
                                    kind_body(ui, k, &mut c, busy, in_assembly, &mut make);
                                });
                            if h.header_response.clicked() {
                                c.expanded = if is_open { None } else { Some(k.id.clone()) };
                            }
                        }
                    });
                if !c.note.is_empty() {
                    let colour = if c.note_is_error {
                        Color32::from_rgb(235, 140, 60)
                    } else {
                        ui.visuals().weak_text_color()
                    };
                    ui.add(egui::Label::new(RichText::new(c.note.clone()).color(colour)).wrap());
                }
            });
        c.open = open;
        self.catalogue = Some(c);
        if let Some((id, to_assembly)) = make {
            self.catalogue_make(&id, to_assembly);
        }
    }
}

/// A drop-down with a name, as `featureui::combo` makes them, that also tells what it shows.
fn combo(
    ui: &mut egui::Ui,
    label: &str,
    id: impl std::hash::Hash + std::fmt::Debug,
    selected: String,
    items: impl FnOnce(&mut egui::Ui),
) {
    let r = egui::ComboBox::from_id_salt(id)
        .selected_text(selected.clone())
        .show_ui(ui, items);
    r.response.widget_info(|| {
        let mut info = WidgetInfo::labeled(WidgetType::ComboBox, true, label);
        info.current_text_value = Some(selected.clone());
        info
    });
}

/// What is under the header of a kind: its size, length and thread, its sizes, and the buttons.
fn kind_body(
    ui: &mut egui::Ui,
    k: &KindRow,
    c: &mut CatalogueUi,
    busy: bool,
    in_assembly: bool,
    make: &mut Option<(String, bool)>,
) {
    let Some(mut p) = c.picks.get(&k.id).cloned() else {
        return;
    };
    let before = p.clone();
    if k.generator {
        param_form(ui, k, &mut p);
    } else {
        size_form(ui, k, &mut p);
    }
    let key = key_of(k, &p);
    if let Err(why) = &key {
        ui.add(egui::Label::new(RichText::new(why).color(Color32::from_rgb(235, 140, 60))).wrap());
    }
    // the numbers of what is written; while they are read (or a parameter is wrong), those of
    // the kind read last stay, so the form does not jump
    let text = key
        .as_ref()
        .ok()
        .and_then(|key| c.dims.get(key))
        .or_else(|| k.generator.then(|| c.last_dims.get(&k.id)).flatten())
        .cloned()
        .unwrap_or_else(|| "Reading the sizes...".to_owned());
    for line in text.lines() {
        let l = ui.add(egui::Label::new(RichText::new(line).weak()).wrap());
        if k.generator {
            crate::tips::on(l, "catalogue:Results", line, None);
        }
    }
    ui.horizontal_wrapped(|ui| {
        let can = !busy && key.is_ok();
        let why = if busy {
            Some("Wait for the part being made.")
        } else if key.is_err() {
            Some("A parameter is not a number.")
        } else {
            None
        };
        let b = ui.add_enabled(can, egui::Button::new("Make a part"));
        b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, "Make a part"));
        if crate::tips::on(b, "catalogue:Make a part", "Make a part", why).clicked() {
            *make = Some((k.id.clone(), false));
        }
        if in_assembly {
            let b = ui.add_enabled(can, egui::Button::new("Add to the assembly"));
            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, can, "Add to the assembly"));
            if crate::tips::on(b, "catalogue:Add to assembly", "Add to the assembly", why).clicked()
            {
                *make = Some((k.id.clone(), true));
            }
        }
    });
    // where the numbers come from; while a new size is read, the line of the last one stays
    let source = key
        .ok()
        .and_then(|key| c.sources.get(&key))
        .or_else(|| c.last_source.get(&k.id))
        .cloned()
        .unwrap_or_else(|| "Source: reading...".to_owned());
    let l = ui.add(egui::Label::new(RichText::new(source).weak().small()).wrap());
    crate::tips::on(l, "catalogue:Source", "Source", None);
    if p != before {
        c.picks.insert(k.id.clone(), p);
    }
}

/// The form of a kind made from parameters: a box to type each number in, a drop-down for each
/// choice, with its unit beside it.
fn param_form(ui: &mut egui::Ui, k: &KindRow, p: &mut Pick) {
    egui::Grid::new(("catalogue_params", &k.id))
        .num_columns(3)
        .show(ui, |ui| {
            for q in &k.params {
                let label = q.label();
                ui.label(&label);
                let Some(slot) = p.values.iter_mut().find(|(n, _)| *n == q.name) else {
                    ui.end_row();
                    continue;
                };
                let tip = format!("catalogue:param:{}", q.name);
                if q.kind == "choice" {
                    let shown = choice_words(&slot.1);
                    let r = egui::ComboBox::from_id_salt(("catalogue_param", &k.id, &q.name))
                        .selected_text(shown.clone())
                        .show_ui(ui, |ui| {
                            for w in &q.choices {
                                if ui.selectable_label(slot.1 == *w, choice_words(w)).clicked() {
                                    slot.1.clone_from(w);
                                }
                            }
                        });
                    r.response.widget_info(|| {
                        let mut info = WidgetInfo::labeled(WidgetType::ComboBox, true, &label);
                        info.current_text_value = Some(shown.clone());
                        info
                    });
                    crate::tips::on(r.response, &tip, &label, None);
                } else {
                    let r = ui.add(egui::TextEdit::singleline(&mut slot.1).desired_width(90.0));
                    r.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, &label));
                    crate::tips::on(r, &tip, &label, None);
                }
                ui.label(match q.unit.as_str() {
                    "deg" => "degrees",
                    u => u,
                });
                ui.end_row();
            }
        });
}

/// The size, length and thread of a kind made in sizes.
fn size_form(ui: &mut egui::Ui, k: &KindRow, p: &mut Pick) {
    let before = p.clone();
    egui::Grid::new(("catalogue_pick", &k.id))
        .num_columns(2)
        .show(ui, |ui| {
            ui.label("Size");
            combo(
                ui,
                "Size",
                ("catalogue_size", &k.id),
                p.size.clone(),
                |ui| {
                    for (s, _) in &k.sizes {
                        if ui.selectable_label(p.size == *s, s).clicked() {
                            p.size.clone_from(s);
                        }
                    }
                },
            );
            ui.end_row();
            if k.has_length {
                ui.label("Length");
                let shown = p
                    .length
                    .map(|l| format!("{} mm", num(l)))
                    .unwrap_or_default();
                let lengths = k.lengths(&p.size).to_vec();
                combo(ui, "Length", ("catalogue_length", &k.id), shown, |ui| {
                    for l in lengths {
                        let on = p.length.is_some_and(|x| (x - l).abs() < 1e-9);
                        if ui.selectable_label(on, format!("{} mm", num(l))).clicked() {
                            p.length = Some(l);
                        }
                    }
                });
                ui.end_row();
            }
            if k.threaded() {
                ui.label("Thread");
                combo(
                    ui,
                    "Thread",
                    ("catalogue_thread", &k.id),
                    THREADS[p.thread.min(2)].1.to_owned(),
                    |ui| {
                        for (i, (_, label)) in THREADS.iter().enumerate() {
                            if ui.selectable_label(p.thread == i, *label).clicked() {
                                p.thread = i;
                            }
                        }
                    },
                );
                ui.end_row();
            }
        });
    if p.size != before.size {
        // a length the new size is not made in is not kept
        fit(k, p);
    }
}
