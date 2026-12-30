#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The shared parts of the exports: the 3MF writer with a unit and a colour, the PNG resolution
//! chunk and the clear errors for a file that cannot be written. Expected numbers are worked by
//! hand from a box of 10 x 20 x 30 mm (volume 6000 mm3, area 2 (200 + 300 + 600) = 2200 mm2).

use sf_io::exportfmt::{
    ThreeMfUnit, check_destination, png_with_dpi, three_mf, write_export, write_failure,
};
use sf_io::readback::{read_3mf, read_png, read_stl};

fn box_mesh() -> (Vec<[f64; 3]>, Vec<[u32; 3]>) {
    let p = |x: f64, y: f64, z: f64| [x * 10.0, y * 20.0, z * 30.0];
    let points = vec![
        p(0., 0., 0.),
        p(1., 0., 0.),
        p(1., 1., 0.),
        p(0., 1., 0.),
        p(0., 0., 1.),
        p(1., 0., 1.),
        p(1., 1., 1.),
        p(0., 1., 1.),
    ];
    // outward, counter-clockwise seen from outside
    let triangles = vec![
        [0, 2, 1],
        [0, 3, 2],
        [4, 5, 6],
        [4, 6, 7],
        [0, 1, 5],
        [0, 5, 4],
        [1, 2, 6],
        [1, 6, 5],
        [2, 3, 7],
        [2, 7, 6],
        [3, 0, 4],
        [3, 4, 7],
    ];
    (points, triangles)
}

#[test]
fn a_box_in_millimetres_reads_back_as_6000_cubic_millimetres_and_twelve_triangles() {
    let (p, t) = box_mesh();
    let bytes = three_mf(&p, &t, ThreeMfUnit::Millimeter, None, "box").unwrap();
    let info = read_3mf(&bytes).unwrap();
    assert_eq!(info.unit, "millimeter");
    assert_eq!(info.triangles, 12);
    assert_eq!(info.corners, 8);
    assert!((info.volume - 6000.0).abs() < 1e-6, "{}", info.volume);
    assert!((info.area - 2200.0).abs() < 1e-6, "{}", info.area);
    assert_eq!(info.min, [0.0; 3]);
    assert_eq!(info.max, [10.0, 20.0, 30.0]);
    assert!(info.colours.is_empty());
}

#[test]
fn the_unit_is_said_in_the_file_and_the_numbers_follow_it() {
    let (p, t) = box_mesh();
    for (unit, name, mm) in [
        (ThreeMfUnit::Inch, "inch", 25.4),
        (ThreeMfUnit::Centimeter, "centimeter", 10.0),
        (ThreeMfUnit::Meter, "meter", 1000.0),
        (ThreeMfUnit::Micron, "micron", 0.001),
        (ThreeMfUnit::Foot, "foot", 304.8),
    ] {
        let info = read_3mf(&three_mf(&p, &t, unit, None, "box").unwrap()).unwrap();
        assert_eq!(info.unit, name);
        // the file's numbers times the unit's millimetres are the box again
        let side = |k: usize| (info.max[k] - info.min[k]) * mm;
        for (k, want) in [10.0, 20.0, 30.0].into_iter().enumerate() {
            assert!(
                (side(k) - want).abs() < 1e-9 * want.max(1.0),
                "{name} side {k}: {}",
                side(k)
            );
        }
        let vol_mm3 = info.volume * mm * mm * mm;
        assert!(
            (vol_mm3 - 6000.0).abs() < 1e-6 * 6000.0,
            "{name}: {vol_mm3}"
        );
    }
    // by hand: 10 mm is 10 / 25.4 = 0.3937... inch
    let inch = read_3mf(&three_mf(&p, &t, ThreeMfUnit::Inch, None, "b").unwrap()).unwrap();
    assert!((inch.max[0] - 0.393_700_787).abs() < 1e-8);
}

#[test]
fn a_colour_is_written_as_a_base_material_and_a_wrong_one_is_refused() {
    let (p, t) = box_mesh();
    let info = read_3mf(&three_mf(&p, &t, ThreeMfUnit::Millimeter, Some("#c0392b"), "b").unwrap())
        .unwrap();
    assert_eq!(info.colours, vec!["#C0392B".to_owned()]);
    let e = three_mf(&p, &t, ThreeMfUnit::Millimeter, Some("red"), "b").unwrap_err();
    assert_eq!(e.code, "invalid_input");
    assert!(e.hint.as_deref().unwrap().contains("#rrggbb"));
    // a triangle that points outside the vertices is refused with its number
    let e = three_mf(&p, &[[0, 1, 99]], ThreeMfUnit::Millimeter, None, "b").unwrap_err();
    assert!(e.message.contains("Triangle 1"), "{}", e.message);
    // the unit names people write
    assert_eq!(ThreeMfUnit::parse("in"), Some(ThreeMfUnit::Inch));
    assert_eq!(ThreeMfUnit::parse("MM"), Some(ThreeMfUnit::Millimeter));
    assert_eq!(ThreeMfUnit::parse("furlong"), None);
}

