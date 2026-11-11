//! Publisher guard.
//!
//! Decision of 1 Nov 2026: the program is published by Norse Software. The publisher's old name
//! must not stand in any published file (About, notices, desktop metadata, README, documents,
//! window titles, the MCP server, metadata written into exported files). The internal files that
//! do not ship (planning log, handover notes, audits, the rename audit) may still quote it.
//!
//! The old name is built from pieces below so that this file does not contain it. A hit is the
//! two words in any case with any white space between them.
//!
//! Never loosen this to get green: fix the text instead.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The two words of the old publisher's name, lower case.
fn words() -> [String; 2] {
    [["sla", "cky"].concat(), ["soft", "ware"].concat()]
}

/// Files that stay internal: the plain paths of `tools/public-exclude.txt` (the list
/// `tools/make-public-tree.sh` leaves out of the published copy), and that list itself. In the
/// published copy the list is not there, and nothing is internal.
fn internal(root: &Path) -> Vec<String> {
    let list = fs::read_to_string(root.join("tools/public-exclude.txt")).unwrap_or_default();
    let mut v: Vec<String> = list
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter(|l| !l.contains(['*', '[', ' ']) && !l.ends_with('/'))
        .map(str::to_owned)
        .collect();
    v.push("tools/public-exclude.txt".to_owned());
    v
}

/// Folders not walked when the tracked list is not available (a folder whose name ends in `.old`,
/// the frozen reference, is skipped too).
const SKIPPED_DIRS: [&str; 4] = ["target", ".git", "third_party", "dist"];

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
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

/// The tracked files when `root` is a git work tree, else everything below it except build output.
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

/// Does this text hold the old publisher's name (the two words, any case, any white space)?
fn holds_old_publisher(text: &str) -> bool {
    let [first, second] = words();
    let lower = text.to_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find(&first) {
        let rest = lower[from + at + first.len()..].trim_start();
        let before = lower[..from + at].chars().next_back();
        if rest.starts_with(&second) && !before.is_some_and(char::is_alphanumeric) {
            return true;
        }
        from += at + first.len();
    }
    false
}

fn violations(root: &Path) -> Vec<String> {
    let internal = internal(root);
    let mut found = Vec::new();
    for path in files_of(root) {
        let shown = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        if internal.contains(&shown) {
            continue;
        }
        let Ok(text) = fs::read(&path).map(|b| String::from_utf8_lossy(&b).into_owned()) else {
            continue;
        };
        // a name broken over two lines of a text counts too
        if holds_old_publisher(&text) {
            let line = text
                .lines()
                .position(holds_old_publisher)
                .map_or_else(|| "(over two lines)".to_owned(), |n| (n + 1).to_string());
            found.push(format!("{shown}:{line}"));
        }
    }
    found
}

#[test]
fn the_published_files_name_the_new_publisher_only() {
    // the internal files are really left out of the published copy (in the copy itself the list
    // and the files are not there)
    let root = workspace_root();
    if root.join("tools/public-exclude.txt").is_file() {
        let internal = internal(&root);
        for f in [
            "ROADMAP-RUST.md",
            "docs/HANDOVER.md",
            "docs/RELEASE-REVIEW.md",
        ] {
            assert!(internal.iter().any(|i| i == f), "{f} is not in the list");
        }
    }
    let found = violations(&workspace_root());
    assert!(
        found.is_empty(),
        "the old publisher is named in (write {} instead):\n{}",
        sf_core::PUBLISHER,
        found.join("\n")
    );
    assert_eq!(sf_core::PUBLISHER, "Norse Software");
    assert!(sf_core::MAKER.ends_with("Norse Software"));
}

/// Mutation check: the guard goes red for the old name in a source file, a document, a picture's
/// text and across a line break, in any case; and not for the internal files or the new name.
#[test]
fn the_guard_catches_the_old_publisher() {
    let [a, b] = words();
    let cap = |w: &str| w[..1].to_uppercase() + &w[1..];
    let dir = std::env::temp_dir().join(format!("sf-publisher-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("crates/x")).expect("mkdir");
    fs::create_dir_all(dir.join("docs")).expect("mkdir");
    fs::write(
        dir.join("crates/x/about.rs"),
        format!("ui.label(\"Publisher: {} {}\");\n", cap(&a), cap(&b)),
    )
    .expect("write");
    fs::write(
        dir.join("docs/README.md"),
        format!("By {}\n{}.\n", a.to_uppercase(), b.to_uppercase()),
    )
    .expect("write");
    fs::write(
        dir.join("crates/x/mark.svg"),
        format!(
            "<text>BY {}  {}</text>\n",
            a.to_uppercase(),
            b.to_uppercase()
        ),
    )
    .expect("write");
    fs::write(
        dir.join("crates/x/fine.rs"),
        "// Norse Software; a slackware box\n",
    )
    .expect("write");
    fs::write(dir.join("ROADMAP-RUST.md"), format!("{a} {b}\n")).expect("write");
    fs::create_dir_all(dir.join("tools")).expect("mkdir");
    fs::write(
        dir.join("tools/public-exclude.txt"),
        "# internal\nROADMAP-RUST.md\n",
    )
    .expect("write");
    let found = violations(&dir);
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(
        found,
        vec![
            "crates/x/about.rs:1".to_owned(),
            "crates/x/mark.svg:1".to_owned(),
            "docs/README.md:(over two lines)".to_owned(),
        ]
    );
}
