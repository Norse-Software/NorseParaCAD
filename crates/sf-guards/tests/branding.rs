//! Branding guard (replaces the old test_rm_90_branding).
//!
//! Norse ParaCAD is its own brand, built clean-room (see `docs/BRAND.md`). Two checks:
//!
//! * **Other products.** No other product's name may appear anywhere in the project: not in the
//!   UI, not in docs, comments, identifiers or tests. The only exceptions are the exact credit line
//!   in `sf_core::credits::ORIGIN_CREDIT`, the few files that must name old things as data
//!   ([`ALLOWED_FILES`]), and the internal files that do not ship (`tools/public-exclude.txt`).
//!   Matching is by whole word, so "inventory" is not "inventor". "datum" is also a real geometry
//!   term (datum plane, GD&T datum), so lower-case "datum" and "Datum plane/axis/..." are fine; the
//!   product name "Datum" and "DATUM" are not.
//! * **The program's own former names.** The program, its sibling programs and its publisher had
//!   other names before 1 Nov 2026. None of them may stand anywhere in the published tree: not in a
//!   text file, not in a file name, not in a binary file and not inside the members of an archive
//!   (the example documents are ZIP archives). The published tree is the tracked files minus
//!   `tools/public-exclude.txt`, the way `tools/make-public-tree.sh` builds it; in the published
//!   copy that list is itself left out, so every file is checked. There is no exception: the
//!   `format` identifiers of the file formats (`sf_core::names::DOCUMENT_FORMAT` and the macro and
//!   template identifiers) carry the product's name since 10 Nov 2026, and the old ones are not read.
//!
//! The former names are spelled in pieces in this file, so that it does not contain them.
//!
//! Never loosen this to get green: fix the text instead.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Whole words (lower case) of other products that must not appear in any case.
const FORBIDDEN_WORDS: [&str; 12] = [
    "autodesk",
    "inventor",
    "solidworks",
    "catia",
    "ilogic",
    "dassault",
    "creo",
    "onshape",
    "grabcad",
    "mcmaster",
    "iiteg",
    "freecad",
];

/// Words after a capitalised "Datum" that make it the geometry term.
const GEOMETRY_NOUNS: [&str; 12] = [
    "plane",
    "planes",
    "axis",
    "axes",
    "point",
    "points",
    "feature",
    "features",
    "reference",
    "target",
    "targets",
    "system",
];

/// Files (relative to the workspace root, `/`-separated) that may name other products, and why.
const ALLOWED_FILES: [&str; 5] = [
    "crates/sf-core/src/credits.rs",         // defines the credit line
    "crates/sf-io/src/legacy.rs",            // reads old files: "DATUM" is data
    "crates/sf-kernel/tests/oracle_step.rs", // old messages in the reference say the old name
    "crates/sf-guards/tests/branding.rs",    // names the words to forbid them
    "crates/sf-guards/tests/licence.rs",     // checks the original copyright holder
];

/// Folders that are not part of the product for the check of other products' names: the frozen
/// Python reference's data and the tooling that drives it, screenshots of it, licence texts,
/// build output and other people's source code (`third_party`, not ours). (The former names of
/// the program are looked for in all of them that ship.)
const SKIPPED_DIRS: [&str; 6] = [
    "oracle",
    "reference",
    "LICENSES",
    "target",
    ".git",
    "third_party",
];

const TEXT_EXTENSIONS: [&str; 17] = [
    "rs", "toml", "md", "txt", "json", "ftl", "yml", "yaml", "desktop", "html", "sh", "py", "cpp",
    "h", "svg", "xml", "in",
];

/// Text files without an extension that are checked as well.
const TEXT_NAMES: [&str; 1] = ["Containerfile"];

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

fn rel(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// A folder in the root whose name ends in `.old` is a frozen copy of an older program, kept
/// beside the repository and ignored by git (`.gitignore`): never part of the product.
fn frozen_copy(root: &Path, dir: &Path, name: &str) -> bool {
    dir == root && name.ends_with(".old")
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>, root: &Path, skipped: &[&str]) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            // build output is skipped wherever it is: a spike outside the workspace has its own
            // `target`, with a copy of the kernel's sources in it
            if (dir == root && skipped.contains(&name.as_str()))
                || frozen_copy(root, dir, &name)
                || name == "target"
            {
                continue;
            }
            walk(&path, out, root, skipped);
        } else {
            out.push(path);
        }
    }
}

// ---- the exclusion list of the published tree ----

