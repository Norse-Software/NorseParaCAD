#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]
//! Helpers for the tests of the video export.

use std::path::{Path, PathBuf};

/// A fresh folder with a name of its own.
pub fn scratch(label: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sf-video-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// `n` empty files frame_0001.png ... in a folder of their own.
pub fn empty_frames(dir: &Path, n: u32) -> PathBuf {
    let f = dir.join("frames");
    std::fs::create_dir_all(&f).unwrap();
    for k in 1..=n {
        std::fs::write(f.join(format!("frame_{k:04}.png")), b"").unwrap();
    }
    f
}

pub fn strs(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| (*s).to_owned()).collect()
}

/// A PNG picture of one colour.
pub fn png(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
    let mut rgba = Vec::new();
    for _ in 0..w * h {
        rgba.extend([rgb[0], rgb[1], rgb[2], 255]);
    }
    sf_render::trace::encode_png_rgba(&sf_render::trace::RgbaImage {
        width: w,
        height: h,
        rgba,
    })
    .unwrap()
}

/// `n` real pictures of `w` x `h` whose colour changes with the number.
pub fn real_frames(dir: &Path, n: u32, w: u32, h: u32) -> PathBuf {
    let f = dir.join("frames");
    std::fs::create_dir_all(&f).unwrap();
    for k in 1..=n {
        let c = (k * 25).min(255) as u8;
        std::fs::write(
            f.join(format!("frame_{k:04}.png")),
            png(w, h, [c, 255 - c, 90]),
        )
        .unwrap();
    }
    f
}
