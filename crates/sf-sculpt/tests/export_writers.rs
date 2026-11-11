//! File writers (F14.6). Each file is read back with a small reader written here, not with
//! the library, and compared with the input.

#![allow(clippy::needless_range_loop)]

mod export_common;

use std::io::Read;

use export_common::*;
use sf_sculpt::export::{
    ExportError, ExportFormat, Material, Mesh, export_all, glb_bytes, mtl_text, obj_text,
    stl_bytes, three_mf_bytes,
};

/// 1.5 x 2.5 x 3.5 at an offset: all values are exact in f32.
fn sample() -> Mesh {
    cuboid([1.0, -2.0, 0.5], [2.5, 0.5, 4.0], false)
}

fn shiny() -> Material {
    Material {
        name: "red metal".to_string(),
        base_color: [0.75, 0.25, 0.125, 1.0],
        metallic: 0.875,
        roughness: 0.25,
    }
}

#[test]
fn stl_round_trip() {
    let m = sample();
    let bytes = stl_bytes(&m).expect("valid");
    assert_eq!(bytes.len(), 84 + 50 * 12);
    let tris = read_stl(&bytes);
    assert_eq!(tris.len(), 12);
    for (t, s) in tris.iter().enumerate() {
        let c = m.corners(t);
        for k in 0..3 {
            for a in 0..3 {
                assert_eq!(s.v[k][a] as f64, c[k][a], "triangle {t} corner {k}");
            }
        }
        // stored normal: unit, and the outward axis direction of this box face
        let n = s.normal.map(|v| v as f64);
        assert!(close(dot(n, n), 1.0));
        let c0 = m.centroid(t);
        let mid = [1.75, -0.75, 2.25];
        assert!(
            dot(n, sub(c0, mid)) > 0.0,
            "normal points away from the centre"
        );
        assert_eq!(s.attr, 0);
    }
}

#[test]
fn stl_degenerate_triangle_has_a_zero_normal() {
    let m = Mesh::new(
        vec![[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]],
        vec![[0, 1, 2]],
    );
    let t = read_stl(&stl_bytes(&m).expect("valid"));
    assert_eq!(t[0].normal, [0.0; 3]);
}

fn zip_entries(bytes: &[u8]) -> Vec<(String, String)> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("valid zip");
    (0..z.len())
        .map(|i| {
            let mut f = z.by_index(i).expect("valid");
            let mut s = String::new();
            f.read_to_string(&mut s).expect("valid");
            (f.name().expect("name").to_string(), s)
        })
        .collect()
}

#[test]
fn three_mf_is_a_zip_with_three_parts_and_the_mesh() {
    let m = sample();
    let bytes = three_mf_bytes(&m).expect("valid");
    assert_eq!(&bytes[..2], b"PK");
    let parts = zip_entries(&bytes);
    let names: Vec<&str> = parts.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names[0], "[Content_Types].xml", "content types come first");
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(
        sorted,
        vec!["3D/3dmodel.model", "[Content_Types].xml", "_rels/.rels"]
    );
    let get = |n: &str| &parts.iter().find(|(x, _)| x == n).expect("valid").1;
    let rels = get("_rels/.rels");
    assert!(rels.contains("Target=\"/3D/3dmodel.model\""));
    assert!(rels.contains("http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"));
    assert!(get("[Content_Types].xml").contains("Extension=\"model\""));

    let model = get("3D/3dmodel.model");
    assert!(model.contains("unit=\"millimeter\""));
    assert!(model.contains("<item objectid=\"1\""));
    let xs = xml_attr(model, "vertex", "x");
    let ys = xml_attr(model, "vertex", "y");
    let zs = xml_attr(model, "vertex", "z");
    assert_eq!(xs.len(), 8);
    for i in 0..8 {
        let p = [&xs[i], &ys[i], &zs[i]].map(|s| s.parse::<f64>().expect("valid"));
        assert_eq!(p, m.points[i]);
    }
    let v1 = xml_attr(model, "triangle", "v1");
    let v2 = xml_attr(model, "triangle", "v2");
    let v3 = xml_attr(model, "triangle", "v3");
    assert_eq!(v1.len(), 12);
    for t in 0..12 {
        let tri = [&v1[t], &v2[t], &v3[t]].map(|s| s.parse::<u32>().expect("valid"));
        assert_eq!(tri, m.triangles[t]);
    }
}

