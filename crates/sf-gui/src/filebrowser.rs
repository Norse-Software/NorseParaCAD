//! The program's own file chooser, drawn in the window (so it looks the same on every desktop, in
//! an AppImage too, and a test can reach it). It asks the person where, never an agent.
//!
//! A column of places at the left, the folder's path above (type a folder and press Enter), the
//! entries as a grid of tiles or as a list with size and date, a filter for the kind of file, the
//! name at the bottom when saving, and Save / Open with Cancel. Saving over a file that is there
//! asks first (the button becomes Replace). New folder makes a folder where the dialog stands.
//! Pictures (PNG, JPEG) get a small preview, read on a thread of its own. Only the tiles or rows
//! in view are drawn, so a folder with many thousands of entries stays quick.
//!
//! Keys: Enter opens the chosen folder or takes the chosen file (or what the name box says),
//! Esc cancels, the arrows move the choice, Home and End go to the first and last entry,
//! Backspace (or Alt+Up) goes to the folder above. In a text box the keys are the box's own.
//!
//! Drawn with the theme's tokens only, so it follows Frost, Navy and Rose, dark and light, in the
//! classic and the floating layout.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::SystemTime;

use eframe::egui::{self, Color32, Key, RichText, WidgetInfo, WidgetType};
use serde_json::{Value, json};

use crate::theme::{self, radius, space};

/// A tile of the grid, the gap between tiles.
const TILE_W: f32 = 96.0;
const TILE_H: f32 = 96.0;
const TILE_GAP: f32 = 6.0;
/// The picture on a tile.
const TILE_ICON: f32 = 48.0;
/// A row of the list.
const ROW_H: f32 = 26.0;
/// The places column.
const PLACES_W: f32 = 150.0;
/// The side of a preview, in pixels, before it is drawn smaller.
const THUMB_PX: u32 = 96;
/// The largest picture file a preview is made of (bigger ones show the file mark).
const THUMB_MAX_BYTES: u64 = 24 * 1024 * 1024;

/// The words of the dialog that tests and screen readers find it by.
pub const NAME_FIELD: &str = "File name";
pub const PATH_FIELD: &str = "Folder path";
pub const NEW_FOLDER: &str = "New folder";
pub const NEW_FOLDER_NAME: &str = "New folder name";
pub const FILTER: &str = "File type";
pub const UP: &str = "Parent folder";
/// The keys of the tips of the dialog's own controls (`tips_data.rs`, `tests/tips.rs`).
pub const TIP_KEYS: [&str; 11] = [
    "files:Parent folder",
    "files:Folder path",
    "files:Grid",
    "files:List",
    "files:Show hidden",
    "files:New folder",
    "files:File type",
    "files:Create folder",
    "files:OK",
    "files:Cancel",
    "files:Cancel folder",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Open,
    Save,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    /// The size in bytes (0 for folders).
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// What the person did with the dialog this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Open,
    Chosen(PathBuf),
    Cancelled,
}

/// How the entries are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Grid,
    List,
}

/// The folder the dialog stood in last and the view it had: kept in `files.json` beside the
/// settings file, so the next run starts there.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Memory {
    pub folder: Option<PathBuf>,
    pub list: bool,
}

/// The name of the file the memory is kept in, beside the settings file.
pub const MEMORY_FILE: &str = "files.json";

impl Memory {
    /// What `file` says; a missing or damaged file means the defaults.
    pub fn load(file: &Path) -> Memory {
        let v: Value = std::fs::read(file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(Value::Null);
        Memory {
            folder: v["folder"]
                .as_str()
                .map(PathBuf::from)
                .filter(|p| p.is_absolute()),
            list: v["view"].as_str() == Some("list"),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "folder": self.folder.as_ref().map(|p| p.display().to_string()),
            "view": if self.list { "list" } else { "grid" },
        })
    }

    /// Write it to `file` (quietly: a folder that cannot be written loses only the memory).
    pub fn save(&self, file: &Path) {
        if let Some(d) = file.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = crate::recovery::write_atomically(file, self.to_json().to_string().as_bytes());
    }
}

/// Lists a folder: folders first, then the files whose extension is in `extensions` (any case;
/// an empty list shows every file), each group by name without regard to case. Hidden entries
/// (a name starting with a dot) only when asked for.
pub fn list_dir(
    dir: &Path,
    extensions: &[String],
    show_hidden: bool,
) -> std::io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for item in std::fs::read_dir(dir)? {
        let Ok(item) = item else { continue };
        let name = item.file_name().to_string_lossy().into_owned();
        if !show_hidden && name.starts_with('.') {
            continue;
        }
        // `metadata` follows links, so a link to a folder is a folder
        let Ok(meta) = std::fs::metadata(item.path()) else {
            continue;
        };
        let is_dir = meta.is_dir();
        if !is_dir && !extensions.is_empty() && !has_extension(&name, extensions) {
            continue;
        }
        entries.push(Entry {
            name,
            is_dir,
            size: if is_dir { 0 } else { meta.len() },
            modified: meta.modified().ok(),
        });
    }
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(entries)
}

fn has_extension(name: &str, extensions: &[String]) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| extensions.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// The full path of what was typed in the name box: an absolute path as it is, `~/...` in the
/// home folder, anything else in `dir`. With `default_ext`, a name without one of `extensions`
/// gets it (saving: "part" becomes "part.sforge", "part.v2" becomes "part.v2.sforge").
pub fn resolve(
    dir: &Path,
    typed: &str,
    default_ext: Option<&str>,
    extensions: &[String],
    home: Option<&Path>,
) -> Option<PathBuf> {
    let typed = typed.trim();
    if typed.is_empty() || typed.ends_with('/') {
        return None;
    }
    let mut path = match (typed.strip_prefix("~/"), home) {
        (Some(rest), Some(h)) => h.join(rest),
        _ if Path::new(typed).is_absolute() => PathBuf::from(typed),
        _ => dir.join(typed),
    };
    if let Some(ext) = default_ext {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !has_extension(&name, extensions) {
            path.set_file_name(format!("{name}.{ext}"));
        }
    }
    Some(path)
}

/// The folder as the path bar shows it: the home folder written `~`.
pub fn shown_path(dir: &Path, home: Option<&Path>) -> String {
    if let Some(home) = home.filter(|h| h.as_os_str().len() > 1)
        && let Ok(rest) = dir.strip_prefix(home)
    {
        return if rest.as_os_str().is_empty() {
            "~".to_owned()
        } else {
            format!("~/{}", rest.display())
        };
    }
    dir.display().to_string()
}

