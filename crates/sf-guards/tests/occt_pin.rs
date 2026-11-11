#![allow(clippy::unwrap_used, clippy::expect_used)]
//! OpenCASCADE pin guard.
//!
//! The Rust kernel and the Python reference must measure with the same
//! OpenCASCADE, so the build is pinned to one release (`tools/occt.sh`). This
//! guard checks that the pin in the script, the record left by the build, and
//! the installed headers all agree. A missing build is a failure, not a skip:
//! run `bash tools/occt.sh`.

use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

fn value(text: &str, key: &str) -> String {
    text.lines()
        .find_map(|l| l.strip_prefix(&format!("{key}=")))
        .unwrap_or_else(|| panic!("{key} not found"))
        .split('#')
        .next()
        .unwrap()
        .trim()
        .trim_matches('"')
        .to_owned()
}

#[test]
fn the_built_occt_is_the_pinned_one() {
    let script = fs::read_to_string(root().join("tools/occt.sh")).expect("tools/occt.sh");
    let (tag, commit) = (value(&script, "OCCT_TAG"), value(&script, "OCCT_COMMIT"));
    assert_eq!(
        tag, "V7_9_3",
        "the reference app runs 7.9.3; change both together"
    );

    let base = root().join("third_party/occt");
    let record = fs::read_to_string(base.join("PINNED"))
        .expect("OpenCASCADE is not built. Run: bash tools/occt.sh");
    assert_eq!(value(&record, "OCCT_TAG"), tag);
    assert_eq!(value(&record, "OCCT_COMMIT"), commit);

    let header = fs::read_to_string(base.join("install/include/opencascade/Standard_Version.hxx"))
        .expect("installed headers");
    assert!(
        header.contains("#define OCC_VERSION_COMPLETE \"7.9.3\""),
        "installed version is not 7.9.3"
    );
}

#[test]
fn the_libraries_the_kernel_needs_are_installed() {
    let lib = root().join("third_party/occt/install/lib");
    for name in [
        "TKernel",
        "TKMath",
        "TKBRep",
        "TKGeomBase",
        "TKG3d",
        "TKG2d",
        "TKTopAlgo",
        "TKPrim",
        "TKBO",
        "TKBool",
        "TKFillet",
        "TKOffset",
        "TKMesh",
        "TKHLR",
        "TKShHealing",
        "TKDESTEP",
        "TKDEIGES",
        "TKDESTL",
        "TKXCAF",
    ] {
        assert!(
            lib.join(format!("lib{name}.so")).exists(),
            "lib{name}.so missing. Run: bash tools/occt.sh"
        );
    }
}
