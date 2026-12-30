//! Projects: a working folder with shared libraries and catalogues.
//!
//! A project is one small JSON file (`<name>.npcproject`) in the project's folder. It names the
//! folders of shared parts (libraries) and of catalogues, the material new parts start with and
//! the folders of templates, each as a path from the folder the file lies in (or an absolute
//! one). Opening a document that lies inside a project folder picks the project up; the
//! projects opened last are kept in `recent-projects.json` in the settings folder.

use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, Output};
use sf_core::session::Session;

use crate::paths::normalise;

const MODULE: &str = "project";

/// The extension of a project file.
pub const EXTENSION: &str = "npcproject";

/// The format name written in the file.
pub const FORMAT: &str = "npcproject";

/// How many levels above a document are searched for a project file.
pub const SEARCH_LEVELS: usize = 8;

/// How many recent projects are kept.
pub const RECENT_MAX: usize = 10;

/// The content of a project file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectFile {
    #[serde(default = "format_name")]
    pub format: String,
    #[serde(default = "one")]
    pub version: u32,
    pub name: String,
    /// Folders of shared parts, from the project folder.
    #[serde(default)]
    pub libraries: Vec<String>,
    /// Folders of catalogues, from the project folder.
    #[serde(default)]
    pub catalogues: Vec<String>,
    /// The material new parts start with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_material: Option<String>,
    /// Folders of templates, from the project folder.
    #[serde(default)]
    pub templates: Vec<String>,
}

fn format_name() -> String {
    FORMAT.to_owned()
}

fn one() -> u32 {
    1
}

impl ProjectFile {
    /// A project with a name and nothing else.
    pub fn new(name: &str) -> Self {
        Self {
            format: format_name(),
            version: 1,
            name: name.to_owned(),
            libraries: Vec::new(),
            catalogues: Vec::new(),
            default_material: None,
            templates: Vec::new(),
        }
    }

    /// Read a project file.
    pub fn read(path: &Path) -> Result<Self, CommandError> {
        let text = std::fs::read_to_string(path).map_err(|e| {
            CommandError::new(
                "file_error",
                format!("{} cannot be read: {e}.", path.display()),
            )
        })?;
        let p: Self = serde_json::from_str(&text).map_err(|e| {
            CommandError::new(
                "unreadable_file",
                format!("{} is not a project file: {e}.", path.display()),
            )
        })?;
        if p.format != FORMAT {
            return Err(CommandError::new(
                "unreadable_file",
                format!("{} is not a project file.", path.display()),
            ));
        }
        if p.version > 1 {
            return Err(CommandError::new(
                "newer_file",
                format!(
                    "{} was made by a newer version of the program.",
                    path.display()
                ),
            ));
        }
        Ok(p)
    }

    /// Write the file (through a temporary file, so a failed write leaves the old one).
    pub fn write(&self, path: &Path) -> Result<(), CommandError> {
        let text = serde_json::to_string_pretty(self).map_err(|e| {
            CommandError::new("file_error", format!("The project cannot be written: {e}."))
        })?;
        let tmp = path.with_extension("npcproject.tmp");
        std::fs::write(&tmp, text + "\n")
            .and_then(|()| std::fs::rename(&tmp, path))
            .map_err(|e| {
                CommandError::new(
                    "file_error",
                    format!("{} cannot be written: {e}.", path.display()),
                )
            })
    }

    /// A folder named in the file, as a path.
    pub fn folder(base: &Path, entry: &str) -> PathBuf {
        normalise(&base.join(entry))
    }
}

/// The project file that governs `path` (a file or a folder): the first one found in its folder,
/// then in the folders above, up to [`SEARCH_LEVELS`] levels. When a folder has several, the one
/// first in alphabetical order.
pub fn find_for(path: &Path) -> Option<PathBuf> {
    let start = if path.is_dir() {
        Some(path)
    } else {
        path.parent()
    };
    let mut dir = start.map(Path::to_path_buf);
    for _ in 0..=SEARCH_LEVELS {
        let d = dir?;
        if let Some(f) = project_file_in(&d) {
            return Some(f);
        }
        dir = d.parent().map(Path::to_path_buf);
    }
    None
}