/// Shell-style match where `*` also crosses `/` (as in `make-public-tree.sh`), `?` is one
/// character and `[...]` one of the characters inside.
fn glob(pattern: &[char], text: &[char]) -> bool {
    match pattern.first() {
        None => text.is_empty(),
        Some('*') => (0..=text.len()).any(|i| glob(&pattern[1..], &text[i..])),
        Some('?') => !text.is_empty() && glob(&pattern[1..], &text[1..]),
        Some('[') => match pattern.iter().position(|&c| c == ']') {
            Some(close) if close > 1 => {
                !text.is_empty()
                    && pattern[1..close].contains(&text[0])
                    && glob(&pattern[close + 1..], &text[1..])
            }
            _ => text.first() == Some(&'[') && glob(&pattern[1..], &text[1..]),
        },
        Some(c) => text.first() == Some(c) && glob(&pattern[1..], &text[1..]),
    }
}

/// The patterns of `tools/public-exclude.txt` under `root`; none when the file is not there (in
/// the published copy, which leaves the list itself out).
fn exclusion_patterns(root: &Path) -> Vec<String> {
    fs::read_to_string(root.join("tools/public-exclude.txt"))
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

/// Is `path` (relative, `/`-separated) left out of the published tree by one of `patterns`?
fn excluded(patterns: &[String], path: &str) -> bool {
    let text: Vec<char> = path.chars().collect();
    patterns.iter().any(|p| {
        if let Some(dir) = p.strip_suffix('/') {
            // a folder: the folder itself and everything in it (the folder's name may be a pattern)
            let mut with_rest: Vec<char> = dir.chars().collect();
            with_rest.extend("/*".chars());
            let only: Vec<char> = dir.chars().collect();
            glob(&only, &text) || glob(&with_rest, &text)
        } else {
            glob(&p.chars().collect::<Vec<_>>(), &text)
        }
    })
}

/// The files that are published: the tracked ones when `root` is a git work tree (else every file
/// below it except build output and frozen copies), minus the exclusion list.
fn published_files(root: &Path) -> Vec<(String, PathBuf)> {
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
            .filter(|p| p.is_file())
            .collect(),
        None => {
            let mut all = Vec::new();
            walk(
                root,
                &mut all,
                root,
                &[".git", "target", "dist", "third_party"],
            );
            all
        }
    };
    files.sort();
    let patterns = exclusion_patterns(root);
    files
        .into_iter()
        .map(|p| (rel(root, &p), p))
        .filter(|(shown, _)| !excluded(&patterns, shown))
        .collect()
}

// ---- other products ----

/// The forbidden names of other products in one line of text, lower case.
fn forbidden_in(line: &str) -> Vec<String> {
    let tokens: Vec<&str> = line
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    let mut found = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        let lower = token.to_lowercase();
        if FORBIDDEN_WORDS.contains(&lower.as_str()) {
            found.push(lower);
        } else if *token == "DATUM" {
            found.push("datum".to_owned());
        } else if *token == "Datum" {
            let next = tokens
                .get(i + 1)
                .map(|t| t.to_lowercase())
                .unwrap_or_default();
            if !GEOMETRY_NOUNS.contains(&next.as_str()) {
                found.push("datum".to_owned());
            }
        }
    }
    found
}

