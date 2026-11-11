//! Personal-name guard.
//!
//! Decision of 29 Oct 2026: the name of the tester who gave much of the early feedback must not
//! stand anywhere in the published tree: not in the UI, tooltips, comments, tests, JSON keys,
//! documents or file names. Only the maker's name ("Tux of Valhalla") is public.
//!
//! The name is spelled in pieces below so that this file does not contain it. A hit is the name
//! in any case (also as the start of a longer word: the possessive, a file stem) when the letter
//! before it is not alphanumeric; so a stray run of letters inside base64 or a hash is no hit.
//!
//! The internal files (planning log, handover notes, audits, the reader tool of the private
//! feedback folder) leave the public tree and are listed one by one in `internal_files`. Add a
//! file there only when it does not ship.
//!
//! Never loosen this to get green: fix the text instead.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The name, lower case, built from pieces.
fn needle() -> String {
    ["ma", "ia"].concat()
}

/// Files (relative to the workspace root, `/`-separated) that stay internal and may carry the name.
/// (The two that have the name in their own names are built from the pieces, like `needle`.)
fn internal_files() -> Vec<String> {
    let n = needle();
    [
        "ROADMAP-RUST.md".to_owned(),
        "docs/HANDOVER.md".to_owned(),
        "docs/PRIVACY-SCAN.md".to_owned(),
        "docs/RELEASE-REVIEW.md".to_owned(),
        "docs/PRINT-UI-PLAN.md".to_owned(),
        format!("docs/{n}-read.json"),
        format!("tools/{n}-check.sh"),
        "CLAUDE.md".to_owned(),
        "AGENTS.md".to_owned(),
    ]
    .to_vec()
}

/// Internal files by prefix (the reading log and its snapshots).
fn internal_prefix() -> String {
    format!("docs/{}-", needle())
}

/// Folders never looked at when the tracked list is not available (build output, other people's
/// sources; a folder whose name ends in `.old`, the frozen reference, is skipped too).
const SKIPPED_DIRS: [&str; 4] = ["target", ".git", "third_party", "dist"];

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

fn is_internal(shown: &str) -> bool {
    internal_files().iter().any(|f| f == shown) || shown.starts_with(&internal_prefix())
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if !SKIPPED_DIRS.contains(&name.as_str()) && !name.ends_with(".old") {
                walk(&path, out);
            }
        } else {
            out.push(path);
        }
    }
}

/// The files that are published: the tracked ones when `root` is a git work tree, else everything
/// below it except build output.
fn files_of(root: &Path) -> Vec<PathBuf> {
    let listed = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["ls-files", "-z", "--cached"])
        .output()
        .ok()
        .filter(|o| o.status.success() && !o.stdout.is_empty());
    let mut files: Vec<PathBuf> = match listed {
        Some(o) => o
            .stdout
            .split(|b| *b == 0)
            .filter(|n| !n.is_empty())
            .map(|n| root.join(String::from_utf8_lossy(n).as_ref()))
            // a tracked path that was deleted in the work tree is not published either
            .filter(|p| p.exists())
            .collect(),
        None => {
            let mut all = Vec::new();
            walk(root, &mut all);
            all
        }
    };
    files.sort();
    files
}