/// The project file in a folder, if there is one.
pub fn project_file_in(folder: &Path) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
        })
        .collect();
    found.sort();
    found.into_iter().next()
}

/// The project that is open in a session.
struct Open {
    file: PathBuf,
    project: ProjectFile,
}

#[derive(Default)]
struct State {
    open: Option<Open>,
    recent_store: Option<PathBuf>,
}

fn base_of(file: &Path) -> PathBuf {
    file.parent().map(Path::to_path_buf).unwrap_or_default()
}

/// Where the recent projects are kept when the session has not been given another place.
pub fn recent_path() -> PathBuf {
    sf_core::names::config_dir().join("recent-projects.json")
}

/// Keep the recent projects of this session in `path` instead of the settings folder (for a
/// front end that has its own place for them, and for tests).
pub fn set_recent_store(s: &mut Session, path: PathBuf) {
    s.ext::<State>().recent_store = Some(path);
}

static DEFAULT_STORE: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Keep the recent projects of every session of this process (that was not given a place of its
/// own) in `path`; `None` goes back to the settings folder. For tests that must not touch a
/// person's own settings.
pub fn set_default_recent_store(path: Option<PathBuf>) {
    if let Ok(mut g) = DEFAULT_STORE.lock() {
        *g = path;
    }
}

fn store_of(s: &mut Session) -> PathBuf {
    s.ext::<State>()
        .recent_store
        .clone()
        .or_else(|| DEFAULT_STORE.lock().ok().and_then(|g| g.clone()))
        .unwrap_or_else(recent_path)
}

/// The recent projects, newest first, as written (absolute paths).
pub fn recent(s: &mut Session) -> Vec<String> {
    std::fs::read_to_string(store_of(s))
        .ok()
        .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
        .unwrap_or_default()
}

fn save_recent(s: &mut Session, list: &[String]) {
    let path = store_of(s);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(list) {
        let _ = std::fs::write(path, text + "\n");
    }
}

fn remember(s: &mut Session, file: &Path) {
    let name = file.display().to_string();
    let mut list = recent(s);
    list.retain(|p| *p != name);
    list.insert(0, name);
    list.truncate(RECENT_MAX);
    save_recent(s, &list);
}

/// The project file of the open project, if one is open.
pub fn current_file(s: &mut Session) -> Option<PathBuf> {
    s.ext::<State>().open.as_ref().map(|o| o.file.clone())
}

fn set_open(s: &mut Session, file: PathBuf, project: ProjectFile) {
    remember(s, &file);
    s.ext::<State>().open = Some(Open { file, project });
}

/// A document was opened from `path`: take up the project that governs it, unless the project
/// that is open already governs it. Returns the project file when one was taken up.
pub fn pick_up(s: &mut Session, path: &Path) -> Option<PathBuf> {
    let found = find_for(path)?;
    if current_file(s).as_deref() == Some(found.as_path()) {
        return None;
    }
    let project = ProjectFile::read(&found).ok()?;
    set_open(s, found.clone(), project);
    Some(found)
}

/// What one folder of a project holds: the folder as written, where it is, whether it is there,
/// and the files of parts (`.sforge`) or catalogues (`.json`) in it, by name.
fn folder_json(base: &Path, entry: &str, ext: &[&str]) -> Value {
    let dir = ProjectFile::folder(base, entry);
    let mut files: Vec<String> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| ext.iter().any(|x| x.eq_ignore_ascii_case(e)))
        })
        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect();
    files.sort();
    json!({
        "folder": entry, "path": dir.display().to_string(),
        "exists": dir.is_dir(), "files": files,
    })
}

