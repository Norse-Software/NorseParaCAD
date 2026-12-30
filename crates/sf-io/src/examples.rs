//! The example documents that come with the program: where they are, and `example.open`, which
//! gives a person or an agent a copy of one. The files beside the program are only ever read.
//!
//! They are looked for beside the program (the AppImage keeps them in
//! `usr/share/norseparacad/examples`, see `tools/pack-examples.sh`) and in the source tree the
//! program was built in. `SF_EXAMPLES_DIR`, when set, is the only place looked in.

use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;
use sf_core::command::{CommandError, CommandKind, CommandRegistry, NoInput, Output};
use sf_core::session::Session;

use crate::commands::io_error;
use crate::sforge;

/// The picture of an example, in its folder.
pub const PICTURE: &str = "preview.png";

/// One example: a folder of the examples folder.
pub struct Example {
    /// The folder, and the name `example.open` takes.
    pub name: &'static str,
    pub title: &'static str,
    /// What it shows, in one line.
    pub line: &'static str,
    /// The document that is opened.
    pub main: &'static str,
    /// The files it refers to, kept beside it.
    pub parts: &'static [&'static str],
}

/// The examples that travel with the program, in the order they are shown.
pub const EXAMPLES: [Example; 5] = [
    Example {
        name: "angle_bracket",
        title: "Angle bracket",
        line: "A sketch, an extrude and two holes",
        main: "Angle Bracket.sforge",
        parts: &[],
    },
    Example {
        name: "flange",
        title: "Flange",
        line: "A bore and a circle of bolt holes",
        main: "Flange.sforge",
        parts: &[],
    },
    Example {
        name: "sheet_box",
        title: "Sheet-metal tray",
        line: "A floor and four bent walls",
        main: "Sheet Box.sforge",
        parts: &[],
    },
    Example {
        name: "hinge",
        title: "Hinge",
        line: "Two parts and a joint that turns",
        main: "Hinge.sforge",
        parts: &["Base.sforge", "Arm.sforge"],
    },
    Example {
        name: "bracket",
        title: "Bracket with rules",
        line: "Proportions kept by a rule",
        main: "Bracket.sforge",
        parts: &[],
    },
];

/// Whether every file of an example is in the examples folder `dir`.
pub fn is_there(dir: &Path, e: &Example) -> bool {
    std::iter::once(&e.main)
        .chain(e.parts)
        .all(|f| dir.join(e.name).join(f).is_file())
}

fn holds_any(dir: &Path) -> bool {
    EXAMPLES.iter().any(|e| is_there(dir, e))
}

/// The examples folder of the program running at `program`.
pub fn dir_beside(program: &Path) -> Option<PathBuf> {
    let bin = program.parent()?;
    let packed = bin.join("../share/norseparacad/examples");
    if holds_any(&packed) {
        return Some(packed);
    }
    // a program built in the source tree (target/release, a test program)
    program
        .ancestors()
        .skip(1)
        .filter(|a| a.join("Cargo.toml").is_file())
        .map(|a| a.join("examples"))
        .find(|d| holds_any(d))
}

/// Where the examples are, or nothing when they are not there.
pub fn dir() -> Option<PathBuf> {
    match std::env::var_os("SF_EXAMPLES_DIR") {
        Some(d) => Some(PathBuf::from(d)).filter(|d| holds_any(d)),
        None => std::env::current_exe().ok().and_then(|p| dir_beside(&p)),
    }
}

fn file_error(path: &Path, e: &std::io::Error) -> CommandError {
    CommandError::new("file_error", format!("{}: {e}", path.display()))
}

/// A new file with these bytes. It never writes through a file or a link that is there, and the
/// new file is writable whatever the permissions of the original are.
fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