fn rel(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// The 1-based columns where the name starts a word in `text` (case-insensitive).
fn hits_in(text: &str) -> Vec<usize> {
    let needle = needle();
    let lower = text.to_lowercase();
    let mut hits = Vec::new();
    let mut from = 0;
    while let Some(at) = lower[from..].find(&needle) {
        let start = from + at;
        let before = lower[..start].chars().next_back();
        if !before.is_some_and(char::is_alphanumeric) {
            hits.push(start + 1);
        }
        from = start + needle.len();
    }
    hits
}

/// Every hit under `root`, as `file:line: text` (or `file: (file name)`).
fn violations(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for path in files_of(root) {
        let shown = rel(root, &path);
        if is_internal(&shown) {
            continue;
        }
        if !hits_in(&shown).is_empty() {
            found.push(format!("{shown}: (file name)"));
        }
        // binary files (images, archives) are not text and are not read
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        for (number, line) in text.lines().enumerate() {
            if !hits_in(line).is_empty() {
                let shown_line: String = line.trim().chars().take(100).collect();
                found.push(format!("{shown}:{}: {shown_line}", number + 1));
            }
        }
    }
    found
}

#[test]
fn the_published_tree_carries_no_personal_name() {
    let found = violations(&workspace_root());
    assert!(
        found.is_empty(),
        "{} place(s) carry the name (use neutral wording: \"a tester\", \"user feedback\", \
         \"recommended\"):\n{}",
        found.len(),
        found.join("\n")
    );
}

/// Mutation check: the guard goes red when the name is planted in a document, a source file or a
/// file name, in any case, and not for the internal files or for letters inside other words.
#[test]
fn the_guard_catches_a_planted_name() {
    let name = needle();
    let cap = {
        let mut c = name.chars();
        c.next().unwrap().to_uppercase().collect::<String>() + c.as_str()
    };
    let dir = std::env::temp_dir().join(format!("sf-names-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("docs")).expect("mkdir");
    fs::create_dir_all(dir.join("crates/x")).expect("mkdir");
    fs::create_dir_all(dir.join("tools")).expect("mkdir");
    fs::write(
        dir.join("docs/PRINT.md"),
        format!("# Print\n\nAsked by {cap}.\n"),
    )
    .expect("write");
    fs::write(
        dir.join("crates/x/a.rs"),
        format!("// {cap}'s defaults\nlet k = \"{name}\";\n"),
    )
    .expect("write");
    fs::write(dir.join("crates/x/b.rs"), "// a tester's defaults\n").expect("write");
    fs::write(
        dir.join("crates/x/inside.rs"),
        format!("// base64 AB{name}CD and a hash 0{name}9\n"),
    )
    .expect("write");
    fs::write(dir.join(format!("crates/x/{name}_notes.txt")), "plain\n").expect("write");
    // internal files may carry it
    fs::write(dir.join("ROADMAP-RUST.md"), format!("{cap}\n")).expect("write");
    fs::write(
        dir.join(format!("docs/{name}-read.json")),
        format!("{{\"{name}\":1}}"),
    )
    .expect("write");
    fs::write(
        dir.join(format!("tools/{name}-check.sh")),
        format!("# {cap}\n"),
    )
    .expect("write");
    // a binary file is not read
    fs::write(
        dir.join("crates/x/pic.bin"),
        [0xff, 0xfe, 0x00, b'm', b'a', b'i', b'a'],
    )
    .expect("write");
    let found = violations(&dir);
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(found.len(), 4, "{found:#?}");
    assert!(
        found.iter().any(|f| f.starts_with("docs/PRINT.md:3:")),
        "{found:#?}"
    );
    assert!(
        found.iter().any(|f| f.starts_with("crates/x/a.rs:1:")),
        "{found:#?}"
    );
    assert!(
        found.iter().any(|f| f.starts_with("crates/x/a.rs:2:")),
        "{found:#?}"
    );
    assert!(
        found.iter().any(|f| f.contains("_notes.txt: (file name)")),
        "{found:#?}"
    );
}

/// The word-start rule on its own: possessive and file-stem forms count, letters inside a word do not.
#[test]
fn the_word_start_rule() {
    let n = needle();
    assert_eq!(hits_in(&format!("x {n}'s y")), vec![3]);
    assert_eq!(hits_in(&format!("{n}_read.json")), vec![1]);
    assert_eq!(hits_in(&format!("by {} Z", n.to_uppercase())), vec![4]);
    assert!(hits_in(&format!("AB{n}CD")).is_empty());
    assert!(hits_in("nothing here").is_empty());
}