/// Every name of another product found under `root`, as `file:line: word`.
fn violations(root: &Path) -> Vec<String> {
    let credit = sf_core::credits::ORIGIN_CREDIT;
    let patterns = exclusion_patterns(root);
    let mut files = Vec::new();
    walk(root, &mut files, root, &SKIPPED_DIRS);
    files.sort();
    let mut found = Vec::new();
    for path in files {
        let shown = rel(root, &path);
        // internal files do not ship
        if ALLOWED_FILES.contains(&shown.as_str()) || excluded(&patterns, &shown) {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !TEXT_EXTENSIONS.contains(&ext.as_str()) && !TEXT_NAMES.contains(&name) {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        for (number, line) in text.lines().enumerate() {
            for word in forbidden_in(&line.replace(credit, "")) {
                found.push(format!("{shown}:{}: {word}", number + 1));
            }
        }
    }
    found
}

// ---- the program's former names ----

/// The first former name of the program's own line of products, lower case, from pieces.
fn first_stem() -> String {
    ["ru", "ne"].concat()
}

/// The second, lower case, from pieces.
fn second_stem() -> String {
    ["sla", "ck"].concat()
}

/// The words that, after either stem, made a former name (of the program, a sibling program or
/// the publisher's suite).
fn suffixes() -> Vec<String> {
    [
        "fo|rge", "wo|rds", "ate|lier", "te|xt", "dig|its", "p|df", "cha|rts", "scr|ibe", "sh|eet",
        "off|ice", "gra|fix", "hyp|rsc",
    ]
    .iter()
    .map(|s| s.replace('|', ""))
    .collect()
}

/// The `format` identifier the documents carried before 10 Nov 2026, built from the pieces. It is
/// a former name like the others: not allowed anywhere.
fn old_format_id() -> String {
    [first_stem(), "fo".to_owned(), "rge".to_owned()]
        .concat()
        .to_uppercase()
}

/// The former names in a text, lower case: a word that holds a stem joined to one of the
/// suffixes (in any case, also inside a longer word, such as after an escaped `\n` or with a
/// letter added at the end), the second stem with a `y` anywhere in a word, and the first stem and
/// a suffix written as two words (with a space, a hyphen or an underscore between them).
fn former_names_in(text: &str) -> Vec<String> {
    let (first, second) = (first_stem(), second_stem());
    // most text holds neither stem: the quick way out
    let lower = text.to_lowercase();
    if !lower.contains(&first) && !lower.contains(&second) {
        return Vec::new();
    }
    let second_y = format!("{second}y");
    let suffixes = suffixes();
    let tokens: Vec<String> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(str::to_lowercase)
        .collect();
    let mut found = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        if token.contains(&second_y) {
            found.push(token.clone());
            continue;
        }
        let joined = [&first, &second].iter().any(|stem| {
            suffixes
                .iter()
                .any(|s| token.contains(&format!("{stem}{s}")))
        });
        if joined {
            found.push(token.clone());
            continue;
        }
        if *token == first
            && tokens
                .get(i + 1)
                .is_some_and(|next| suffixes.contains(next))
        {
            found.push(format!("{token} {}", tokens[i + 1]));
        }
    }
    found
}

/// The former names in `bytes` (named `shown`), as `shown:line: word`.
fn former_names_in_bytes(shown: &str, bytes: &[u8], found: &mut Vec<String>) {
    let text = String::from_utf8_lossy(bytes);
    if former_names_in(&text).is_empty() {
        return;
    }
    for (number, line) in text.lines().enumerate() {
        for word in former_names_in(line) {
            found.push(format!("{shown}:{}: {word}", number + 1));
        }
    }
}

/// Every former name in the published tree under `root`, in file names, file contents and the
/// names and contents of the members of ZIP archives.
fn former_names(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for (shown, path) in published_files(root) {
        for word in former_names_in(&shown) {
            found.push(format!("{shown}: (file name) {word}"));
        }
        let Ok(bytes) = fs::read(&path) else {
            found.push(format!("{shown}: cannot be read"));
            continue;
        };
        if bytes.starts_with(b"PK\x03\x04") {
            let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(&bytes)) else {
                found.push(format!("{shown}: not a readable archive"));
                continue;
            };
            for i in 0..zip.len() {
                let mut member = zip.by_index(i).expect("archive member");
                let member_name = String::from_utf8_lossy(member.name_raw()).into_owned();
                let inner = format!("{shown}:{member_name}");
                for word in former_names_in(&member_name) {
                    found.push(format!("{inner}: (member name) {word}"));
                }
                let mut data = Vec::new();
                if member.read_to_end(&mut data).is_err() {
                    found.push(format!("{inner}: cannot be unpacked"));
                    continue;
                }
                former_names_in_bytes(&inner, &data, &mut found);
            }
        } else {
            former_names_in_bytes(&shown, &bytes, &mut found);
        }
    }
    found
}

#[test]
fn the_tree_carries_no_name_of_another_product() {
    let found = violations(&workspace_root());
    assert!(
        found.is_empty(),
        "branding violations:\n{}",
        found.join("\n")
    );
}

#[test]
fn the_published_tree_carries_no_former_name_of_the_program() {
    let root = workspace_root();
    let found = former_names(&root);
    assert!(
        found.is_empty(),
        "{} former name(s) in the published tree (say Norse ParaCAD, or a neutral word):\n{}",
        found.len(),
        found.join("\n")
    );
    // the check looked at something: the published tree has the sources
    assert!(published_files(&root).len() > 500);
}