fn info_json(o: &Open) -> Value {
    let base = base_of(&o.file);
    let p = &o.project;
    json!({
        "open": true,
        "name": p.name,
        "file": o.file.display().to_string(),
        "folder": base.display().to_string(),
        "libraries": p.libraries.iter().map(|e| folder_json(&base, e, &["sforge"])).collect::<Vec<_>>(),
        "catalogues": p.catalogues.iter().map(|e| folder_json(&base, e, &["json", "sforge"])).collect::<Vec<_>>(),
        "templates": p.templates.iter().map(|e| folder_json(&base, e, &["sforge", "sftemplate"])).collect::<Vec<_>>(),
        "default_material": p.default_material,
    })
}

/// The answer of `project.info`: what is open, or that nothing is.
pub fn info(s: &mut Session) -> Value {
    match s.ext::<State>().open.as_ref() {
        Some(o) => info_json(o),
        None => json!({"open": false}),
    }
}

fn clean_list(list: Vec<String>, what: &str) -> Result<Vec<String>, CommandError> {
    let mut out: Vec<String> = Vec::new();
    for e in list {
        let e = e.trim().to_owned();
        if e.is_empty() {
            return Err(CommandError::new(
                "invalid_input",
                format!("A folder of `{what}` is empty."),
            ));
        }
        if !out.contains(&e) {
            out.push(e);
        }
    }
    Ok(out)
}