/// The folder typed into the path bar: `~` and `~/...` are the home folder.
pub fn typed_path(text: &str, home: Option<&Path>) -> PathBuf {
    let text = text.trim();
    match (text, home) {
        ("~", Some(h)) => h.to_path_buf(),
        (t, Some(h)) if t.starts_with("~/") => h.join(&t[2..]),
        (t, _) => PathBuf::from(t),
    }
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|h| h.is_absolute())
}

/// The places at the left: home and the usual folders under it that are there, then the whole
/// computer.
pub fn places() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    if let Some(home) = home_dir() {
        out.push(("Home".to_owned(), home.clone()));
        for name in ["Desktop", "Documents", "Downloads", "Pictures"] {
            let p = home.join(name);
            if p.is_dir() {
                out.push((name.to_owned(), p));
            }
        }
    }
    out.push(("Computer".to_owned(), PathBuf::from("/")));
    out
}

/// A size in words: "812 B", "14.2 KB", "3.1 MB".
pub fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut v = bytes as f64 / 1024.0;
    let mut unit = 0;
    while v >= 1024.0 && unit + 1 < UNITS.len() {
        v /= 1024.0;
        unit += 1;
    }
    format!("{v:.1} {}", UNITS[unit])
}

/// A date as the list shows it: "2026-12-07 14:05" (UTC).
pub fn date_text(t: Option<SystemTime>) -> String {
    let Some(secs) = t
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
    else {
        return String::new();
    };
    let days = (secs / 86_400) as i64;
    let (h, m) = ((secs % 86_400) / 3600, (secs % 3600) / 60);
    // the civil date of a day count (H. Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(mo <= 2);
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{m:02}")
}

/// Whether a preview is made of a file: a PNG or JPEG picture.
pub fn previewable(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["png", "jpg", "jpeg"]
            .iter()
            .any(|x| x.eq_ignore_ascii_case(e))
    })
}

/// A picture made small: at most `side` pixels each way, by averaging.
pub fn shrink(w: u32, h: u32, rgba: &[u8], side: u32) -> (u32, u32, Vec<u8>) {
    let scale = (f64::from(side) / f64::from(w.max(h).max(1))).min(1.0);
    let (nw, nh) = (
        ((f64::from(w) * scale).round() as u32).max(1),
        ((f64::from(h) * scale).round() as u32).max(1),
    );
    let mut out = Vec::with_capacity((nw * nh * 4) as usize);
    for y in 0..nh {
        let (y0, y1) = (y * h / nh, ((y + 1) * h / nh).max(y * h / nh + 1).min(h));
        for x in 0..nw {
            let (x0, x1) = (x * w / nw, ((x + 1) * w / nw).max(x * w / nw + 1).min(w));
            let mut sum = [0u64; 4];
            let mut n = 0u64;
            for yy in y0..y1 {
                for xx in x0..x1 {
                    let i = ((yy * w + xx) * 4) as usize;
                    if let Some(p) = rgba.get(i..i + 4) {
                        for k in 0..4 {
                            sum[k] += u64::from(p[k]);
                        }
                        n += 1;
                    }
                }
            }
            for s in sum {
                out.push((s / n.max(1)) as u8);
            }
        }
    }
    (nw, nh, out)
}

type Small = Option<(u32, u32, Vec<u8>)>;

/// The previews of pictures: read and made small on a thread, so a big picture or a slow disk
/// never holds the window up; asked for only for the tiles and rows in view.
struct Thumbs {
    jobs: mpsc::Sender<PathBuf>,
    done: mpsc::Receiver<(PathBuf, Small)>,
    known: HashMap<PathBuf, Option<Option<egui::TextureHandle>>>,
}