/// The format identifiers written into files carry the product's name, not a former one.
#[test]
fn the_format_identifiers_carry_no_former_name() {
    for id in [
        sf_core::names::DOCUMENT_FORMAT,
        sf_core::names::MACRO_FORMAT,
        sf_core::names::TEMPLATE_FORMAT,
    ] {
        assert!(former_names_in(id).is_empty(), "{id}");
        assert!(id.starts_with("NORSEPARACAD"), "{id}");
    }
    assert_eq!(former_names_in(&old_format_id()).len(), 1);
}

/// Mutation check: the guard must go red when a forbidden word is planted.
#[test]
fn the_guard_catches_a_planted_name() {
    let dir = std::env::temp_dir().join(format!("sf-branding-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("crates/x")).expect("mkdir");
    fs::write(
        dir.join("crates/x/ui.rs"),
        "let title = \"Welcome to Datum\";\n",
    )
    .expect("write");
    fs::write(
        dir.join("crates/x/ok.rs"),
        "let title = \"Welcome to Norse ParaCAD\";\n",
    )
    .expect("write");
    fs::write(dir.join("crates/x/two.rs"), "// supports Inventor files\n").expect("write");
    fs::write(
        dir.join("crates/x/fine.rs"),
        "// inventory, datum plane, Datum plane, a datum\n",
    )
    .expect("write");
    let found = violations(&dir);
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(
        found.iter().any(|f| f.contains("ui.rs:1: datum")),
        "{found:?}"
    );
    assert!(
        found.iter().any(|f| f.contains("two.rs:1: inventor")),
        "{found:?}"
    );
}

/// Mutation check: the exact credit line is allowed, a variation of it is not.
#[test]
fn only_the_exact_credit_line_is_allowed() {
    let dir = std::env::temp_dir().join(format!("sf-credit-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    let credit = sf_core::credits::ORIGIN_CREDIT;
    fs::write(dir.join("a.md"), format!("{credit}\n")).expect("write");
    fs::write(dir.join("b.md"), "Powered by Datum.\n").expect("write");
    let found = violations(&dir);
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(found, vec!["b.md:1: datum".to_owned()]);
}

/// Mutation check: whole words only, and the geometry term is not the product.
#[test]
fn whole_words_and_the_geometry_term() {
    assert!(forbidden_in("inventory of datum planes, Datum plane, Datum axis").is_empty());
    assert_eq!(forbidden_in("made with SolidWorks"), vec!["solidworks"]);
    assert_eq!(forbidden_in("DATUM 1.0"), vec!["datum"]);
    assert_eq!(forbidden_in("Datum is great"), vec!["datum"]);
    assert_eq!(
        forbidden_in("see iLogic, Autodesk"),
        vec!["ilogic", "autodesk"]
    );
}

/// A former name in the way it was written: `Name` with a capital, all capitals, a capital in
/// the middle, and two words.
fn spellings(stem: &str, suffix: &str) -> Vec<String> {
    let cap = |s: &str| {
        let mut c = s.chars();
        c.next().unwrap().to_uppercase().collect::<String>() + c.as_str()
    };
    vec![
        format!("{}{}", cap(stem), cap(suffix)),
        format!("{stem}{suffix}").to_uppercase(),
        format!("{stem}{suffix}"),
        format!("{} {}", cap(stem), cap(suffix)),
        format!("{stem}_{suffix}"),
    ]
}

/// Mutation check: every spelling of every former name is caught, also inside a longer word,
/// and the ordinary words that share a stem are not.
#[test]
fn every_spelling_of_a_former_name_is_caught() {
    for stem in [first_stem(), second_stem()] {
        for suffix in suffixes() {
            for s in spellings(&stem, &suffix) {
                let two_words = s.contains([' ', '_']);
                if two_words && stem == second_stem() {
                    // "slack" and a word after it is ordinary English
                    continue;
                }
                assert_eq!(former_names_in(&format!("about {s}.")).len(), 1, "{s}");
                if !two_words {
                    assert_eq!(former_names_in(&format!("x\\n{s}X")).len(), 1, "{s}");
                }
            }
        }
    }
    let publisher = format!("{}y", second_stem());
    assert_eq!(
        former_names_in(&format!("by {publisher} Software")).len(),
        1
    );
    assert_eq!(
        former_names_in(&format!("\\nS{}\\n", &publisher[1..])).len(),
        1
    );
    // ordinary words
    for fine in [
        "prune the target, a rune, a forge, slack in the joint, Slackware, the text of a rune",
        "runes and slacks; pruned words; a slack text",
    ] {
        assert!(former_names_in(fine).is_empty(), "{fine}");
    }
}

/// Mutation check: the published tree is the tracked files minus the exclusion list; a former
/// name is caught in a text file, a file name, a binary file and inside an archive; the old format
/// identifier is caught everywhere, also where it was once allowed (its definition, a manifest).
#[test]
fn the_former_names_are_caught_in_every_kind_of_published_file() {
    let dir = std::env::temp_dir().join(format!("sf-former-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for d in [
        "crates/x",
        "crates/sf-core/src",
        "docs",
        "tools",
        "keep.old",
    ] {
        fs::create_dir_all(dir.join(d)).expect("mkdir");
    }
    let name = spellings(&first_stem(), &suffixes()[0])[0].clone();
    let id = old_format_id();
    fs::write(dir.join("crates/x/a.rs"), format!("let t = \"{name}\";\n")).expect("write");
    fs::write(dir.join(format!("docs/{name}.md")), "fine\n").expect("write");
    fs::write(
        dir.join("crates/x/b.bin"),
        [&[0u8, 159, 146][..], name.as_bytes()].concat(),
    )
    .expect("write");
    fs::write(
        dir.join("crates/sf-core/src/names.rs"),
        format!("pub const D: &str = \"{id}\";\npub const E: &str = \"E\"; // {name}\n"),
    )
    .expect("write");
    fs::write(
        dir.join("crates/x/c.rs"),
        format!("const F: &str = \"{id}\";\n"),
    )
    .expect("write");
    // an archive: a manifest with the old identifier and the name
    {
        let f = fs::File::create(dir.join("crates/x/doc.sforge")).expect("create");
        let mut z = zip::ZipWriter::new(f);
        let o = zip::write::SimpleFileOptions::default();
        z.start_file("manifest.json", o).expect("member");
        std::io::Write::write_all(
            &mut z,
            format!("{{\n \"format\": \"{id}\",\n \"application\": \"{name} 1.0\"\n}}\n")
                .as_bytes(),
        )
        .expect("write");
        z.start_file("model/document.json", o).expect("member");
        std::io::Write::write_all(&mut z, format!("{{\"f\": \"{id}\"}}").as_bytes())
            .expect("write");
        z.finish().expect("finish");
    }
    // left out by the list, or a frozen copy: not looked at
    fs::write(dir.join("docs/PLAN.md"), format!("{name}\n")).expect("write");
    fs::write(dir.join("keep.old/a.md"), format!("{name}\n")).expect("write");
    fs::write(
        dir.join("tools/public-exclude.txt"),
        "# x\ndocs/PL[A]N.md\ntools/\n",
    )
    .expect("write");
    let mut found = former_names(&dir);
    let _ = fs::remove_dir_all(&dir);
    found.sort();
    let lower = name.to_lowercase();
    let idl = id.to_lowercase();
    assert_eq!(
        found,
        vec![
            format!("crates/sf-core/src/names.rs:1: {idl}"),
            format!("crates/sf-core/src/names.rs:2: {lower}"),
            format!("crates/x/b.bin:1: {lower}"),
            format!("crates/x/c.rs:1: {idl}"),
            format!("crates/x/doc.sforge:manifest.json:2: {idl}"),
            format!("crates/x/doc.sforge:manifest.json:3: {lower}"),
            format!("crates/x/doc.sforge:model/document.json:1: {idl}"),
            format!("crates/x/a.rs:1: {lower}"),
            format!("docs/{name}.md: (file name) {lower}"),
        ]
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>()
    );
}

/// The patterns of the exclusion list match as the shell does in `make-public-tree.sh`.
#[test]
fn the_exclusion_patterns_match_like_the_shell() {
    let p = |s: &str| vec![s.to_owned()];
    assert!(excluded(&p("docs/HANDOVER.md"), "docs/HANDOVER.md"));
    assert!(!excluded(&p("docs/HANDOVER.md"), "docs/HANDOVER.md.bak"));
    assert!(excluded(&p("oracle/export_*.py"), "oracle/export_io.py"));
    assert!(!excluded(&p("oracle/export_*.py"), "oracle/run.sh"));
    assert!(excluded(&p("reference/"), "reference/a/b.png"));
    assert!(!excluded(&p("reference/"), "references.md"));
    assert!(excluded(&p("docs/ab[c]d.json"), "docs/abcd.json"));
    assert!(excluded(&p("assets/x-*/"), "assets/x-2/a.svg"));
    assert!(excluded(&p("b.rest = *"), "b.rest = 3"));
}