#[test]
fn obj_round_trip_with_normals_and_material() {
    let m = sample();
    let mat = shiny();
    let text = obj_text(&m, Some(("part.mtl", &mat))).expect("valid");
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines.contains(&"mtllib part.mtl"));
    assert!(
        lines.contains(&"usemtl red_metal"),
        "spaces become underscores"
    );
    let nums = |l: &str| -> Vec<f64> {
        l.split_whitespace()
            .skip(1)
            .map(|s| s.parse().expect("valid"))
            .collect()
    };
    let v: Vec<Vec<f64>> = lines
        .iter()
        .filter(|l| l.starts_with("v "))
        .map(|l| nums(l))
        .collect();
    let vn: Vec<Vec<f64>> = lines
        .iter()
        .filter(|l| l.starts_with("vn "))
        .map(|l| nums(l))
        .collect();
    let f: Vec<&&str> = lines.iter().filter(|l| l.starts_with("f ")).collect();
    assert_eq!((v.len(), vn.len(), f.len()), (8, 12, 12));
    for (i, p) in v.iter().enumerate() {
        assert_eq!(p[..], m.points[i][..]);
    }
    for (t, line) in f.iter().enumerate() {
        let corners: Vec<(u32, u32)> = line
            .split_whitespace()
            .skip(1)
            .map(|c| {
                let (a, b) = c.split_once("//").expect("valid");
                (a.parse().expect("valid"), b.parse().expect("valid"))
            })
            .collect();
        assert_eq!(corners.len(), 3);
        for k in 0..3 {
            assert_eq!(corners[k].0 - 1, m.triangles[t][k], "indices start at 1");
            assert_eq!(corners[k].1 as usize, t + 1);
        }
        // the stored normal equals the geometric normal of the face
        let [a, b, c] = m.corners(t);
        let g = cross(sub(b, a), sub(c, a));
        let l = dot(g, g).sqrt();
        let n = &vn[t];
        for a in 0..3 {
            assert!(close(n[a], g[a] / l));
        }
    }
    // without material there are no material lines
    let plain = obj_text(&m, None).expect("valid");
    assert!(!plain.contains("mtllib") && !plain.contains("usemtl"));

    let mtl = mtl_text(&mat);
    assert!(mtl.contains("newmtl red_metal"));
    assert!(mtl.lines().any(|l| l == "Kd 0.75 0.25 0.125"));
    assert!(mtl.lines().any(|l| l == "d 1"));
}

fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().expect("valid"))
}
fn f32le(b: &[u8], o: usize) -> f32 {
    f32::from_le_bytes(b[o..o + 4].try_into().expect("valid"))
}