impl Thumbs {
    fn new(ctx: &egui::Context) -> Thumbs {
        let (jobs, rx) = mpsc::channel::<PathBuf>();
        let (tx, done) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("file-previews".into())
            .spawn(move || {
                while let Ok(path) = rx.recv() {
                    let small = std::fs::metadata(&path)
                        .ok()
                        .filter(|m| m.len() <= THUMB_MAX_BYTES)
                        .and_then(|_| std::fs::read(&path).ok())
                        .and_then(|b| {
                            sf_bridge::surfaces::decode_png(&b)
                                .or_else(|| sf_bridge::surfaces::decode_jpeg(&b))
                        })
                        .map(|(w, h, rgba)| shrink(w, h, &rgba, THUMB_PX));
                    if tx.send((path, small)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            })
            .ok();
        Thumbs {
            jobs,
            done,
            known: HashMap::new(),
        }
    }

    /// The preview of `path` once it is made; the first call asks for it.
    fn get(&mut self, ctx: &egui::Context, path: &Path) -> Option<egui::TextureHandle> {
        while let Ok((p, small)) = self.done.try_recv() {
            let tex = small.map(|(w, h, rgba)| {
                let image =
                    egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                ctx.load_texture(
                    format!("file-preview:{}", p.display()),
                    image,
                    egui::TextureOptions::LINEAR,
                )
            });
            self.known.insert(p, Some(tex));
        }
        if let Some(v) = self.known.get(path) {
            return v.clone().flatten();
        }
        if self.known.len() > 2000 {
            self.known.clear();
        }
        self.known.insert(path.to_path_buf(), None);
        let _ = self.jobs.send(path.to_path_buf());
        None
    }
}

/// What a tile or a row asked for this frame.
#[derive(Default)]
struct Clicks {
    picked: Option<usize>,
    opened: Option<usize>,
}

/// The dialog.
pub struct FileBrowser {
    mode: Mode,
    title: String,
    /// What the files of the filter are called ("Norse ParaCAD documents").
    filter_name: String,
    extensions: Vec<String>,
    /// The filter is off: every file is listed.
    all_files: bool,
    default_ext: Option<String>,
    dir: PathBuf,
    dir_text: String,
    name: String,
    show_hidden: bool,
    entries: Vec<Entry>,
    error: Option<String>,
    /// Saving over a file that is there: the path, once the person has been asked.
    confirm_overwrite: Option<PathBuf>,
    places: Vec<(String, PathBuf)>,
    thumbs: Option<Thumbs>,
    /// The folder picked with one click (a second click, or Enter, opens it).
    picked_dir: Option<String>,
    view: View,
    /// The entry the keyboard moved to: scrolled into view in the next frame.
    scroll_to: Option<usize>,
    /// Tiles per row in the last frame (the step of Up and Down in the grid).
    columns: usize,
    /// The name of a new folder being typed, while it is.
    new_folder: Option<String>,
    /// The name box is given the cursor when the dialog opens (saving).
    focus_name: bool,
    /// Where the window is first put and how large.
    place: Option<(egui::Pos2, egui::Vec2, egui::Vec2)>,
    /// The id of the window (one per purpose, so each keeps its own place).
    id: egui::Id,
}

impl FileBrowser {
    /// A dialog for `mode`, listing the files with one of `extensions` (`filter_name` says what
    /// they are), starting in `start` (the home folder when it is not a folder), with `name`
    /// in the name box when saving.
    pub fn new(
        mode: Mode,
        title: &str,
        filter_name: &str,
        extensions: &[&str],
        start: Option<PathBuf>,
        name: &str,
        view: View,
    ) -> FileBrowser {
        let default_ext = (mode == Mode::Save)
            .then(|| extensions.first().map(|e| (*e).to_owned()))
            .flatten();
        let mut b = FileBrowser {
            mode,
            title: title.to_owned(),
            filter_name: filter_name.to_owned(),
            extensions: extensions.iter().map(|e| (*e).to_owned()).collect(),
            all_files: false,
            default_ext,
            dir: PathBuf::new(),
            dir_text: String::new(),
            name: if mode == Mode::Save {
                name.to_owned()
            } else {
                String::new()
            },
            show_hidden: false,
            entries: Vec::new(),
            error: None,
            confirm_overwrite: None,
            places: places(),
            thumbs: None,
            picked_dir: None,
            view,
            scroll_to: None,
            columns: 1,
            new_folder: None,
            focus_name: mode == Mode::Save,
            place: None,
            id: egui::Id::new(("file-browser", title.to_owned())),
        };
        let start = start
            .filter(|d| d.is_dir())
            .or_else(home_dir)
            .unwrap_or_else(|| PathBuf::from("/"));
        b.go_to(start);
        b
    }

    /// Put the window at `pos` with `size`, never smaller than `min`.
    pub fn placed(mut self, pos: egui::Pos2, size: egui::Vec2, min: egui::Vec2) -> FileBrowser {
        self.place = Some((pos, size, min));
        self
    }

    /// A title of its own (the same dialog for another purpose).
    pub fn set_title(&mut self, title: &str) {
        self.title = title.to_owned();
        self.id = egui::Id::new(("file-browser", title.to_owned()));
    }

    /// Esc while the dialog is up: a New folder box being typed in closes first. Returns whether
    /// that was it (otherwise Esc closes the dialog).
    pub fn escape(&mut self) -> bool {
        self.new_folder.take().is_some()
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn view(&self) -> View {
        self.view
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The file the person has said may be replaced, if they have.
    pub fn replace_confirmed(&self) -> Option<&Path> {
        self.confirm_overwrite.as_deref()
    }

    /// Changes folder. One that cannot be read leaves the dialog where it was, saying why.
    pub fn go_to(&mut self, dir: PathBuf) {
        let exts: &[String] = if self.all_files {
            &[]
        } else {
            &self.extensions
        };
        match list_dir(&dir, exts, self.show_hidden) {
            Ok(entries) => {
                self.dir = dir.canonicalize().unwrap_or(dir);
                self.dir_text = shown_path(&self.dir, home_dir().as_deref());
                self.entries = entries;
                self.picked_dir = None;
                self.error = None;
                self.confirm_overwrite = None;
                self.scroll_to = None;
            }
            Err(e) => {
                self.error = Some(format!("Cannot open {}: {e}", dir.display()));
                self.dir_text = shown_path(&self.dir, home_dir().as_deref());
            }
        }
    }

    fn reload(&mut self) {
        let dir = self.dir.clone();
        self.go_to(dir);
    }

    fn up(&mut self) {
        if let Some(parent) = self.dir.parent().map(Path::to_path_buf) {
            self.go_to(parent);
        }
    }

    /// The chosen entry: the picked folder, or (no folder picked) the file named in the box.
    fn is_selected(&self, entry: &Entry) -> bool {
        if entry.is_dir {
            self.picked_dir.as_deref() == Some(entry.name.as_str())
        } else {
            self.picked_dir.is_none() && self.name == entry.name
        }
    }

    fn selected_index(&self) -> Option<usize> {
        self.entries.iter().position(|e| self.is_selected(e))
    }

    /// One click on an entry: a folder is picked, a file's name goes into the box.
    fn pick(&mut self, index: usize) {
        let Some(entry) = self.entries.get(index) else {
            return;
        };
        if entry.is_dir {
            self.picked_dir = Some(entry.name.clone());
        } else {
            self.name = entry.name.clone();
            self.picked_dir = None;
            self.confirm_overwrite = None;
        }
        self.error = None;
    }

    /// Make the folder typed in the New folder box, and pick it.
    fn make_folder(&mut self, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() || name == "." || name == ".." || name.contains('/') {
            return Err("Type a name for the folder (no / in it)".into());
        }
        let path = self.dir.join(name);
        if path.exists() {
            return Err(format!("{name} is there already"));
        }
        std::fs::create_dir(&path).map_err(|e| format!("Cannot make {name}: {e}"))?;
        self.reload();
        self.picked_dir = Some(name.to_owned());
        self.scroll_to = self.selected_index();
        Ok(())
    }

    /// The keys, when no text box has them: the arrows, Home, End, Enter, Backspace. Returns
    /// the entry to open.
    fn keys(&mut self, ctx: &egui::Context) -> Option<usize> {
        if ctx.text_edit_focused() {
            return None;
        }
        let n = self.entries.len();
        let step = if self.view == View::Grid {
            self.columns.max(1)
        } else {
            1
        };
        let now = self.selected_index();
        let (mut to, mut open, mut up) = (None, false, false);
        ctx.input_mut(|i| {
            let m = egui::Modifiers::NONE;
            if i.consume_key(egui::Modifiers::ALT, Key::ArrowUp) || i.consume_key(m, Key::Backspace)
            {
                up = true;
            }
            if n == 0 {
                return;
            }
            let at =
                |d: isize| now.map_or(0, |c| (c as isize + d).clamp(0, n as isize - 1) as usize);
            if self.view == View::Grid && i.consume_key(m, Key::ArrowRight) {
                to = Some(at(1));
            }
            if self.view == View::Grid && i.consume_key(m, Key::ArrowLeft) {
                to = Some(at(-1));
            }
            if i.consume_key(m, Key::ArrowDown) {
                to = Some(at(step as isize));
            }
            if i.consume_key(m, Key::ArrowUp) {
                to = Some(at(-(step as isize)));
            }
            if i.consume_key(m, Key::Home) {
                to = Some(0);
            }
            if i.consume_key(m, Key::End) {
                to = Some(n - 1);
            }
            if now.is_some() && i.consume_key(m, Key::Enter) {
                open = true;
            }
        });
        if up {
            self.up();
            return None;
        }
        if let Some(to) = to {
            self.pick(to);
            self.scroll_to = Some(to);
        }
        if open { now } else { None }
    }

    /// What the name box means: a path to give back, or a word in the dialog. `None` while the
    /// person must still say a file may be replaced (or the name was a folder: it is opened).
    fn try_choose(&mut self) -> Option<PathBuf> {
        let home = home_dir();
        // a folder picked, or a name that is a folder, means "go there"
        if let Some(d) = self.picked_dir.take() {
            self.go_to(self.dir.join(d));
            return None;
        }
        if let Some(raw) = resolve(&self.dir, &self.name, None, &[], home.as_deref())
            && raw.is_dir()
        {
            self.name.clear();
            self.go_to(raw);
            return None;
        }
        let exts = if self.all_files && self.mode == Mode::Open {
            Vec::new()
        } else {
            self.extensions.clone()
        };
        let Some(path) = resolve(
            &self.dir,
            &self.name,
            self.default_ext.as_deref(),
            &exts,
            home.as_deref(),
        ) else {
            self.error = Some(match self.mode {
                Mode::Open => "Choose a file, or type its name".into(),
                Mode::Save => "Type a name for the file".into(),
            });
            return None;
        };
        match self.mode {
            Mode::Open => {
                if path.is_file() {
                    Some(path)
                } else {
                    self.error = Some(format!("{} is not a file", path.display()));
                    None
                }
            }
            Mode::Save => {
                if path.parent().is_some_and(|p| !p.is_dir()) {
                    self.error = Some("That folder does not exist".into());
                    return None;
                }
                if path.is_dir() {
                    self.error = Some(format!("{} is a folder", path.display()));
                    return None;
                }
                if path.exists() && self.confirm_overwrite.as_ref() != Some(&path) {
                    self.confirm_overwrite = Some(path);
                    return None;
                }
                Some(path)
            }
        }
    }

    /// Draw the dialog; what the person did with it this frame.
    pub fn show(&mut self, ctx: &egui::Context) -> Outcome {
        let mut outcome = Outcome::Open;
        let mut navigate: Option<PathBuf> = None;
        let mut choose = false;
        let mut clicks = Clicks::default();
        let screen = ctx.content_rect();
        let (pos, size, min) = self.place.unwrap_or((
            screen.center() - egui::vec2(380.0, 260.0),
            egui::vec2(760.0, 520.0),
            egui::vec2(520.0, 380.0),
        ));
        let size = size.min(screen.size());
        let window = egui::Window::new(self.title.clone())
            .resizable(true)
            .default_pos(pos)
            .default_size(size)
            .min_size(min.min(size))
            .max_size(screen.size())
            .constrain(true);
        let title = self.title.clone();
        let head = crate::dialogshell::Head::new(&title).closable();
        let shown = crate::dialogshell::show(ctx, self.id, window, &head, |ui| {
            if let Some(to) = self.toolbar(ui) {
                navigate = Some(to);
            }
            crate::dialogshell::hairline(ui);
            let messages = usize::from(self.confirm_overwrite.is_some())
                + usize::from(self.error.is_some())
                + usize::from(self.new_folder.is_some());
            let below = crate::dialogshell::footer_height(ui)
                + 2.0 * ui.spacing().interact_size.y
                + 3.0 * ui.spacing().item_spacing.y
                + 22.0 * messages as f32;
            let body_h = (ui.available_height() - below).max(120.0);
            let body_w = ui.available_width();
            ui.allocate_ui(egui::vec2(body_w, body_h), |ui| {
                ui.set_min_size(egui::vec2(body_w, body_h));
                ui.horizontal_top(|ui| {
                    if let Some(to) = self.places_column(ui, body_h) {
                        navigate = Some(to);
                    }
                    ui.separator();
                    clicks = match self.view {
                        View::Grid => self.grid(ui, ctx, body_h),
                        View::List => self.list(ui, ctx, body_h),
                    };
                });
            });
            self.new_folder_row(ui);
            let t = theme::tokens_of(ui);
            if let Some(p) = &self.confirm_overwrite {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                ui.colored_label(
                    t.warning,
                    format!("{name} is there already. Press Replace to write over it."),
                );
            }
            if let Some(e) = &self.error {
                ui.colored_label(t.danger, e);
            }
            if self.name_row(ui) {
                choose = true;
            }
            let ok_label = match (self.mode, self.confirm_overwrite.is_some()) {
                (Mode::Open, _) => "Open",
                (Mode::Save, false) => "Save",
                (Mode::Save, true) => "Replace",
            };
            let (ok, cancel) =
                crate::dialogshell::footer(ui, Some(crate::dialogshell::ESC_HINT), |ui| {
                    let ok = crate::dialogshell::primary_button(ui, ok_label, true);
                    let ok = crate::tips::on(ok, TIP_KEYS[8], ok_label, None).clicked();
                    let c = crate::dialogshell::secondary_button(ui, "Cancel", true);
                    let cancel = crate::tips::on(c, TIP_KEYS[9], "Cancel", None).clicked();
                    (ok, cancel)
                });
            if ok {
                choose = true;
            }
            if cancel {
                outcome = Outcome::Cancelled;
            }
        });
        if shown.closed {
            outcome = Outcome::Cancelled;
        }
        if self.new_folder.is_none() && ctx.input(|i| i.key_pressed(Key::Escape)) {
            outcome = Outcome::Cancelled;
        }
        if let Some(i) = self.keys(ctx) {
            clicks.opened = Some(i);
        }
        if let Some(i) = clicks.picked {
            self.pick(i);
        }
        if let Some(i) = clicks.opened
            && let Some(entry) = self.entries.get(i).cloned()
        {
            if entry.is_dir {
                navigate = Some(self.dir.join(&entry.name));
            } else {
                self.name = entry.name;
                self.picked_dir = None;
                choose = true;
            }
        }
        if let Some(dir) = navigate {
            // going somewhere is never also "save now", whatever else read the same key press
            if self.mode == Mode::Save {
                choose = false;
            }
            // a file typed into the path bar is taken as the file (opening), or as the name
            // and its folder (saving)
            if dir.is_file()
                && let (Some(parent), Some(name)) = (dir.parent(), dir.file_name())
            {
                let name = name.to_string_lossy().into_owned();
                self.go_to(parent.to_path_buf());
                self.name = name;
                self.picked_dir = None;
                choose = self.mode == Mode::Open;
            } else {
                self.go_to(dir);
            }
        }
        if choose
            && outcome == Outcome::Open
            && let Some(path) = self.try_choose()
        {
            outcome = Outcome::Chosen(path);
        }
        outcome
    }

    /// Up, the path bar, Grid and List, New folder and Hidden. Returns a folder to go to.
    fn toolbar(&mut self, ui: &mut egui::Ui) -> Option<PathBuf> {
        let mut go = None;
        ui.horizontal(|ui| {
            let up = ui.add(
                egui::Button::new("\u{2191}")
                    .min_size(egui::vec2(theme::size::CONTROL, theme::size::CONTROL)),
            );
            up.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, UP));
            if crate::tips::on(up, TIP_KEYS[0], UP, None).clicked() {
                self.up();
            }
            // the buttons at the right first (right to left), then the path bar takes the room
            // that is left, so the row never grows wider than the window
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut hidden = self.show_hidden;
                let r = crate::theme::paint::checkbox(ui, &mut hidden, "Hidden");
                r.widget_info(|| {
                    WidgetInfo::selected(WidgetType::Checkbox, true, hidden, "Show hidden files")
                });
                crate::tips::on(r, TIP_KEYS[4], "Show hidden files", None);
                if hidden != self.show_hidden {
                    self.show_hidden = hidden;
                    go = Some(self.dir.clone());
                }
                let nf = ui.button(NEW_FOLDER);
                nf.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, NEW_FOLDER));
                if crate::tips::on(nf, TIP_KEYS[5], NEW_FOLDER, None).clicked() {
                    self.new_folder = Some(String::new());
                }
                for (v, label, key) in [
                    (View::List, "List", TIP_KEYS[3]),
                    (View::Grid, "Grid", TIP_KEYS[2]),
                ] {
                    let on = self.view == v;
                    let r = ui.selectable_label(on, label);
                    r.widget_info(|| {
                        WidgetInfo::selected(WidgetType::SelectableLabel, true, on, label)
                    });
                    if crate::tips::on(r, key, label, None).clicked() {
                        self.view = v;
                    }
                }
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.dir_text)
                        .desired_width(ui.available_width().max(60.0)),
                );
                edit.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, PATH_FIELD));
                let edit = crate::tips::on(edit, TIP_KEYS[1], PATH_FIELD, None);
                // (the key is used up here: the name box must not take it as "save now")
                if edit.lost_focus()
                    && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter))
                {
                    go = Some(typed_path(&self.dir_text, home_dir().as_deref()));
                }
            });
        });
        go
    }

    /// The box for the name of a new folder, while one is being made.
    fn new_folder_row(&mut self, ui: &mut egui::Ui) {
        let Some(mut text) = self.new_folder.take() else {
            return;
        };
        let mut keep = true;
        ui.horizontal(|ui| {
            ui.label(NEW_FOLDER);
            let id = egui::Id::new("file-browser-new-folder");
            let e = ui.add(
                egui::TextEdit::singleline(&mut text)
                    .id(id)
                    .desired_width(220.0),
            );
            e.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, NEW_FOLDER_NAME));
            if !e.has_focus() && !e.lost_focus() && text.is_empty() {
                e.request_focus();
            }
            let entered = e.lost_focus()
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
            let b = ui.button("Create");
            b.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Create folder"));
            if crate::tips::on(b, TIP_KEYS[7], "Create folder", None).clicked() || entered {
                match self.make_folder(&text) {
                    Ok(()) => keep = false,
                    Err(why) => self.error = Some(why),
                }
            }
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                keep = false;
            }
            let c = crate::dialogshell::secondary_button(ui, "Cancel", true);
            c.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Cancel new folder"));
            if crate::tips::on(c, TIP_KEYS[10], "Cancel", None).clicked() {
                keep = false;
            }
        });
        if keep {
            self.new_folder = Some(text);
        }
    }

    /// The name box (saving) or the chosen file (opening), and the filter. True when Enter was
    /// pressed in the name box.
    fn name_row(&mut self, ui: &mut egui::Ui) -> bool {
        let mut entered = false;
        ui.horizontal(|ui| {
            let t = theme::tokens_of(ui);
            ui.label(RichText::new("Name").color(t.text_muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // the filter at the right: the kind of file, or every file (opening)
                let exts = self
                    .extensions
                    .iter()
                    .map(|e| format!("*.{e}"))
                    .collect::<Vec<_>>()
                    .join(" ");
                let kind = format!("{} ({exts})", self.filter_name);
                let shown = if self.all_files {
                    "All files".to_owned()
                } else {
                    kind.clone()
                };
                let mut all = self.all_files;
                let r = egui::ComboBox::from_id_salt("file-browser-filter")
                    .selected_text(shown)
                    .truncate()
                    .width(220.0_f32.min(ui.available_width() * 0.4))
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(!all, &kind).clicked() {
                            all = false;
                        }
                        if self.mode == Mode::Open
                            && ui.selectable_label(all, "All files").clicked()
                        {
                            all = true;
                        }
                    });
                r.response
                    .widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, FILTER));
                crate::tips::on(r.response, TIP_KEYS[6], FILTER, None);
                if all != self.all_files {
                    self.all_files = all;
                    self.reload();
                }
                let id = egui::Id::new(("file-browser-name", self.id));
                let e = ui.add(
                    egui::TextEdit::singleline(&mut self.name)
                        .id(id)
                        .desired_width(ui.available_width().max(60.0)),
                );
                e.widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, NAME_FIELD));
                if self.focus_name {
                    self.focus_name = false;
                    e.request_focus();
                    // the name without its extension is selected, so typing replaces it
                    let stem = self
                        .name
                        .rsplit_once('.')
                        .map_or(self.name.as_str(), |(s, _)| s)
                        .chars()
                        .count();
                    crate::sketchdim::select_all(ui.ctx(), id, stem);
                }
                if e.changed() {
                    self.confirm_overwrite = None;
                    self.picked_dir = None;
                    self.error = None;
                }
                entered = e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            });
        });
        entered
    }

    /// The places at the left. Returns a place to go to.
    fn places_column(&mut self, ui: &mut egui::Ui, height: f32) -> Option<PathBuf> {
        let mut go = None;
        ui.allocate_ui_with_layout(
            egui::vec2(PLACES_W, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(PLACES_W);
                let t = theme::tokens_of(ui);
                ui.label(RichText::new("Places").color(t.text_muted).small());
                egui::ScrollArea::vertical()
                    .id_salt("file-browser-places")
                    .max_height(height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (label, path) in &self.places {
                            let chosen = &self.dir == path;
                            let r = crate::theme::paint::selectable_row(ui, chosen, label.as_str());
                            r.widget_info(|| {
                                WidgetInfo::selected(
                                    WidgetType::SelectableLabel,
                                    true,
                                    chosen,
                                    format!("Place {label}"),
                                )
                            });
                            if r.on_hover_text(path.display().to_string()).clicked() {
                                go = Some(path.clone());
                            }
                        }
                    });
            },
        );
        go
    }

    /// The tiles: only the rows in view are drawn.
    fn grid(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, height: f32) -> Clicks {
        let width = ui.available_width();
        let (pitch_x, pitch_y) = (TILE_W + TILE_GAP, TILE_H + TILE_GAP);
        let cols = (((width - 12.0 + TILE_GAP) / pitch_x).floor() as usize).max(1);
        self.columns = cols;
        let rows = self.entries.len().div_ceil(cols);
        let mut area = egui::ScrollArea::vertical()
            .id_salt(("file-browser-grid", &self.dir))
            .max_height(height)
            .auto_shrink([false, false]);
        if let Some(i) = self.scroll_to.take() {
            area = area.vertical_scroll_offset(offset_for(ctx, i / cols, pitch_y, height));
        }
        let mut clicks = Clicks::default();
        let out = area.show_viewport(ui, |ui, viewport| {
            ui.set_width((width - 12.0).max(0.0));
            ui.set_height((rows as f32 * pitch_y - TILE_GAP).max(0.0));
            if self.entries.is_empty() {
                empty_note(ui);
                return;
            }
            let origin = ui.max_rect().min;
            let first = (viewport.min.y / pitch_y).floor().max(0.0) as usize;
            let last = ((viewport.max.y / pitch_y).ceil() as usize + 1).min(rows);
            let thumbs = self.thumbs.get_or_insert_with(|| Thumbs::new(ctx));
            for row in first..last {
                for col in 0..cols {
                    let i = row * cols + col;
                    let Some(entry) = self.entries.get(i) else {
                        break;
                    };
                    let rect = egui::Rect::from_min_size(
                        origin + egui::vec2(col as f32 * pitch_x, row as f32 * pitch_y),
                        egui::vec2(TILE_W, TILE_H),
                    );
                    let selected = if entry.is_dir {
                        self.picked_dir.as_deref() == Some(entry.name.as_str())
                    } else {
                        self.picked_dir.is_none() && self.name == entry.name
                    };
                    let path = self.dir.join(&entry.name);
                    let r = tile(ui, thumbs, entry, &path, rect, selected);
                    if r.clicked() {
                        clicks.picked = Some(i);
                    }
                    if r.double_clicked() {
                        clicks.opened = Some(i);
                    }
                }
            }
        });
        remember_view(ctx, out.state.offset.y, out.inner_rect.height());
        clicks
    }

    /// The rows of the list: name, size, date. Only the rows in view are drawn.
    fn list(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, height: f32) -> Clicks {
        self.columns = 1;
        let pitch = ROW_H;
        let mut area = egui::ScrollArea::vertical()
            .id_salt(("file-browser-list", &self.dir))
            .max_height(height)
            .auto_shrink([false, false]);
        if let Some(i) = self.scroll_to.take() {
            area = area.vertical_scroll_offset(offset_for(ctx, i, pitch, height));
        }
        let mut clicks = Clicks::default();
        let out = area.show_viewport(ui, |ui, viewport| {
            let w = (ui.available_width() - 12.0).max(0.0);
            ui.set_width(w);
            ui.set_height((self.entries.len() as f32 * pitch).max(0.0));
            if self.entries.is_empty() {
                empty_note(ui);
                return;
            }
            let origin = ui.max_rect().min;
            let first = (viewport.min.y / pitch).floor().max(0.0) as usize;
            let last = ((viewport.max.y / pitch).ceil() as usize + 1).min(self.entries.len());
            let thumbs = self.thumbs.get_or_insert_with(|| Thumbs::new(ctx));
            for i in first..last {
                let entry = &self.entries[i];
                let rect = egui::Rect::from_min_size(
                    origin + egui::vec2(0.0, i as f32 * pitch),
                    egui::vec2(w, ROW_H),
                );
                let selected = if entry.is_dir {
                    self.picked_dir.as_deref() == Some(entry.name.as_str())
                } else {
                    self.picked_dir.is_none() && self.name == entry.name
                };
                let path = self.dir.join(&entry.name);
                let r = row(ui, thumbs, entry, &path, rect, selected);
                if r.clicked() {
                    clicks.picked = Some(i);
                }
                if r.double_clicked() {
                    clicks.opened = Some(i);
                }
            }
        });
        remember_view(ctx, out.state.offset.y, out.inner_rect.height());
        clicks
    }
}

