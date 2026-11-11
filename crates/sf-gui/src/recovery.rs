//! The recovery folder: where autosave keeps copies of documents with unsaved changes, so that
//! work survives a crash. Only files here; the window's side is `autosave.rs`.
//!
//! The folder is `recovery` in the settings folder. Each running program has a folder of its own
//! in it (`session-<process>-<start time>`) with a file `lock` that it holds an exclusive lock on
//! for as long as it runs. The system lets go of the lock when the process ends in any way (a
//! crash, a kill), so a folder whose lock can be taken belongs to a program that stopped: its
//! copies are offered at the next start. A folder whose lock is held belongs to a program that
//! still runs and is left alone, so two programs never touch each other's copies.
//!
//! A document's copy is two files: the document (`<doc>-g<generation>.sforge`, written to a
//! temporary name, synced and renamed into place by `sf_io::sforge::write`) and a note about it
//! (`<doc>.json`: its name, its file, when, how big), written the same way afterwards. The note
//! names the copy it belongs to, and the older copy is removed only after the new note is in
//! place, so a crash at any moment leaves a note that points at a whole copy. A note whose copy
//! is missing, of the wrong size or cannot be read is skipped with a message.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// The folder in the settings folder.
pub const FOLDER: &str = "recovery";

/// The name of the lock file in a program's folder.
pub const LOCK: &str = "lock";

/// The recovery folder: `recovery` in the settings folder.
pub fn root() -> PathBuf {
    sf_core::names::config_dir().join(FOLDER)
}

/// What is known about one document's copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meta {
    /// The document's id in the program that wrote it.
    pub doc: String,
    /// Its name as the tab showed it.
    pub title: String,
    /// `part`, `assembly`, `drawing` or `cam`.
    pub kind: String,
    /// The file it belonged to, if it had one.
    pub original: Option<String>,
    /// The copy's file name, in the same folder.
    pub file: String,
    /// The copy's size in bytes.
    pub size: u64,
    /// When it was written, in milliseconds since 1970.
    pub saved_ms: u64,
    /// The document's generation the copy was taken at.
    pub generation: u64,
    /// The program version that wrote it.
    pub version: String,
}

impl Meta {
    pub fn to_json(&self) -> Value {
        json!({
            "doc": self.doc, "title": self.title, "kind": self.kind, "original": self.original,
            "file": self.file, "size": self.size, "saved_ms": self.saved_ms,
            "generation": self.generation, "version": self.version,
        })
    }

    pub fn from_json(v: &Value) -> Option<Meta> {
        let text = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
        let file = text("file")?;
        // the copy is in the same folder: a note that points elsewhere is not followed
        if file.contains('/') || file.contains('\\') || file.starts_with('.') {
            return None;
        }
        Some(Meta {
            doc: text("doc")?,
            title: text("title")?,
            kind: text("kind").unwrap_or_default(),
            original: text("original"),
            file,
            size: v.get("size")?.as_u64()?,
            saved_ms: v.get("saved_ms").and_then(Value::as_u64).unwrap_or(0),
            generation: v.get("generation").and_then(Value::as_u64).unwrap_or(0),
            version: text("version").unwrap_or_default(),
        })
    }
}

/// Milliseconds since 1970, now.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The copy's file name for a document at a generation.
pub fn copy_name(doc: &str, generation: u64) -> String {
    format!("{doc}-g{generation}.sforge")
}

/// The note's file name for a document.
pub fn note_name(doc: &str) -> String {
    format!("{doc}.json")
}

/// Make sure what was renamed in `dir` is on the disk (the rename itself is in the folder).
fn sync_dir(dir: &Path) {
    if let Ok(d) = File::open(dir) {
        let _ = d.sync_all();
    }
}

/// Write `bytes` to `path` the safe way: a temporary file beside it, synced, then renamed over.
pub fn write_atomically(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let result = (|| {
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Put the note of a copy that is written already in place, then remove the document's older
/// copies. `dir` is the program's own folder.
pub fn commit(dir: &Path, meta: &Meta) -> std::io::Result<()> {
    let text = serde_json::to_vec_pretty(&meta.to_json()).map_err(std::io::Error::other)?;
    write_atomically(&dir.join(note_name(&meta.doc)), &text)?;
    sync_dir(dir);
    for old in copies_of(dir, &meta.doc) {
        if old.file_name().is_some_and(|n| n != meta.file.as_str()) {
            let _ = std::fs::remove_file(old);
        }
    }
    Ok(())
}

/// The copies of a document in a folder (finished or not).
fn copies_of(dir: &Path, doc: &str) -> Vec<PathBuf> {
    let prefix = format!("{doc}-g");
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(&prefix) && n.contains(".sforge"))
        })
        .collect()
}

/// Remove a document's copy and note (the note first, so no note points at a missing copy).
pub fn forget(dir: &Path, doc: &str) {
    let _ = std::fs::remove_file(dir.join(note_name(doc)));
    for c in copies_of(dir, doc) {
        let _ = std::fs::remove_file(c);
    }
}

/// The folder of the running program, with its lock held.
#[derive(Debug)]
pub struct Store {
    dir: PathBuf,
    _lock: File,
}

