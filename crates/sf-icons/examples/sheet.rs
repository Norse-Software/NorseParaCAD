#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A sheet of icons to look at: `cargo run -p sf-icons --example sheet -- out.png [new|old|all] [dark|light] [size]`
//! Icons run left to right, twelve to a row, in the order of their names (printed).

use sf_icons::{Origin, Palette, render, set};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let out = args.get(1).expect("an output path");
    let which = args.get(2).map_or("all", String::as_str);
    let light = args.get(3).is_some_and(|s| s == "light");
    let size: u32 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(48);
    let names: Vec<&str> = set()
        .names()
        .filter(|n| match which {
            "new" => set().origin(n) == Some(Origin::New),
            "old" => set().origin(n) == Some(Origin::Old),
            _ => true,
        })
        .collect();
    let (cols, pad) = (12u32, size / 3);
    let rows = (names.len() as u32).div_ceil(cols);
    let (w, h) = (cols * (size + pad) + pad, rows * (size + pad) + pad);
    let bg: [u8; 3] = if light { [236, 238, 242] } else { [39, 41, 46] };
    let mut img = vec![0u8; (w * h * 3) as usize];
    for px in img.as_chunks_mut::<3>().0.iter_mut() {
        px.copy_from_slice(&bg);
    }
    let palette = if light {
        Palette::light()
    } else {
        Palette::dark()
    };
    for (i, name) in names.iter().enumerate() {
        let (cx, cy) = (
            (i as u32 % cols) * (size + pad) + pad,
            (i as u32 / cols) * (size + pad) + pad,
        );
        let px = render(set().get(name).unwrap(), size, &palette);
        for y in 0..size {
            for x in 0..size {
                let p = &px[((y * size + x) * 4) as usize..][..4];
                let a = f32::from(p[3]) / 255.0;
                let o = (((cy + y) * w + cx + x) * 3) as usize;
                for k in 0..3 {
                    img[o + k] = (f32::from(p[k]) * a + f32::from(img[o + k]) * (1.0 - a)) as u8;
                }
            }
        }
        println!("{:3} {}", i, name);
    }
    let file = std::fs::File::create(out).unwrap();
    let mut enc = png::Encoder::new(file, w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&img).unwrap();
}