/// Where the scroll area must stand so that row `row` (of `pitch`) is in view.
fn offset_for(ctx: &egui::Context, row: usize, pitch: f32, height: f32) -> f32 {
    let (now, seen) = ctx
        .data(|d| d.get_temp::<(f32, f32)>(egui::Id::new("file-browser-view")))
        .unwrap_or((0.0, height));
    let top = row as f32 * pitch;
    if top < now {
        top
    } else if top + pitch > now + seen {
        top + pitch - seen
    } else {
        now
    }
}

fn remember_view(ctx: &egui::Context, offset: f32, seen: f32) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("file-browser-view"), (offset, seen)));
}

fn empty_note(ui: &egui::Ui) {
    let t = theme::tokens_of(ui);
    ui.painter().text(
        ui.max_rect().left_top() + egui::vec2(space::MD, space::XL),
        egui::Align2::LEFT_TOP,
        "Nothing to show here",
        egui::TextStyle::Body.resolve(ui.style()),
        t.text_muted,
    );
}

/// What a screen reader (and a test) says of an entry: "Folder Parts" or "File gear.sforge".
pub fn entry_label(entry: &Entry) -> String {
    if entry.is_dir {
        format!("Folder {}", entry.name)
    } else {
        format!("File {}", entry.name)
    }
}

