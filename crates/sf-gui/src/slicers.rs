//! Finding slicers and starting one with a file (the Send to Slicer window, `slicerui.rs`).
//!
//! A slicer is found by what it says it opens: a `.desktop` file of the XDG data folders (and
//! Flatpak's exports) with an STL or 3MF type. It is started as a double click on a file would
//! start it, from its own `Exec` line, or it is a program the person picked. No shell is used,
//! the file is one argument of its own (an absolute path, so it never reads as an option), the
//! program is detached from this one, and what the AppImage put in the environment is taken out.
//!
//! Only the window starts programs: there is no command for it.

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

/// The types by which a program says it opens STL or 3MF files.
const TYPES: [&str; 8] = [
    "model/stl",
    "model/3mf",
    "application/sla",
    "application/vnd.ms-pki.stl",
    "application/vnd.ms-3mfdocument",
    "application/vnd.ms-package.3dmanufacturing-3dmodel+xml",
    "model/x.stl-binary",
    "model/x.stl-ascii",
];

/// A program found by its `.desktop` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slicer {
    /// The desktop file id (`org.example.Slicer.desktop`): what is remembered.
    pub id: String,
    pub name: String,
    /// The words of its `Exec` line, field codes still in them.
    pub exec: Vec<String>,
    /// The desktop file itself.
    pub file: PathBuf,
    /// Its own words say it is for 3D printing (listed first).
    pub for_printing: bool,
}

/// Where to look and what to start with: the process's own, or a test's.
#[derive(Debug, Clone)]
pub struct SlicerEnv {
    /// The XDG data folders, the first one counting most; `applications` is looked in under each.
    pub data_dirs: Vec<PathBuf>,
    /// Where the choice is remembered.
    pub config: PathBuf,
    /// Where the files handed to a slicer are written.
    pub out_dir: PathBuf,
    /// The environment this program runs in.
    pub vars: Vec<(OsString, OsString)>,
}

impl SlicerEnv {
    pub fn from_process() -> SlicerEnv {
        let vars: Vec<(OsString, OsString)> = std::env::vars_os().collect();
        SlicerEnv {
            data_dirs: data_dirs(&vars),
            config: sf_spacemouse::config::config_dir().join("slicer.json"),
            out_dir: cache_dir(&vars).join("norseparacad").join("slicer"),
            vars,
        }
    }
}

fn var<'a>(vars: &'a [(OsString, OsString)], name: &str) -> Option<&'a OsStr> {
    vars.iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_os_str())
        .filter(|v| !v.is_empty())
}

