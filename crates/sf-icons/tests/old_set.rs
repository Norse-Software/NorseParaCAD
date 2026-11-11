#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The icons the old program drew, drawn again from their recorded commands, against the pictures
//! Qt made of the same code (`oracle/icons/*.png`, 64 by 64).

use std::path::PathBuf;

use sf_icons::{Origin, Palette, render, set};

fn oracle(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../oracle/icons")
        .join(format!("{name}.png"))
}

fn load(path: &PathBuf) -> Vec<u8> {
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!((info.width, info.height), (64, 64));
    assert_eq!(info.color_type, png::ColorType::Rgba);
    buf
}

/// Straight RGBA put on a mid grey, so a pixel that is nearly clear compares as the ground.
fn on_grey(rgba: &[u8]) -> Vec<f64> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let a = f64::from(p[3]) / 255.0;
            (0..3).map(move |i| f64::from(p[i]) * a + 120.0 * (1.0 - a))
        })
        .collect()
}

#[test]
fn every_old_icon_looks_as_qt_drew_it() {
    let mut worst = (0.0_f64, String::new());
    let mut checked = 0;
    let mut mean_sum = 0.0;
    for name in set().names() {
        if set().origin(name) != Some(Origin::Old) {
            continue;
        }
        let ours = on_grey(&render(set().get(name).unwrap(), 64, &Palette::dark()));
        let theirs = on_grey(&load(&oracle(name)));
        let mean = ours
            .iter()
            .zip(&theirs)
            .map(|(a, b)| (a - b).abs())
            .sum::<f64>()
            / ours.len() as f64;
        let far = ours
            .iter()
            .zip(&theirs)
            .filter(|(a, b)| (**a - **b).abs() > 80.0)
            .count() as f64
            / ours.len() as f64;
        mean_sum += mean;
        if mean > worst.0 {
            worst = (mean, name.to_owned());
        }
        assert!(mean < 3.0, "{name}: mean difference {mean:.2} of 255");
        assert!(far < 0.01, "{name}: {far:.4} of the pixels are far off");
        checked += 1;
    }
    println!(
        "{checked} old icons; mean difference {:.3}/255, worst {:.3} ({})",
        mean_sum / checked as f64,
        worst.0,
        worst.1
    );
    assert!(checked >= 90, "{checked}");
}