/// The ground of a tile or row: the selection (raised, the pearl edge and the accent mark) or the
/// hover fill.
fn paint_back(ui: &egui::Ui, rect: egui::Rect, selected: bool, hovered: bool) {
    let t = theme::tokens_of(ui);
    let p = ui.painter();
    if selected {
        p.rect(
            rect,
            radius::MD,
            t.raised,
            egui::Stroke::new(theme::stroke::HAIRLINE, t.pearl),
            egui::StrokeKind::Inside,
        );
        crate::theme::paint::accent_mark(p, rect, &t);
    } else if hovered {
        p.rect_filled(rect, radius::MD, t.hover);
    }
}

/// The picture of an entry in `slot`: a folder, the preview of a picture, or a file mark with
/// the file's extension.
fn paint_icon(ui: &egui::Ui, thumbs: &mut Thumbs, entry: &Entry, path: &Path, slot: egui::Rect) {
    let t = theme::tokens_of(ui);
    let p = ui.painter();
    let s = slot.height().min(slot.width());
    let stroke = egui::Stroke::new(theme::stroke::HAIRLINE.max(s / 32.0), t.text_muted);
    if entry.is_dir {
        // a folder: the tab and the body, in the accent's soft fill with the accent edge
        let body = egui::Rect::from_center_size(slot.center(), egui::vec2(s, s * 0.72));
        let tab = egui::Rect::from_min_size(
            body.left_top() - egui::vec2(0.0, s * 0.12),
            egui::vec2(s * 0.42, s * 0.2),
        );
        let edge = egui::Stroke::new(stroke.width, t.accent);
        p.rect(tab, s * 0.06, t.accent_soft, edge, egui::StrokeKind::Inside);
        p.rect(
            body,
            s * 0.08,
            t.accent_soft,
            edge,
            egui::StrokeKind::Inside,
        );
        return;
    }
    if previewable(path)
        && let Some(tex) = thumbs.get(ui.ctx(), path)
    {
        let [w, h] = tex.size();
        let scale = (slot.width() / w.max(1) as f32).min(slot.height() / h.max(1) as f32);
        let r = egui::Rect::from_center_size(slot.center(), egui::vec2(w as f32, h as f32) * scale);
        egui::Image::from_texture(&tex).paint_at(ui, r);
        p.rect_stroke(
            r,
            0.0,
            egui::Stroke::new(theme::stroke::HAIRLINE, t.pearl),
            egui::StrokeKind::Inside,
        );
        return;
    }
    // a sheet with a folded corner, the extension written on it
    let sheet = egui::Rect::from_center_size(slot.center(), egui::vec2(s * 0.74, s));
    p.rect(sheet, s * 0.06, t.well, stroke, egui::StrokeKind::Inside);
    let fold = s * 0.22;
    p.line_segment(
        [
            sheet.right_top() + egui::vec2(-fold, 0.0),
            sheet.right_top() + egui::vec2(0.0, fold),
        ],
        stroke,
    );
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_uppercase())
        .unwrap_or_default();
    if !ext.is_empty() && s >= 20.0 {
        let font = egui::FontId::proportional((s * 0.2).clamp(7.0, 12.0));
        let galley = p.layout_no_wrap(ext.chars().take(5).collect(), font, t.text);
        p.galley(
            sheet.center() - galley.size() / 2.0 + egui::vec2(0.0, s * 0.12),
            galley,
            Color32::PLACEHOLDER,
        );
    }
}