#[test]
fn the_independent_readers_refuse_what_is_not_their_format() {
    assert!(read_3mf(b"hello").unwrap_err().contains("not a 3MF"));
    assert!(read_stl(b"hello world").unwrap_err().contains("not an STL"));
    assert!(read_png(b"hello").unwrap_err().contains("not a PNG"));
}

/// A PNG of 4 x 3 pixels, made by hand (stored zlib block), to test the resolution chunk
/// without the picture code.
fn tiny_png() -> Vec<u8> {
    fn crc(data: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in data {
            c ^= u32::from(b);
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    (c >> 1) ^ 0xEDB8_8320
                } else {
                    c >> 1
                };
            }
        }
        !c
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc(&body).to_be_bytes());
    }
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&4u32.to_be_bytes());
    ihdr.extend_from_slice(&3u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 0, 0, 0, 0]); // 8-bit grey
    chunk(&mut out, b"IHDR", &ihdr);
    // rows of filter byte 0 and 4 pixels; zlib header, one stored block, adler32 of the data
    let raw: Vec<u8> = (0..3).flat_map(|_| [0u8, 255, 255, 255, 255]).collect();
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    let mut z = vec![0x78, 0x01, 0x01];
    z.extend_from_slice(&(raw.len() as u16).to_le_bytes());
    z.extend_from_slice(&(!(raw.len() as u16)).to_le_bytes());
    z.extend_from_slice(&raw);
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

#[test]
fn a_png_gets_its_resolution_and_keeps_its_size_and_checksums() {
    let png = tiny_png();
    let plain = read_png(&png).unwrap();
    assert_eq!((plain.width, plain.height, plain.dpi), (4, 3, None));
    let with = png_with_dpi(&png, 300.0);
    let info = read_png(&with).unwrap();
    assert_eq!((info.width, info.height), (4, 3));
    // 300 dots to the inch is 300 / 0.0254 = 11811 dots to the metre, which reads back as 299.99
    assert!((info.dpi.unwrap() - 300.0).abs() < 0.05, "{:?}", info.dpi);
    assert_eq!(with.len(), png.len() + 21);
    // twice is the same as once, and a non-PNG is left alone
    assert_eq!(png_with_dpi(&with, 72.0), with);
    assert_eq!(png_with_dpi(b"nope", 72.0), b"nope");
}

#[test]
fn a_file_that_cannot_be_written_says_what_failed_which_file_and_what_to_do() {
    let dir = std::env::temp_dir().join(format!("sf-io-exportfmt-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // a folder that is not there
    let missing = dir.join("nowhere").join("part.stl");
    let e = write_export("STL", &missing, b"x").unwrap_err();
    assert_eq!(e.code, "file_error");
    assert!(
        e.message.contains("STL") && e.message.contains("part.stl"),
        "{}",
        e.message
    );
    assert!(e.message.contains("folder does not exist"), "{}", e.message);
    assert!(
        e.hint.as_deref().unwrap().contains("nowhere"),
        "{:?}",
        e.hint
    );
    assert!(!missing.exists());
    // the name is a folder
    let e = write_export("PDF", &dir, b"x").unwrap_err();
    assert!(e.message.contains("is a folder"), "{}", e.message);
    // a part of the path is a file
    let file = dir.join("plain.txt");
    std::fs::write(&file, "x").unwrap();
    let e = check_destination("DXF", &file.join("inside.dxf")).unwrap_err();
    assert!(e.message.contains("not a folder"), "{}", e.message);
    // no right to write
    let e = write_failure(
        "3MF",
        &dir.join("a.3mf"),
        &std::io::Error::from(std::io::ErrorKind::PermissionDenied),
    );
    assert!(e.message.contains("not allowed"), "{}", e.message);
    assert!(e.hint.as_deref().unwrap().contains("Choose a folder"));
    // and a good write works
    write_export("STL", &dir.join("ok.stl"), b"x").unwrap();
    assert_eq!(std::fs::read(dir.join("ok.stl")).unwrap(), b"x");
    let _ = std::fs::remove_dir_all(&dir);
}