fn home(vars: &[(OsString, OsString)]) -> PathBuf {
    var(vars, "HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

fn cache_dir(vars: &[(OsString, OsString)]) -> PathBuf {
    var(vars, "XDG_CACHE_HOME").map_or_else(|| home(vars).join(".cache"), PathBuf::from)
}

/// The XDG data folders of an environment, and Flatpak's exports when it does not name them.
pub fn data_dirs(vars: &[(OsString, OsString)]) -> Vec<PathBuf> {
    let own =
        var(vars, "XDG_DATA_HOME").map_or_else(|| home(vars).join(".local/share"), PathBuf::from);
    let mut dirs = vec![own.clone(), own.join("flatpak/exports/share")];
    match var(vars, "XDG_DATA_DIRS") {
        Some(v) => dirs.extend(std::env::split_paths(v)),
        None => dirs.extend(["/usr/local/share", "/usr/share"].map(PathBuf::from)),
    }
    dirs.push(PathBuf::from("/var/lib/flatpak/exports/share"));
    let mut seen = HashSet::new();
    dirs.retain(|d| d.is_absolute() && seen.insert(d.clone()));
    dirs
}

/// The string escapes of a desktop file value (`\s`, `\n`, `\t`, `\r`, `\\`).
fn unescape(v: &str) -> String {
    let mut out = String::new();
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(o) => {
                out.push('\\');
                out.push(o);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// The words of an `Exec` value (string escapes already undone): words are separated by spaces;
/// a quoted word may hold spaces, and in it a backslash takes the next character as it is.
pub fn split_exec(exec: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            '\\' if quoted => word.get_or_insert_default().extend(chars.next()),
            c if c.is_whitespace() && !quoted => words.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

/// The arguments to start an `Exec` line with `file`: the file takes the place of `%f`, `%F`,
/// `%u` or `%U` (at the end when the line has none), `%c` is the name, `%k` the desktop file,
/// the other codes are dropped.
pub fn command_line(slicer: &Slicer, file: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = Vec::new();
    let mut given = false;
    for word in &slicer.exec {
        match word.as_str() {
            "%f" | "%F" | "%u" | "%U" => {
                if !given {
                    args.push(file.as_os_str().to_owned());
                }
                given = true;
            }
            "%i" | "%d" | "%D" | "%n" | "%N" | "%v" | "%m" => {}
            "%c" => args.push(slicer.name.clone().into()),
            "%k" => args.push(slicer.file.as_os_str().to_owned()),
            w => {
                // a code inside a longer word (`--file=%f`)
                let mut out = OsString::new();
                let mut chars = w.chars();
                while let Some(c) = chars.next() {
                    if c != '%' {
                        out.push(c.to_string());
                        continue;
                    }
                    match chars.next() {
                        Some('f' | 'F' | 'u' | 'U') => {
                            out.push(file);
                            given = true;
                        }
                        Some('%') => out.push("%"),
                        _ => {}
                    }
                }
                args.push(out);
            }
        }
    }
    if !given {
        args.push(file.as_os_str().to_owned());
    }
    args
}

/// The keys of the `[Desktop Entry]` group.
fn entry_of(text: &str) -> Vec<(&str, &str)> {
    let mut inside = false;
    let mut keys = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == "[Desktop Entry]";
        } else if inside
            && !line.starts_with('#')
            && let Some((k, v)) = line.split_once('=')
        {
            keys.push((k.trim(), v.trim()));
        }
    }
    keys
}

fn found_on_path(name: &str, vars: &[(OsString, OsString)]) -> bool {
    if name.contains('/') {
        return Path::new(name).is_file();
    }
    var(vars, "PATH").is_some_and(|p| std::env::split_paths(p).any(|d| d.join(name).is_file()))
}

/// What a desktop file says, when it is a program that opens STL or 3MF files.
fn read_entry(id: &str, file: &Path, text: &str, vars: &[(OsString, OsString)]) -> Option<Slicer> {
    let keys = entry_of(text);
    let get = |k: &str| keys.iter().find(|(n, _)| *n == k).map(|(_, v)| unescape(v));
    let yes = |k: &str| get(k).is_some_and(|v| v == "true");
    if get("Type").is_some_and(|t| t != "Application") || yes("Hidden") || yes("NoDisplay") {
        return None;
    }
    let types = get("MimeType")?;
    if !types.split(';').any(|t| TYPES.contains(&t.trim())) {
        return None;
    }
    if get("TryExec").is_some_and(|t| !found_on_path(&t, vars)) {
        return None;
    }
    let exec = split_exec(&get("Exec")?);
    // not this program itself, which opens STL and 3MF as well
    let own = |s: &str| s.to_ascii_lowercase().contains("norseparacad");
    if exec.is_empty() || own(id) || own(&exec[0]) {
        return None;
    }
    let name = get("Name")?;
    let words = [
        Some(name.clone()),
        get("GenericName"),
        get("Comment"),
        get("Keywords"),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ")
    .to_ascii_lowercase();
    Some(Slicer {
        id: id.to_owned(),
        name,
        exec,
        file: file.to_path_buf(),
        for_printing: ["slic", "3d print", "3d-print"]
            .iter()
            .any(|w| words.contains(w)),
    })
}

fn desktop_files(dir: &Path, prefix: &str, depth: u32, out: &mut Vec<(String, PathBuf)>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = read.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        let Some(name) = p.file_name().and_then(OsStr::to_str) else {
            continue;
        };
        if p.is_dir() {
            if depth < 3 {
                desktop_files(&p, &format!("{prefix}{name}-"), depth + 1, out);
            }
        } else if name.ends_with(".desktop") {
            out.push((format!("{prefix}{name}"), p));
        }
    }
}

/// The programs that open STL or 3MF files, those made for printing first. A desktop file in an
/// earlier folder stands for the same id in a later one, also when it hides it.
pub fn find(env: &SlicerEnv) -> Vec<Slicer> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for dir in &env.data_dirs {
        let mut files = Vec::new();
        desktop_files(&dir.join("applications"), "", 0, &mut files);
        for (id, path) in files {
            if !seen.insert(id.clone()) {
                continue;
            }
            if let Ok(text) = std::fs::read_to_string(&path)
                && let Some(s) = read_entry(&id, &path, &text, &env.vars)
            {
                out.push(s);
            }
        }
    }
    out.sort_by(|a, b| {
        b.for_printing
            .cmp(&a.for_printing)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

/// Which program was chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    /// A found one, by its desktop file id.
    Found(String),
    /// A program the person picked, by its path.
    Program(PathBuf),
}

impl Choice {
    pub fn load(file: &Path) -> Option<Choice> {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
        match (v["desktop"].as_str(), v["program"].as_str()) {
            (Some(id), _) => Some(Choice::Found(id.to_owned())),
            (None, Some(p)) => Some(Choice::Program(p.into())),
            _ => None,
        }
    }

    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        let v = match self {
            Choice::Found(id) => json!({"desktop": id}),
            Choice::Program(p) => json!({"program": p.to_string_lossy()}),
        };
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(file, v.to_string())
    }
}

/// What the AppImage runtime, its AppRun and this program's own restarts put in the environment.
const OWN_VARS: [&str; 8] = [
    "APPIMAGE",
    "APPDIR",
    "ARGV0",
    "OWD",
    "APPIMAGE_EXTRACT_AND_RUN",
    "APPIMAGE_UUID",
    "SF_LAVAPIPE_ICD",
    "SF_SOFTWARE",
];

/// The environment another program is started with: without the variables above, without the
/// software driver this program chose for itself, and without any part of a path list (such as
/// `LD_LIBRARY_PATH`) that lies inside the AppImage.
pub fn clean_env(vars: &[(OsString, OsString)]) -> Vec<(OsString, OsString)> {
    let appdir = var(vars, "APPDIR").map(PathBuf::from);
    let software = var(vars, "SF_SOFTWARE").is_some();
    let mut out = Vec::new();
    for (k, v) in vars {
        if OWN_VARS.iter().any(|o| k == o) || (software && k == "VK_ICD_FILENAMES") {
            continue;
        }
        let Some(appdir) = &appdir else {
            out.push((k.clone(), v.clone()));
            continue;
        };
        let parts: Vec<PathBuf> = std::env::split_paths(v).collect();
        if !parts.iter().any(|p| p.starts_with(appdir)) {
            out.push((k.clone(), v.clone()));
            continue;
        }
        let kept = parts
            .into_iter()
            .filter(|p| !p.starts_with(appdir) && !p.as_os_str().is_empty());
        if let Ok(joined) = std::env::join_paths(kept)
            && !joined.is_empty()
        {
            out.push((k.clone(), joined));
        }
    }
    out
}

/// Start `program` with `args`, detached: its own process group, no input or output of ours, the
/// cleaned environment, in the folder `dir`. It is waited for on a thread so it leaves no
/// zombie, and it lives on when this program quits.
pub fn start(
    program: &OsStr,
    args: &[OsString],
    vars: &[(OsString, OsString)],
    dir: &Path,
) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    let mut c = Command::new(program);
    c.args(args)
        .env_clear()
        .envs(clean_env(vars))
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    let mut child = c
        .spawn()
        .map_err(|e| format!("{} could not be started: {e}", program.to_string_lossy()))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Open `file` in the chosen program.
pub fn open(env: &SlicerEnv, found: &[Slicer], choice: &Choice, file: &Path) -> Result<(), String> {
    let file = std::path::absolute(file).map_err(|e| e.to_string())?;
    let dir = file.parent().unwrap_or(Path::new("/"));
    match choice {
        Choice::Found(id) => {
            let s = found
                .iter()
                .find(|s| &s.id == id)
                .ok_or_else(|| format!("{id} is not installed any more."))?;
            let mut line = command_line(s, &file);
            // the line has at least the program's own word
            let program = line.remove(0);
            start(&program, &line, &env.vars, dir)
        }
        Choice::Program(p) => start(
            p.as_os_str(),
            &[file.clone().into_os_string()],
            &env.vars,
            dir,
        ),
    }
}

/// Is `path` a file that can be started?
pub fn can_run(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.is_absolute()
        && std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}
