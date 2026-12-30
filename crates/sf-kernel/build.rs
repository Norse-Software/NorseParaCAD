//! Builds the C++ shim and links OpenCASCADE.
//!
//! OpenCASCADE comes from `third_party/occt/install` (built by
//! `tools/occt.sh`), or from the folder in `SF_OCCT_DIR`.

use std::path::PathBuf;

/// The OpenCASCADE libraries the kernel uses, in link order.
const LIBS: &[&str] = &[
    "TKXCAF",
    "TKLCAF",
    "TKCAF",
    "TKCDF",
    "TKDE",
    "TKXSBase",
    "TKDESTEP",
    "TKDEIGES",
    "TKDESTL",
    "TKHLR",
    "TKMesh",
    "TKFillet",
    "TKOffset",
    "TKBO",
    "TKBool",
    "TKShHealing",
    "TKTopAlgo",
    "TKPrim",
    "TKGeomAlgo",
    "TKBRep",
    "TKGeomBase",
    "TKG3d",
    "TKG2d",
    "TKMath",
];

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let occt = std::env::var("SF_OCCT_DIR").map_or_else(
        |_| manifest.join("../../third_party/occt/install"),
        PathBuf::from,
    );
    let include = occt.join("include/opencascade");
    let lib = occt.join("lib");
    assert!(
        include.join("Standard_Version.hxx").exists(),
        "OpenCASCADE headers not found in {}. Run: bash tools/occt.sh",
        include.display()
    );

    cxx_build::bridge("src/ffi.rs")
        .file("cpp/shim.cpp")
        .file("cpp/assembly.cpp")
        .file("cpp/surface.cpp")
        .file("cpp/faces.cpp")
        .file("cpp/wrap.cpp")
        .file("cpp/sweeps.cpp")
        .file("cpp/threads.cpp")
        .file("cpp/massprops.cpp")
        .std("c++17")
        .flag("-isystem")
        .flag(include.to_str().expect("utf-8 path"))
        .flag_if_supported("-Wno-deprecated-declarations")
        .compile("sf_kernel_shim");

    println!("cargo:rustc-link-search=native={}", lib.display());
    for name in LIBS {
        println!("cargo:rustc-link-lib=dylib={name}");
    }
    println!("cargo:rustc-link-lib=dylib=TKernel");
    println!("cargo:rerun-if-changed=src/ffi.rs");
    println!("cargo:rerun-if-changed=cpp/shim.h");
    println!("cargo:rerun-if-changed=cpp/shim.cpp");
    println!("cargo:rerun-if-changed=cpp/assembly.cpp");
    println!("cargo:rerun-if-changed=cpp/surface.cpp");
    println!("cargo:rerun-if-changed=cpp/faces.cpp");
    println!("cargo:rerun-if-changed=cpp/wrap.cpp");
    println!("cargo:rerun-if-changed=cpp/sweeps.cpp");
    println!("cargo:rerun-if-changed=cpp/threads.cpp");
    println!("cargo:rerun-if-changed=cpp/massprops.cpp");
    println!("cargo:rerun-if-env-changed=SF_OCCT_DIR");
}