/// An entry's name cut to `width` with an ellipsis.
fn fitted(
    ui: &egui::Ui,
    name: &str,
    style: egui::TextStyle,
    colour: Color32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(
        name.to_owned(),
        style.resolve(ui.style()),
        colour,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0));
    ui.ctx().fonts_mut(|f| f.layout_job(job))
}

fn tile(
    ui: &egui::Ui,
    thumbs: &mut Thumbs,
    entry: &Entry,
    path: &Path,
    rect: egui::Rect,
    selected: bool,
) -> egui::Response {
    let t = theme::tokens_of(ui);
    let r = ui.interact(
        rect,
        ui.id().with(("file-tile", &entry.name)),
        egui::Sense::click(),
    );
    paint_back(ui, rect, selected, r.hovered());
    let slot = egui::Rect::from_center_size(
        egui::pos2(rect.center().x, rect.top() + space::MD + TILE_ICON / 2.0),
        egui::Vec2::splat(TILE_ICON),
    );
    paint_icon(ui, thumbs, entry, path, slot);
    let colour = if selected { t.text_strong } else { t.text };
    let galley = fitted(
        ui,
        &entry.name,
        egui::TextStyle::Small,
        colour,
        TILE_W - space::MD,
    );
    let elided = galley.elided;
    let at = egui::pos2(
        rect.center().x - galley.size().x / 2.0,
        slot.bottom() + space::MD,
    );
    ui.painter().galley(at, galley, colour);
    entry_info(&r, entry, selected);
    let r = if elided {
        r.on_hover_text(&entry.name)
    } else {
        r
    };
    crate::theme::paint::set_ring_shape(ui.ctx(), r.id, rect, radius::MD);
    r
}