#[test]
fn glb_container_and_content() {
    let m = sample();
    let mat = shiny();
    let g = glb_bytes(&m, &mat).expect("valid");
    // header
    assert_eq!(&g[0..4], b"glTF");
    assert_eq!(u32le(&g, 4), 2, "version");
    assert_eq!(u32le(&g, 8) as usize, g.len(), "total length");
    // chunks
    let jlen = u32le(&g, 12) as usize;
    assert_eq!(&g[16..20], b"JSON");
    assert_eq!(jlen % 4, 0, "JSON chunk is 4 byte aligned");
    let jbytes = &g[20..20 + jlen];
    let bo = 20 + jlen;
    let blen = u32le(&g, bo) as usize;
    assert_eq!(&g[bo + 4..bo + 8], b"BIN\0");
    assert_eq!(blen % 4, 0, "BIN chunk is 4 byte aligned");
    assert_eq!(bo + 8 + blen, g.len(), "no bytes after the BIN chunk");
    let bin = &g[bo + 8..];

    let doc: serde_json::Value = serde_json::from_slice(jbytes).expect("JSON parses");
    assert_eq!(doc["asset"]["version"], "2.0");
    assert_eq!(
        doc["buffers"][0]["byteLength"].as_u64().expect("valid") as usize,
        blen
    );
    let pbr = &doc["materials"][0]["pbrMetallicRoughness"];
    assert_eq!(
        pbr["baseColorFactor"],
        serde_json::json!([0.75, 0.25, 0.125, 1.0])
    );
    assert_eq!(pbr["metallicFactor"], 0.875);
    assert_eq!(pbr["roughnessFactor"], 0.25);
    assert_eq!(doc["materials"][0]["name"], "red metal");
    assert!(doc["materials"][0].get("alphaMode").is_none());

    for v in doc["bufferViews"].as_array().expect("valid") {
        assert_eq!(v["byteOffset"].as_u64().expect("valid") % 4, 0);
        assert!(
            v["byteOffset"].as_u64().expect("valid") + v["byteLength"].as_u64().expect("valid")
                <= blen as u64
        );
    }
    let prim = &doc["meshes"][0]["primitives"][0];
    assert_eq!(prim["mode"], 4);
    let acc = |i: u64| &doc["accessors"][i as usize];
    let view = |a: &serde_json::Value| {
        let v = &doc["bufferViews"][a["bufferView"].as_u64().expect("valid") as usize];
        (
            v["byteOffset"].as_u64().expect("valid") as usize,
            v["byteLength"].as_u64().expect("valid") as usize,
        )
    };
    let (pa, na, ia) = (
        acc(prim["attributes"]["POSITION"].as_u64().expect("valid")),
        acc(prim["attributes"]["NORMAL"].as_u64().expect("valid")),
        acc(prim["indices"].as_u64().expect("valid")),
    );
    assert_eq!(pa["count"], 36);
    assert_eq!(na["count"], 36);
    assert_eq!(ia["count"], 36);
    assert_eq!(pa["componentType"], 5126);
    assert_eq!(ia["componentType"], 5125);
    let (po, pl) = view(pa);
    let (no, _) = view(na);
    let (io, il) = view(ia);
    assert_eq!(pl, 36 * 12);
    assert_eq!(il, 36 * 4);
    // glTF is Y up, metres: (x, y, z) mm -> (x, z, -y) / 1000
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for t in 0..12 {
        let c = m.corners(t);
        let [a, b, cc] = c;
        let gn = cross(sub(b, a), sub(cc, a));
        let l = dot(gn, gn).sqrt();
        for k in 0..3 {
            let idx = u32le(bin, io + (t * 3 + k) * 4) as usize;
            assert_eq!(idx, t * 3 + k);
            let want = [c[k][0] / 1000.0, c[k][2] / 1000.0, -c[k][1] / 1000.0];
            for a in 0..3 {
                let got = f32le(bin, po + (idx * 3 + a) * 4);
                assert_eq!(got, want[a] as f32);
                lo[a] = lo[a].min(got);
                hi[a] = hi[a].max(got);
            }
            let wn = [gn[0] / l, gn[2] / l, -gn[1] / l];
            for a in 0..3 {
                let got = f32le(bin, no + (idx * 3 + a) * 4) as f64;
                assert!((got - wn[a]).abs() < 1e-6);
            }
        }
    }
    let as_f32 = |v: &serde_json::Value| -> Vec<f32> {
        v.as_array()
            .expect("valid")
            .iter()
            .map(|x| x.as_f64().expect("valid") as f32)
            .collect()
    };
    assert_eq!(as_f32(&pa["min"]), lo.to_vec());
    assert_eq!(as_f32(&pa["max"]), hi.to_vec());
}