impl Store {
    /// Make this program's folder in `root` and take its lock.
    pub fn create(root: &Path) -> std::io::Result<Store> {
        let dir = root.join(format!("session-{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir_all(&dir)?;
        let mut lock = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(dir.join(LOCK))?;
        lock.try_lock().map_err(std::io::Error::other)?;
        let _ = writeln!(
            lock,
            "{} {} {}",
            std::process::id(),
            now_ms(),
            sf_core::VERSION
        );
        Ok(Store { dir, _lock: lock })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The program ends normally: its copies are not needed any more.
    pub fn close(self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A copy of a stopped program that can be recovered.
#[derive(Clone, Debug)]
pub struct Found {
    pub meta: Meta,
    /// The copy itself.
    pub copy: PathBuf,
    /// The stopped program's folder.
    pub session: PathBuf,
}

impl Found {
    /// Remove the copy and its note; the stopped program's folder goes when nothing is left in it.
    pub fn remove(&self) {
        forget(&self.session, &self.meta.doc);
        remove_if_done(&self.session);
    }
}

/// Something in a stopped program's folder that cannot be recovered, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub name: String,
    pub why: String,
}

/// The lock of a stopped program's folder, held while its copies are offered so that a second
/// program starting meanwhile does not offer them too.
#[derive(Debug)]
pub struct Claim {
    pub dir: PathBuf,
    _lock: File,
}

/// What the recovery folder holds from programs that stopped.
#[derive(Debug, Default)]
pub struct Scan {
    pub found: Vec<Found>,
    pub skipped: Vec<Skipped>,
    pub claims: Vec<Claim>,
    /// Folders of programs that are running now (left alone).
    pub running: usize,
}

impl Scan {
    /// Remove every folder that was claimed, with everything in it.
    pub fn discard_all(&mut self) {
        for c in self.claims.drain(..) {
            let _ = std::fs::remove_dir_all(&c.dir);
        }
        self.found.clear();
        self.skipped.clear();
    }
}

/// Remove a stopped program's folder when no note is left in it.
fn remove_if_done(dir: &Path) {
    let notes = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| e.path().extension().is_some_and(|x| x == "json"));
    if !notes {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Look through `root` for the copies of programs that stopped without cleaning up. `own` is
/// this program's folder (not looked at).
pub fn scan(root: &Path, own: Option<&Path>) -> Scan {
    let mut out = Scan::default();
    let Ok(dirs) = std::fs::read_dir(root) else {
        return out;
    };
    let mut dirs: Vec<PathBuf> = dirs.flatten().map(|e| e.path()).collect();
    dirs.sort();
    for dir in dirs {
        if !dir.is_dir() || own == Some(dir.as_path()) {
            continue;
        }
        let Ok(lock) = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(LOCK))
        else {
            continue;
        };
        match lock.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                out.running += 1;
                continue;
            }
            Err(std::fs::TryLockError::Error(_)) => continue,
        }
        let before = out.found.len();
        let skipped_before = out.skipped.len();
        look_in(&dir, &mut out);
        if out.found.len() == before && out.skipped.len() == skipped_before {
            // a program that stopped with nothing unsaved (or before it wrote anything)
            let _ = std::fs::remove_dir_all(&dir);
            continue;
        }
        out.claims.push(Claim { dir, _lock: lock });
    }
    out.found
        .sort_by_key(|f| std::cmp::Reverse(f.meta.saved_ms));
    out
}

/// The notes and copies in one stopped program's folder.
fn look_in(dir: &Path, out: &mut Scan) {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(str::to_owned))
        .collect();
    names.sort();
    let mut docs_found = Vec::new();
    for name in names.iter().filter(|n| n.ends_with(".json")) {
        let path = dir.join(name);
        let meta = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|v| Meta::from_json(&v));
        let Some(meta) = meta else {
            out.skipped.push(Skipped {
                name: name.trim_end_matches(".json").to_owned(),
                why: "its note is damaged, so it is not known what it is".into(),
            });
            continue;
        };
        let copy = dir.join(&meta.file);
        let why = match std::fs::metadata(&copy) {
            Err(_) => Some("the copy is missing".to_owned()),
            Ok(m) if m.len() != meta.size => Some(format!(
                "the copy is incomplete ({} of {} bytes)",
                m.len(),
                meta.size
            )),
            Ok(_) => sf_io::sforge::peek_kind(&copy)
                .err()
                .map(|e| format!("the copy cannot be read ({e})")),
        };
        if let Some(why) = why {
            out.skipped.push(Skipped {
                name: meta.title.clone(),
                why,
            });
            continue;
        }
        docs_found.push(meta.doc.clone());
        out.found.push(Found {
            meta,
            copy,
            session: dir.to_path_buf(),
        });
    }
    // a copy that was being written when the program stopped, with no whole copy of the same
    // document beside it
    for name in names.iter().filter(|n| n.ends_with(".saving")) {
        let doc = name.split("-g").next().unwrap_or(name);
        if !docs_found.iter().any(|d| d == doc) {
            out.skipped.push(Skipped {
                name: doc.to_owned(),
                why: "it was being written when the program stopped; nothing whole was kept".into(),
            });
        }
    }
}

/// A size in words: `812 bytes`, `12.4 kB`, `3.1 MB`.
pub fn size_text(bytes: u64) -> String {
    if bytes < 1000 {
        format!("{bytes} bytes")
    } else if bytes < 1_000_000 {
        format!("{:.1} kB", bytes as f64 / 1000.0)
    } else {
        format!("{:.1} MB", bytes as f64 / 1_000_000.0)
    }
}

/// How long ago, in words: `just now` (under 10 s), `42 s ago`, `4 min ago`, `2 h ago`, and
/// from a day on the date (`2026-10-31`, UTC).
pub fn age_text(saved_ms: u64, now_ms: u64) -> String {
    let s = now_ms.saturating_sub(saved_ms) / 1000;
    match s {
        0..10 => "just now".into(),
        10..60 => format!("{s} s ago"),
        60..3600 => format!("{} min ago", s / 60),
        3600..86_400 => format!("{} h ago", s / 3600),
        _ => date_text(saved_ms / 1000),
    }
}

/// `YYYY-MM-DD` (UTC) for seconds since 1970.
pub fn date_text(unix_s: u64) -> String {
    // days to civil date (proleptic Gregorian)
    let z = (unix_s / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}
