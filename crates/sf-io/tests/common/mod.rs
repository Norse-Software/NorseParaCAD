//! Helpers shared by the I/O tests.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#![allow(dead_code)]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

/// A fresh empty folder for one test.
pub fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-io-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("make temp dir");
    dir
}

/// Every oracle fixture, sorted by path.
pub fn fixtures() -> Vec<(PathBuf, serde_json::Value)> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).expect("read dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "json") {
                out.push(path);
            }
        }
    }
    let mut files = Vec::new();
    walk(&root().join("oracle/fixtures"), &mut files);
    files.sort();
    files
        .into_iter()
        .map(|p| {
            let value = serde_json::from_str(&fs::read_to_string(&p).expect("read fixture"))
                .expect("fixture json");
            (p, value)
        })
        .collect()
}

/// The example document a fixture describes. The documents are kept in
/// `oracle/examples`, so the tests do not need the old app's tree.
pub fn example_path(fixture: &serde_json::Value) -> PathBuf {
    root()
        .join("oracle")
        .join(fixture["source"].as_str().expect("source"))
}

/// Build a ZIP with the given members, for tests that need a hand-made file.
pub fn make_zip(path: &Path, members: &[(&str, &[u8])]) {
    let file = fs::File::create(path).expect("create zip");
    let mut zip = zip::ZipWriter::new(file);
    for (name, bytes) in members {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .expect("start member");
        zip.write_all(bytes).expect("write member");
    }
    zip.finish().expect("finish zip");
}

pub fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}