/// Copy an example so that its main document is `target`, with the files it refers to beside it.
/// Nothing is written when one of those is there already with other contents.
fn copy_to(from: &Path, e: &Example, target: &Path, overwrite: bool) -> Result<(), CommandError> {
    let folder = target.parent().unwrap_or(Path::new("."));
    let read = |f: &str| {
        let p = from.join(f);
        std::fs::read(&p).map_err(|x| file_error(&p, &x))
    };
    let exists = |p: &Path| {
        CommandError::new("file_exists", format!("{} already exists.", p.display()))
            .with_hint("Choose another folder or name.")
    };
    // (a link counts as there, also one that points nowhere)
    let there = |p: &Path| p.symlink_metadata().is_ok();
    let main = read(e.main)?;
    if there(target) && !overwrite {
        return Err(exists(target));
    }
    let mut missing = Vec::new();
    for part in e.parts {
        let bytes = read(part)?;
        let to = folder.join(part);
        if to == target {
            return Err(CommandError::new(
                "invalid_input",
                format!("`{part}` is the name of one of the parts of this example."),
            ));
        }
        if !there(&to) {
            missing.push((to, bytes));
        } else if std::fs::read(&to).ok().as_ref() != Some(&bytes) {
            return Err(exists(&to));
        }
    }
    let mut made: Vec<PathBuf> = Vec::new();
    let result = (|| {
        for (to, bytes) in &missing {
            write_new(to, bytes).map_err(|x| file_error(to, &x))?;
            made.push(to.clone());
        }
        // the main file replaces what is there (a link itself, not what it points to)
        let temp = folder.join(format!(".example-{}.tmp", std::process::id()));
        let _ = std::fs::remove_file(&temp);
        write_new(&temp, &main)
            .and_then(|()| std::fs::rename(&temp, target))
            .map_err(|x| {
                let _ = std::fs::remove_file(&temp);
                file_error(target, &x)
            })
    })();
    if result.is_err() {
        for p in made {
            let _ = std::fs::remove_file(p);
        }
    }
    result
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OpenInput {
    /// Which example: a `name` from example.list.
    name: String,
    /// Where to write your copy (the main document). Needed for an example of several files,
    /// whose other files are written beside it. Without it a one-file example opens as a new
    /// document that has no file yet. Relative to the project folder.
    path: Option<String>,
    /// Allow replacing a file that is at `path`.
    #[serde(default)]
    overwrite: bool,
}

fn open(s: &mut Session, i: OpenInput) -> Result<Output, CommandError> {
    let Some(dir) = dir() else {
        return Err(CommandError::new(
            "no_examples",
            "The example files are not beside the program.",
        ));
    };
    let names: Vec<&str> = EXAMPLES.iter().map(|e| e.name).collect();
    let Some(e) = EXAMPLES.iter().find(|e| e.name == i.name) else {
        return Err(CommandError::new(
            "unknown_example",
            format!("There is no example `{}`.", i.name),
        )
        .with_hint(format!("The examples: {}.", names.join(", "))));
    };
    if !is_there(&dir, e) {
        return Err(CommandError::new(
            "no_examples",
            format!("The files of `{}` are not beside the program.", e.name),
        ));
    }
    let from = dir.join(e.name);
    let Some(path) = i.path else {
        if !e.parts.is_empty() {
            return Err(CommandError::new(
                "no_path",
                format!("`{}` is made of several files.", e.name),
            )
            .with_hint("Give a `path` for your copy of it; the other files go beside it."));
        }
        let doc = sforge::read(&from.join(e.main), None).map_err(|x| io_error(&x))?;
        let (kind, features) = (doc.kind.as_str(), doc.features().len());
        let id = s.add_document(doc, None);
        // it came from a file: its rules wait for the person to allow them
        s.mark_from_disk(&id);
        return Ok(Output::new(json!({
            "doc": id, "kind": kind, "features": features, "path": null,
        })));
    };
    let target = sforge::with_extension(&s.resolve_path(&path, true)?);
    let folder = target.parent().map(Path::to_path_buf).unwrap_or_default();
    let (Ok(real), Ok(originals)) = (folder.canonicalize(), dir.canonicalize()) else {
        return Err(CommandError::new(
            "file_error",
            format!("There is no folder {}.", folder.display()),
        ));
    };
    if real.starts_with(&originals) {
        return Err(CommandError::new(
            "invalid_input",
            "That is the folder of the examples themselves. Choose another one for your copy.",
        ));
    }
    let open_already = s.ids().iter().any(|id| {
        s.entry(Some(id))
            .is_ok_and(|(_, d)| d.path.as_ref() == Some(&target))
    });
    if open_already {
        return Err(CommandError::new(
            "already_open",
            format!(
                "{} is open. Close it, or choose another name.",
                target.display()
            ),
        ));
    }
    copy_to(&from, e, &target, i.overwrite)?;
    let doc = sforge::read(&target, None).map_err(|x| io_error(&x))?;
    let (kind, features) = (doc.kind.as_str(), doc.features().len());
    let id = s.add_document(doc, Some(target.clone()));
    crate::doccmds::take_baseline(s, &id);
    crate::project::pick_up(s, &target);
    Ok(Output::new(json!({
        "doc": id, "kind": kind, "features": features, "path": target.display().to_string(),
    })))
}

/// Add `example.list` and `example.open`.
pub fn register(r: &mut CommandRegistry) {
    r.add(
        "io",
        "example.list",
        CommandKind::Read,
        "List the example documents that come with the program: name, title, what each shows, and how many files it has. Empty when the files are not beside the program.",
        |_: &mut Session, _: NoInput| {
            let dir = dir();
            let list: Vec<_> = EXAMPLES
                .iter()
                .filter(|e| dir.as_deref().is_some_and(|d| is_there(d, e)))
                .map(|e| {
                    json!({"name": e.name, "title": e.title, "shows": e.line,
                           "files": 1 + e.parts.len(), "needs_path": !e.parts.is_empty()})
                })
                .collect();
            Ok(Output::new(json!({
                "examples": list,
                "folder": dir.map(|d| d.display().to_string()),
            })))
        },
    );
    r.add(
        "io",
        "example.open",
        CommandKind::Session,
        "Open a copy of an example document (names: example.list). The example files are never written to. Without `path` a one-file example opens as a new document with no file yet. With `path` the copy is written there first; an example of several files (the hinge) needs it, and its parts are written beside it. A file that is there already is only replaced at `path`, with overwrite: true.",
        |s: &mut Session, i: OpenInput| open(s, i),
    );
    r.mark_destructive("example.open");
    r.mark_writes_files("example.open");
}