fn row(
    ui: &egui::Ui,
    thumbs: &mut Thumbs,
    entry: &Entry,
    path: &Path,
    rect: egui::Rect,
    selected: bool,
) -> egui::Response {
    let t = theme::tokens_of(ui);
    let r = ui.interact(
        rect,
        ui.id().with(("file-row", &entry.name)),
        egui::Sense::click(),
    );
    paint_back(ui, rect, selected, r.hovered());
    let icon = ROW_H - 6.0;
    let slot = egui::Rect::from_min_size(
        egui::pos2(rect.left() + space::LG, rect.center().y - icon / 2.0),
        egui::Vec2::splat(icon),
    );
    paint_icon(ui, thumbs, entry, path, slot);
    // the size and the date at the right, in columns of their own
    let date_w = 120.0;
    let size_w = 80.0;
    let p = ui.painter();
    let small = egui::TextStyle::Small.resolve(ui.style());
    if rect.width() > 360.0 {
        p.text(
            egui::pos2(rect.right() - space::MD, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            date_text(entry.modified),
            small.clone(),
            t.text_muted,
        );
        if !entry.is_dir {
            p.text(
                egui::pos2(rect.right() - space::MD - date_w, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                size_text(entry.size),
                small,
                t.text_muted,
            );
        }
    }
    let left = slot.right() + space::MD;
    let room = if rect.width() > 360.0 {
        rect.right() - left - date_w - size_w - space::LG
    } else {
        rect.right() - left - space::MD
    };
    let colour = if selected { t.text_strong } else { t.text };
    let galley = fitted(ui, &entry.name, egui::TextStyle::Body, colour, room);
    let elided = galley.elided;
    ui.painter().galley(
        egui::pos2(left, rect.center().y - galley.size().y / 2.0),
        galley,
        colour,
    );
    entry_info(&r, entry, selected);
    let r = if elided {
        r.on_hover_text(&entry.name)
    } else {
        r
    };
    crate::theme::paint::set_ring_shape(ui.ctx(), r.id, rect, radius::MD);
    r
}

fn entry_info(r: &egui::Response, entry: &Entry, selected: bool) {
    let label = entry_label(entry);
    r.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, selected, &label));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sf-fb-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn folders_come_first_and_the_filter_keeps_only_its_kind() {
        let d = scratch("list");
        std::fs::create_dir(d.join("b-folder")).unwrap();
        std::fs::create_dir(d.join(".hidden-folder")).unwrap();
        for f in ["Zeta.sforge", "alpha.SFORGE", "notes.txt", ".hidden.sforge"] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        let exts = vec!["sforge".to_owned()];
        let names: Vec<String> = list_dir(&d, &exts, false)
            .unwrap()
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(names, ["b-folder", "alpha.SFORGE", "Zeta.sforge"]);
        let all = list_dir(&d, &[], true).unwrap();
        assert_eq!(all.len(), 6);
        assert!(all[0].is_dir && all[1].is_dir);
    }

    #[test]
    fn a_name_gets_the_extension_and_paths_are_read_as_typed() {
        let d = Path::new("/work");
        let exts = vec!["sforge".to_owned()];
        let home = Some(Path::new("/home/me"));
        let r = |s: &str| resolve(d, s, Some("sforge"), &exts, home);
        assert_eq!(r("part"), Some(PathBuf::from("/work/part.sforge")));
        assert_eq!(r("part.SFORGE"), Some(PathBuf::from("/work/part.SFORGE")));
        assert_eq!(r("part.v2"), Some(PathBuf::from("/work/part.v2.sforge")));
        assert_eq!(
            r("/elsewhere/a"),
            Some(PathBuf::from("/elsewhere/a.sforge"))
        );
        assert_eq!(r("~/a"), Some(PathBuf::from("/home/me/a.sforge")));
        assert_eq!(r("  "), None);
        assert_eq!(r("sub/"), None);
        assert_eq!(shown_path(Path::new("/home/me/x"), home), "~/x");
        assert_eq!(shown_path(Path::new("/home/me"), home), "~");
        assert_eq!(shown_path(Path::new("/srv"), home), "/srv");
        assert_eq!(typed_path("~/x", home), PathBuf::from("/home/me/x"));
    }

    #[test]
    fn saving_over_a_file_asks_first_and_a_folder_name_opens_it() {
        let d = scratch("save");
        std::fs::write(d.join("there.sforge"), b"x").unwrap();
        std::fs::create_dir(d.join("sub")).unwrap();
        let mut b = FileBrowser::new(
            Mode::Save,
            "Save as",
            "Documents",
            &["sforge"],
            Some(d.clone()),
            "there.sforge",
            View::Grid,
        );
        assert_eq!(b.try_choose(), None, "the first press asks");
        assert!(b.replace_confirmed().is_some());
        assert_eq!(
            b.try_choose(),
            Some(d.join("there.sforge")),
            "Replace writes"
        );
        b.name = "new".into();
        assert_eq!(b.try_choose(), Some(d.join("new.sforge")));
        b.name = "sub".into();
        assert_eq!(b.try_choose(), None);
        assert_eq!(b.dir(), d.join("sub").canonicalize().unwrap());
        b.name = "/no/such/folder/x".into();
        assert_eq!(b.try_choose(), None);
        assert!(b.error().is_some());
    }

    #[test]
    fn a_new_folder_is_made_and_picked() {
        let d = scratch("newfolder");
        let mut b = FileBrowser::new(
            Mode::Save,
            "Save as",
            "Documents",
            &["sforge"],
            Some(d.clone()),
            "x",
            View::List,
        );
        b.make_folder("Parts").unwrap();
        assert!(d.join("Parts").is_dir());
        assert!(b.make_folder("Parts").is_err(), "it is there already");
        assert!(b.make_folder("a/b").is_err());
        assert_eq!(b.picked_dir.as_deref(), Some("Parts"));
        assert_eq!(b.entries()[0].name, "Parts");
    }

    #[test]
    fn opening_takes_only_a_file_that_is_there() {
        let d = scratch("open");
        std::fs::write(d.join("a.sforge"), b"x").unwrap();
        let mut b = FileBrowser::new(
            Mode::Open,
            "Open",
            "Documents",
            &["sforge"],
            Some(d.clone()),
            "ignored",
            View::Grid,
        );
        assert_eq!(b.name, "", "opening starts with an empty box");
        b.pick(0);
        assert_eq!(b.try_choose(), Some(d.join("a.sforge")));
        b.name = "missing.sforge".into();
        assert_eq!(b.try_choose(), None);
    }

    #[test]
    fn sizes_dates_and_small_pictures() {
        assert_eq!(size_text(812), "812 B");
        assert_eq!(size_text(14 * 1024 + 200), "14.2 KB");
        assert_eq!(size_text(3 * 1024 * 1024), "3.0 MB");
        let t = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_796_651_100);
        assert_eq!(date_text(Some(t)), "2026-12-07 13:45");
        assert_eq!(date_text(None), "");
        // a 4x2 picture, half black and half white, made 2x1: one black and one white pixel
        let mut rgba = Vec::new();
        for _y in 0..2 {
            for x in 0..4 {
                let v = if x < 2 { 0 } else { 255 };
                rgba.extend_from_slice(&[v, v, v, 255]);
            }
        }
        let (w, h, small) = shrink(4, 2, &rgba, 2);
        assert_eq!((w, h), (2, 1));
        assert_eq!(small, vec![0, 0, 0, 255, 255, 255, 255, 255]);
    }

    #[test]
    fn the_memory_is_kept_and_a_damaged_file_means_the_defaults() {
        let d = scratch("memory");
        let f = d.join(MEMORY_FILE);
        assert_eq!(Memory::load(&f), Memory::default());
        let m = Memory {
            folder: Some(d.clone()),
            list: true,
        };
        m.save(&f);
        assert_eq!(Memory::load(&f), m);
        std::fs::write(&f, b"{ not json").unwrap();
        assert_eq!(Memory::load(&f), Memory::default());
    }
}
