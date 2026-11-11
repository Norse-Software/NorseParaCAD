//! The program speaks English and nothing else: no Norwegian letters and no Norwegian words in
//! anything that is compiled into it. (The roadmap and the talk with the maker are Norwegian;
//! the program is not. Test data with foreign letters, to see that text of any language gets
//! through, lives in the tests and is not looked at here.)
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};

/// Files that must carry a non-English letter as data: the diameter sign.
const ALLOWED: [&str; 1] = ["crates/sf-drawing/src/text.rs"];

/// Words of the Norwegian ribbon the program had, and others a Norwegian would write.
const WORDS: [&str; 44] = [
    "åpne",
    "lagre",
    "avbryt",
    "fil",
    "linje",
    "sirkel",
    "bue",
    "rektangel",
    "velg",
    "utseende",
    "materiale",
    "slisse",
    "mangekant",
    "lås",
    "vannrett",
    "loddrett",
    "parallell",
    "vinkelrett",
    "sammenfallende",
    "midtpunkt",
    "symmetrisk",
    "skisse",
    "ekstruder",
    "mønster",
    "speil",
    "nytt",
    "fullfør",
    "hjelpegeometri",
    "rutenett",
    "begrensninger",
    "flate",
    "kant",
    "avrund",
    "skall",
    "rull",
    "tilbake",
    "angre",
    "mål",
    "sammenstilling",
    "tegning",
    "innstillinger",
    "språk",
    "norsk",
    "bokmål",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            if e.file_name() != "target" {
                sources(&p, out);
            }
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// `file:line: why` for every place the program's own sources are not English.
fn found(root: &Path) -> Vec<String> {
    let mut files = Vec::new();
    for c in fs::read_dir(root.join("crates")).unwrap().flatten() {
        sources(&c.path().join("src"), &mut files);
    }
    files.sort();
    let mut out = Vec::new();
    for f in files {
        let shown = f
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if ALLOWED.contains(&shown.as_str()) {
            continue;
        }
        let text = fs::read_to_string(&f).unwrap();
        for (n, line) in text.lines().enumerate() {
            if line.chars().any(|c| "æøåÆØÅ".contains(c)) {
                out.push(format!("{shown}:{}: a Norwegian letter", n + 1));
            }
            for t in line.split(|c: char| !c.is_alphanumeric() && c != '_') {
                if WORDS.contains(&t.to_lowercase().as_str())
                    && t.chars().next().is_some_and(char::is_uppercase)
                {
                    out.push(format!("{shown}:{}: the word {t}", n + 1));
                }
            }
        }
    }
    out
}

#[test]
fn nothing_in_the_program_is_norwegian() {
    let f = found(&root());
    assert!(
        f.is_empty(),
        "the program is English only:\n{}",
        f.join("\n")
    );
}

#[test]
fn the_check_sees_what_it_is_for() {
    // a temporary tree with a Norwegian word and a Norwegian letter in it
    let dir = std::env::temp_dir().join(format!("sf-english-{}", std::process::id()));
    let src = dir.join("crates/x/src");
    fs::create_dir_all(&src).unwrap();
    fs::write(
        src.join("a.rs"),
        "fn a() { let _ = \"Åpne\"; }\nfn b() { let _ = \"Fil\"; }\nfn c() { let _ = \"File\"; }\n",
    )
    .unwrap();
    let f = found(&dir);
    assert_eq!(f.len(), 3, "{f:?}");
    assert!(
        f.iter().any(|x| x.contains("a Norwegian letter")) && f.iter().any(|x| x.contains("Fil"))
    );
    fs::remove_dir_all(&dir).ok();
}