fn clean_name(name: &str) -> Result<String, CommandError> {
    let name = name.trim();
    let bad = name.is_empty()
        || name.chars().count() > 80
        || name.starts_with('.')
        || name.chars().any(|c| matches!(c, '/' | '\\' | ':' | '\0'));
    if bad {
        return Err(CommandError::new(
            "invalid_name",
            format!("`{name}` cannot be the name of a project."),
        )
        .with_hint("Use a short name without slashes or colons."));
    }
    Ok(name.to_owned())
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct NewInput {
    /// The folder of the project. It is made when it is not there. Relative to the project
    /// folder of the session, or absolute.
    folder: String,
    /// The name of the project. The project file is `<name>.npcproject`.
    name: String,
    /// Folders of shared parts, from the project folder.
    libraries: Option<Vec<String>>,
    /// Folders of catalogues, from the project folder.
    catalogues: Option<Vec<String>>,
    /// The material new parts start with.
    default_material: Option<String>,
    /// Folders of templates, from the project folder.
    templates: Option<Vec<String>>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OpenInput {
    /// A project file, or a folder with one in it (or in a folder above it).
    path: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Empty {}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetInput {
    /// A new name.
    name: Option<String>,
    /// Replaces the list of library folders.
    libraries: Option<Vec<String>>,
    /// Replaces the list of catalogue folders.
    catalogues: Option<Vec<String>>,
    /// Replaces the list of template folders.
    templates: Option<Vec<String>>,
    /// The material new parts start with. An empty text clears it.
    default_material: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RecentInput {
    /// Forget this project (as it is listed) instead of listing them.
    forget: Option<String>,
}

fn open_file(s: &mut Session, file: &Path) -> Result<Output, CommandError> {
    if !file.is_file() {
        return Err(CommandError::new(
            "file_not_found",
            format!("{} does not exist.", file.display()),
        ));
    }
    let project = ProjectFile::read(file)?;
    set_open(s, file.to_path_buf(), project);
    Ok(Output::new(info(s)))
}

/// Add the commands.
pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "project.new",
        CommandKind::Session,
        "Make a project: a folder with a project file that names the folders of shared parts (libraries), of catalogues and of templates, and the material new parts start with. The project is opened. Nothing in the folders is made or moved; a folder that is named but not there shows as missing.",
        |s: &mut Session, i: NewInput| {
            let name = clean_name(&i.name)?;
            let folder = s.resolve_path(&i.folder, true)?;
            let file = folder.join(format!("{name}.{EXTENSION}"));
            if file.exists() {
                return Err(CommandError::new(
                    "file_exists",
                    format!("{} already exists.", file.display()),
                )
                .with_hint("Open it with project.open, or choose another name or folder."));
            }
            let mut p = ProjectFile::new(&name);
            p.libraries = clean_list(i.libraries.unwrap_or_default(), "libraries")?;
            p.catalogues = clean_list(i.catalogues.unwrap_or_default(), "catalogues")?;
            p.templates = clean_list(i.templates.unwrap_or_default(), "templates")?;
            p.default_material = i
                .default_material
                .map(|m| m.trim().to_owned())
                .filter(|m| !m.is_empty());
            std::fs::create_dir_all(&folder).map_err(|e| {
                CommandError::new(
                    "file_error",
                    format!("{} cannot be made: {e}.", folder.display()),
                )
            })?;
            p.write(&file)?;
            set_open(s, file, p);
            Ok(Output::new(info(s)))
        },
    );
    r.mark_writes_files("project.new");
    r.add(
        MODULE,
        "project.open",
        CommandKind::Session,
        "Open a project from its file, or from a folder that has one (or lies below one). The project that was open is closed. Opening a document inside a project folder does this by itself.",
        |s: &mut Session, i: OpenInput| {
            let path = s.resolve_path(&i.path, false)?;
            let file = if path.is_file() {
                path
            } else {
                find_for(&path).ok_or_else(|| {
                    CommandError::new(
                        "no_project",
                        format!("There is no project file in or above {}.", path.display()),
                    )
                    .with_hint("Make one with project.new.")
                })?
            };
            open_file(s, &file)
        },
    );
    r.add(
        MODULE,
        "project.close",
        CommandKind::Session,
        "Close the project that is open. Its files and the open documents stay as they are.",
        |s: &mut Session, _: Empty| {
            let was = s.ext::<State>().open.take();
            Ok(Output::new(json!({
                "closed": was.is_some(),
                "name": was.map(|o| o.project.name),
            })))
        },
    );
    r.add(
        MODULE,
        "project.info",
        CommandKind::Read,
        "Say which project is open: its name and file, its library, catalogue and template folders (whether each is there and which part or catalogue files it holds) and the default material.",
        |s: &mut Session, _: Empty| Ok(Output::new(info(s))),
    );
    r.add(
        MODULE,
        "project.set",
        CommandKind::Session,
        "Change the open project and write its file: the name, the lists of library, catalogue and template folders (each list replaces the old one) and the default material (an empty text clears it).",
        |s: &mut Session, i: SetInput| {
            let (file, mut p) = match s.ext::<State>().open.as_ref() {
                Some(o) => (o.file.clone(), o.project.clone()),
                None => {
                    return Err(CommandError::new("no_project", "No project is open.")
                        .with_hint("Open one with project.open or make one with project.new."));
                }
            };
            if let Some(n) = i.name {
                p.name = clean_name(&n)?;
            }
            if let Some(l) = i.libraries {
                p.libraries = clean_list(l, "libraries")?;
            }
            if let Some(l) = i.catalogues {
                p.catalogues = clean_list(l, "catalogues")?;
            }
            if let Some(l) = i.templates {
                p.templates = clean_list(l, "templates")?;
            }
            if let Some(m) = i.default_material {
                let m = m.trim().to_owned();
                p.default_material = (!m.is_empty()).then_some(m);
            }
            p.write(&file)?;
            set_open(s, file, p);
            Ok(Output::new(info(s)))
        },
    );
    r.mark_writes_files("project.set");
    r.add(
        MODULE,
        "project.recent",
        CommandKind::Session,
        "List the projects opened last, newest first, each with whether its file is still there. With `forget`, take one off the list.",
        |s: &mut Session, i: RecentInput| {
            if let Some(f) = i.forget {
                let mut list = recent(s);
                list.retain(|p| *p != f);
                save_recent(s, &list);
            }
            let list: Vec<Value> = recent(s)
                .into_iter()
                .map(|p| {
                    let there = Path::new(&p).is_file();
                    let name = ProjectFile::read(Path::new(&p))
                        .map(|f| f.name)
                        .unwrap_or_else(|_| {
                            Path::new(&p)
                                .file_stem()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default()
                        });
                    json!({"file": p, "name": name, "exists": there})
                })
                .collect();
            Ok(Output::new(json!({"recent": list})))
        },
    );
}
