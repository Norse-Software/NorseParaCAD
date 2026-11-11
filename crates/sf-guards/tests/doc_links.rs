//! Link guard for the published tree.
//!
//! Every relative link and image in a published Markdown file must point at a file (or folder)
//! that is also published. The files left out by `tools/public-exclude.txt` (planning notes,
//! audits, working notes) are on disk in the working tree, so the check is made against the
//! published file set: the tracked files minus the exclusion list, the way
//! `tools/make-public-tree.sh` builds the copy.
//!
//! Never loosen this to get green: reword the sentence, or publish the file.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

/// Shell-style match where `*` also crosses `/` (as in `make-public-tree.sh`); no other wildcard.
fn glob(pattern: &str, text: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == text;
    }
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if !text.starts_with(first) || text.len() < first.len() + last.len() || !text.ends_with(last) {
        return false;
    }
    let mut at = first.len();
    let end = text.len() - last.len();
    for mid in &parts[1..parts.len() - 1] {
        match text[at..end].find(mid) {
            Some(i) => at += i + mid.len(),
            None => return false,
        }
    }
    true
}

fn excluded(patterns: &[String], path: &str) -> bool {
    patterns.iter().any(|p| {
        // a pattern with a bracket in the middle of a name is a character class in the shell;
        // here a bracketed single letter stands for that letter
        let p = unbracket(p);
        if let Some(dir) = p.strip_suffix('/') {
            path == dir
                || path.starts_with(&format!("{dir}/"))
                || (dir.contains('*') && glob(&format!("{dir}/*"), path))
        } else {
            glob(&p, path)
        }
    })
}

/// `ma[i]a` is written so that the file does not hold the name; it matches the name.
fn unbracket(p: &str) -> String {
    let mut out = String::new();
    let mut chars = p.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '[' {
            let inner: String = chars.by_ref().take_while(|&d| d != ']').collect();
            out.push_str(&inner);
        } else {
            out.push(c);
        }
    }
    out
}

/// In the published copy the exclusion list itself is left out: there every tracked file is
/// published.
fn published_files(root: &Path) -> BTreeSet<String> {
    let list = fs::read_to_string(root.join("tools/public-exclude.txt")).unwrap_or_default();
    let patterns: Vec<String> = list
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_owned)
        .collect();
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["ls-files", "-z", "--cached"])
        .output()
        .expect("git ls-files");
    assert!(out.status.success(), "git ls-files failed");
    out.stdout
        .split(|b| *b == 0)
        .filter(|n| !n.is_empty())
        .map(|n| String::from_utf8_lossy(n).into_owned())
        .filter(|n| root.join(n).exists() && !excluded(&patterns, n))
        .collect()
}

/// The link targets of a Markdown text: `[text](target)` and `![alt](target)`, and the `src` and
/// `href` of raw HTML; text inside code fences and inline code is skipped. Returns (line, target).
fn targets(text: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let mut fenced = false;
    for (n, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        // blank out inline code
        let mut plain = String::new();
        let mut in_code = false;
        for c in line.chars() {
            if c == '`' {
                in_code = !in_code;
                plain.push(' ');
            } else if in_code {
                plain.push(' ');
            } else {
                plain.push(c);
            }
        }
        let b = plain.as_bytes();
        let mut i = 0;
        while i + 1 < b.len() {
            if b[i] == b']'
                && b[i + 1] == b'('
                && let Some(close) = plain[i + 2..].find(')')
            {
                let inner = &plain[i + 2..i + 2 + close];
                let target = inner.split_whitespace().next().unwrap_or("");
                found.push((n + 1, target.trim_matches(['<', '>']).to_owned()));
                i += 2 + close;
                continue;
            }
            i += 1;
        }
        for attr in ["src=\"", "href=\""] {
            let mut rest = plain.as_str();
            while let Some(at) = rest.find(attr) {
                rest = &rest[at + attr.len()..];
                if let Some(end) = rest.find('"') {
                    found.push((n + 1, rest[..end].to_owned()));
                }
            }
        }
    }
    found
}

fn is_relative(target: &str) -> bool {
    !(target.is_empty()
        || target.starts_with('#')
        || target.starts_with('/')
        || target.starts_with("//")
        || target.contains(':')
        || target.starts_with('<'))
}

/// `from` is the file holding the link; the result is the path from the root, or `None` when the
/// link climbs out of the tree.
fn resolve(from: &str, target: &str) -> Option<String> {
    let target = target.split(['#', '?']).next().unwrap_or("");
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    for seg in target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            s => parts.push(s),
        }
    }
    Some(parts.join("/"))
}

fn dangling(root: &Path) -> Vec<String> {
    let files = published_files(root);
    let mut bad = Vec::new();
    for file in files.iter().filter(|f| f.ends_with(".md")) {
        let Ok(bytes) = fs::read(root.join(file)) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        for (line, target) in targets(&text) {
            if !is_relative(&target) {
                continue;
            }
            let plain = target.split(['#', '?']).next().unwrap_or("");
            if plain.is_empty() {
                continue;
            }
            let ok = resolve(file, &target).is_some_and(|p| {
                let p = p.trim_end_matches('/');
                p.is_empty()
                    || files.contains(p)
                    || files.iter().any(|f| f.starts_with(&format!("{p}/")))
            });
            if !ok {
                bad.push(format!("{file}:{line}: {target}"));
            }
        }
    }
    bad
}

#[test]
fn every_relative_link_in_a_published_markdown_file_resolves_inside_the_published_tree() {
    let bad = dangling(&workspace_root());
    assert!(
        bad.is_empty(),
        "dangling relative links in published Markdown files (reword them or publish the target):\n{}",
        bad.join("\n")
    );
}

#[test]
fn the_link_reader_finds_links_and_skips_code() {
    let text = "see [a](docs/A.md#x) and ![p](img/p.png \"t\")\n`[no](code.md)`\n```\n[no](fenced.md)\n```\n<img src=\"i/x.gif\">\n";
    let got: Vec<String> = targets(text).into_iter().map(|(_, t)| t).collect();
    assert_eq!(got, ["docs/A.md#x", "img/p.png", "i/x.gif"]);
    assert_eq!(
        resolve("docs/B.md", "../README.md").as_deref(),
        Some("README.md")
    );
    assert_eq!(resolve("README.md", "../x"), None);
    assert!(is_relative("docs/A.md") && !is_relative("https://x") && !is_relative("#top"));
}

#[test]
fn the_exclusion_matcher_follows_the_script() {
    let patterns: Vec<String> = [
        "docs/gui-spike/",
        "b.rest = *",
        "docs/ma[i]a-read.json",
        "ROADMAP-RUST.md",
    ]
    .map(str::to_owned)
    .to_vec();
    assert!(excluded(&patterns, "docs/gui-spike/a.png"));
    assert!(excluded(&patterns, "ROADMAP-RUST.md"));
    assert!(excluded(&patterns, "b.rest = x"));
    assert!(excluded(&patterns, &["docs/ma", "ia-read.json"].concat()));
    assert!(!excluded(&patterns, "docs/CAM.md"));
}

#[test]
fn the_published_set_leaves_out_the_excluded_files() {
    let files = published_files(&workspace_root());
    assert!(files.contains("README.md"));
    assert!(!files.contains("ROADMAP-RUST.md"));
    assert!(!files.contains("docs/DRAGON.md"));
}