#[test]
fn glb_transparent_material_blends_and_empty_mesh_is_valid() {
    let mat = Material {
        base_color: [1.0, 1.0, 1.0, 0.5],
        ..Material::default()
    };
    let g = glb_bytes(&Mesh::default(), &mat).expect("valid");
    assert_eq!(u32le(&g, 8) as usize, g.len());
    let jlen = u32le(&g, 12) as usize;
    let doc: serde_json::Value = serde_json::from_slice(&g[20..20 + jlen]).expect("valid");
    assert_eq!(doc["materials"][0]["alphaMode"], "BLEND");
    assert!(doc["meshes"][0]["primitives"][0].get("indices").is_none());
}

#[test]
fn glb_json_chunk_is_padded_with_spaces() {
    // vary the material name length so the JSON length takes every residue modulo 4
    let mut pads = std::collections::BTreeSet::new();
    for extra in 0..4 {
        let mat = Material {
            name: "n".repeat(1 + extra),
            ..Material::default()
        };
        let g = glb_bytes(&sample(), &mat).expect("valid");
        let jlen = u32le(&g, 12) as usize;
        assert_eq!(jlen % 4, 0);
        let text = std::str::from_utf8(&g[20..20 + jlen]).expect("valid");
        assert!(text.trim_end().ends_with('}'));
        pads.insert(jlen - text.trim_end().len());
    }
    assert_eq!(pads.len(), 4, "paddings 0, 1, 2 and 3 all occur: {pads:?}");
}

#[test]
fn export_all_writes_each_format_to_disk() {
    let dir = scratch("all");
    let m = sample();
    let mat = shiny();
    for (fmt, ext) in [
        (ExportFormat::Stl, "stl"),
        (ExportFormat::ThreeMf, "3mf"),
        (ExportFormat::Obj, "obj"),
        (ExportFormat::Glb, "glb"),
    ] {
        let files = export_all(&m, &dir.join("part.txt"), fmt, &mat).expect("valid");
        assert_eq!(files[0], dir.join(format!("part.{ext}")));
        assert_eq!(fmt.extension(), ext);
        let on_disk = std::fs::read(&files[0]).expect("valid");
        let expect = match fmt {
            ExportFormat::Stl => stl_bytes(&m).expect("valid"),
            ExportFormat::ThreeMf => {
                // the zip may differ in nothing: it is deterministic
                three_mf_bytes(&m).expect("valid")
            }
            ExportFormat::Obj => obj_text(&m, Some(("part.mtl", &mat)))
                .expect("valid")
                .into_bytes(),
            ExportFormat::Glb => glb_bytes(&m, &mat).expect("valid"),
        };
        assert_eq!(on_disk, expect, "{ext}");
        if fmt == ExportFormat::Obj {
            assert_eq!(files.len(), 2);
            assert_eq!(files[1], dir.join("part.mtl"));
            assert_eq!(
                std::fs::read_to_string(&files[1]).expect("valid"),
                mtl_text(&mat)
            );
        } else {
            assert_eq!(files.len(), 1);
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bad_meshes_are_refused_and_nothing_is_written() {
    let dir = scratch("bad");
    let mut bad = sample();
    bad.triangles[4] = [0, 1, 99];
    let mut nan = sample();
    nan.points[2][1] = f64::NAN;
    for fmt in [
        ExportFormat::Stl,
        ExportFormat::ThreeMf,
        ExportFormat::Obj,
        ExportFormat::Glb,
    ] {
        let e = export_all(&bad, &dir.join("x"), fmt, &Material::default()).unwrap_err();
        assert!(matches!(e, ExportError::BadIndex { triangle: 4 }), "{e}");
        assert!(e.to_string().contains("triangle 4"));
        let e = export_all(&nan, &dir.join("x"), fmt, &Material::default()).unwrap_err();
        assert!(matches!(e, ExportError::NotFinite { point: 2 }), "{e}");
    }
    assert_eq!(std::fs::read_dir(&dir).expect("valid").count(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}
