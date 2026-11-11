#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Differential test (F8, step 1): the drawing document, against the Python reference.
//!
//! 25 documents (the example drawing and made-up ones that are old, odd or incomplete) read and
//! written back; what each knows about itself (scale and display down a chain of views, the base
//! model of a view, labels, balloon numbers, measures and texts of dimensions, sizes of parts
//! lists, references); what its title block fields show; the cache of generated lines; and the
//! plain functions: paper sizes, scale text, the scale that fits, the three-view layout, the
//! hatch a material asks for and the lines of a hatch.

mod common;

use common::{first_difference, fixture, root};
use indexmap::IndexMap;
use serde_json::{Map, Value, json};
use sf_drawing::*;

/// Keys a newer version added, which the old program drops and this one keeps.
const FUTURE: [&str; 6] = [
    "future",
    "future_sheet",
    "future_view",
    "future_note",
    "extra",
    "other",
];

fn without_future(v: &mut Value) {
    match v {
        Value::Object(m) => {
            for k in FUTURE {
                m.remove(k);
            }
            m.values_mut().for_each(without_future);
        }
        Value::Array(a) => a.iter_mut().for_each(without_future),
        _ => {}
    }
}

/// The old program wrote the kind of surface in OpenCASCADE's own words; here they are plain.
fn plain_words(v: &mut Value) {
    match v {
        Value::Object(m) => {
            if let Some(Value::String(g)) = m.get("geom") {
                let n = sf_naming::normalise_geom(g);
                m.insert("geom".into(), json!(n));
            }
            m.values_mut().for_each(plain_words);
        }
        Value::Array(a) => a.iter_mut().for_each(plain_words),
        _ => {}
    }
}

const OWNED: [&str; 9] = [
    "standard",
    "properties",
    "styles",
    "resources",
    "sheets",
    "active_sheet",
    "next_id",
    "hashes",
    "components",
];

fn written(input: &Value) -> Value {
    let mut model: Map<String, Value> = input.as_object().unwrap().clone();
    let d = Drawing::from_model(&model);
    d.write_into(&mut model);
    let mut out = Value::Object(
        model
            .into_iter()
            .filter(|(k, _)| OWNED.contains(&k.as_str()))
            .collect(),
    );
    without_future(&mut out);
    out
}

fn facts(d: &Drawing) -> Value {
    let sheets: Vec<Value> = d
        .sheets
        .iter()
        .map(|sh| {
            let (w, h) = sh.extent();
            let views: Vec<Value> = sh
                .views
                .iter()
                .map(|v| {
                    json!({"id": v.id, "label": v.label(), "scale": d.view_scale(sh, v),
                           "display": d.view_display(sh, v), "model": d.view_model(sh, v).map(|m| m.id),
                           "children": sh.children_of(v.id).iter().map(|c| c.id).collect::<Vec<_>>()})
                })
                .collect();
            let notes: Vec<Value> = sh
                .annotations
                .iter()
                .map(|a| {
                    let scale = sh.view(a.view).map_or(1.0, |v| d.view_scale(sh, v));
                    json!({"id": a.id, "measure": a.measure(), "caption": a.caption(scale),
                           "caption_unscaled": a.caption(1.0), "anchored": a.anchored(),
                           "balloon": d.balloon_number(sh, a)})
                })
                .collect();
            let lists: Vec<Value> = sh
                .parts_lists
                .iter()
                .map(|p| {
                    let widths: Map<String, Value> =
                        p.columns.iter().map(|c| (c.clone(), json!(p.column_width(c)))).collect();
                    let (x, y) = p.origin();
                    let b = p.bounds();
                    json!({"id": p.id, "width": p.width(), "height": p.height(), "origin": [x, y],
                           "box": [b.0, b.1, b.2, b.3], "widths": widths})
                })
                .collect();
            json!({"id": sh.id, "extent": [w, h], "base_view": sh.base_view().map(|v| v.id),
                   "views": views, "annotations": notes, "parts_lists": lists})
        })
        .collect();
    json!({"angle": d.angle(), "components": d.components().iter().map(|r| r.to_json()).collect::<Vec<_>>(),
           "next_letter": d.next_letter(), "sheets": sheets})
}

#[test]
fn every_document_is_read_and_written_as_the_python_app_did() {
    let fx = fixture();
    let docs = fx["documents"].as_object().unwrap();
    assert_eq!(
        docs.len(),
        25,
        "the fixture changed size: read why before changing this"
    );
    let mut wrong = Vec::new();
    for (name, case) in docs {
        let mut want = case["read_back"].clone();
        want = Value::Object(
            want.as_object()
                .unwrap()
                .iter()
                .filter(|(k, _)| OWNED.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        );
        plain_words(&mut want);
        let mut got = written(&case["input"]);
        plain_words(&mut got);
        if let Some(d) = first_difference(&got, &want, name, 1e-9) {
            wrong.push(d);
        }

        let model = case["input"].as_object().unwrap().clone();
        let d = Drawing::from_model(&model);
        if let Some(x) =
            first_difference(&facts(&d), &case["facts"], &format!("{name}.facts"), 1e-9)
        {
            wrong.push(x);
        }

        let path = case["path"].as_str().unwrap();
        let ctx = Context {
            file_name: path
                .rsplit('/')
                .next()
                .filter(|_| !path.is_empty())
                .unwrap_or("")
                .to_owned(),
            today: case["today"].as_str().unwrap().to_owned(),
        };
        if ctx.title() != case["title"].as_str().unwrap() {
            wrong.push(format!(
                "{name}.title: {} vs {}",
                ctx.title(),
                case["title"]
            ));
        }
        let model_props: IndexMap<String, String> =
            [("Model.Name", "M"), ("Model.Mass", ""), ("Sheet.Name", "X")]
                .into_iter()
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect();
        let mut fields: Vec<Value> = Vec::new();
        let mut props = Map::new();
        for sh in &d.sheets {
            let p = properties_for(&d, sh, &ctx, &model_props);
            if let Some(tb) = d.title_blocks.get(&sh.title_block) {
                fields.extend(
                    tb.fields
                        .iter()
                        .take(6)
                        .map(|f| json!(resolve_field(f, &p, Some(sh)))),
                );
            } else {
                // a sheet naming a block the drawing does not have shows an empty one
                fields.extend(
                    TitleBlock::from_json(&json!({}))
                        .fields
                        .iter()
                        .take(6)
                        .map(|f| json!(resolve_field(f, &p, Some(sh)))),
                );
            }
            props.insert(
                sh.id.to_string(),
                Value::Object(p.iter().map(|(k, v)| (k.clone(), json!(v))).collect()),
            );
        }
        let mut want_props = case["properties"].clone();
        let want_fields = want_props
            .as_object_mut()
            .unwrap()
            .remove("fields")
            .unwrap_or(json!([]));
        if let Some(x) = first_difference(
            &Value::Object(props),
            &want_props,
            &format!("{name}.properties"),
            1e-9,
        ) {
            wrong.push(x);
        }
        if let Some(x) = first_difference(
            &Value::Array(fields),
            &want_fields,
            &format!("{name}.fields"),
            1e-9,
        ) {
            wrong.push(x);
        }
    }
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(20)].join("\n")
    );
}

#[test]
fn the_example_drawing_opens_and_comes_back_as_it_was() {
    let file =
        sf_io::legacy::read(&root().join("oracle/examples/drawings/Side Panel.ddat")).unwrap();
    let doc = file.document;
    assert_eq!(doc.kind, sf_core::model::DocKind::Drawing);
    let d = Drawing::from_model(&doc.model);
    assert_eq!(
        (
            d.sheets.len(),
            d.sheets[0].views.len(),
            d.sheets[0].annotations.len()
        ),
        (1, 5, 3)
    );
    let kinds: Vec<&str> = d.sheets[0].views.iter().map(|v| v.kind.as_str()).collect();
    assert_eq!(
        kinds,
        ["base", "projected", "projected", "projected", "detail"]
    );
    // its cache is the lines the old program generated, and goes back the way it came
    let cache = cache_from_json(&doc.extra["cache.json"]);
    assert_eq!(cache.len(), 5);
    // the lines go back as they came; the older file lacked the centre, which is now written
    let again = cache_to_json(&cache);
    for (id, view) in again["views"].as_object().unwrap() {
        let old = &doc.extra["cache.json"]["views"][id];
        assert_eq!(
            first_difference(&view["lines"], &old["lines"], id, 1e-9),
            None
        );
        assert_eq!(first_difference(&view["box"], &old["box"], id, 1e-9), None);
    }
}

#[test]
fn every_cache_is_read_and_written_as_the_python_app_did() {
    let fx = fixture();
    let caches = fx["caches"].as_object().unwrap();
    assert_eq!(caches.len(), 6);
    let mut wrong = Vec::new();
    for (name, case) in caches {
        let mut cache = cache_from_json(&case["input"]);
        // the old program only attached projections to views the drawing has: 1, 2 and 3
        cache.retain(|id, _| (1..=3).contains(id));
        if let Some(d) = first_difference(&cache_to_json(&cache), &case["written"], name, 1e-9) {
            wrong.push(d);
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn nums(v: &Value) -> Vec<f64> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect()
}

#[test]
fn the_plain_functions_give_what_the_python_app_gave() {
    let fx = fixture();
    let n = &fx["numbers"];
    let mut wrong = Vec::new();

    for c in n["scale_text"].as_array().unwrap() {
        let v = c[0].as_f64().unwrap();
        if scale_text(v) != c[1].as_str().unwrap() {
            wrong.push(format!("scale_text({v}): {} vs {}", scale_text(v), c[1]));
        }
    }
    let mut fits = 0;
    for c in n["fit_scale"].as_array().unwrap() {
        let a = nums(&c[0]);
        let got = fit_scale(a[0], a[1], a[2], a[3], a[4]);
        fits += 1;
        if got != c[1].as_f64().unwrap() {
            wrong.push(format!("fit_scale({a:?}): {got} vs {}", c[1]));
        }
    }
    assert_eq!(fits, 480);
    let mut layouts = 0;
    for c in n["three_view_layout"].as_array().unwrap() {
        let (f, s, r) = (nums(&c[0][0]), nums(&c[0][1]), nums(&c[0][2]));
        let t = three_view_layout(
            (f[0], f[1], f[2], f[3]),
            (s[0], s[1], s[2]),
            (r[0], r[1]),
            VIEW_GAP,
        );
        let got = json!({"scale": t.scale, "iso_scale": t.iso_scale, "base": [t.base.0, t.base.1],
                         "below": [t.below.0, t.below.1], "side": [t.side.0, t.side.1], "iso": [t.iso.0, t.iso.1]});
        layouts += 1;
        if let Some(d) = first_difference(&got, &c[1], &format!("layout {:?}", c[0]), 1e-9) {
            wrong.push(d);
        }
    }
    assert_eq!(layouts, 72);
    for c in n["sheet_extent"].as_array().unwrap() {
        let custom = c[0][2]
            .as_array()
            .map(|a| a.iter().map(|x| x.as_f64().unwrap()).collect::<Vec<_>>());
        let (w, h) = sheet_extent(
            c[0][0].as_str().unwrap(),
            c[0][1].as_str().unwrap(),
            custom.as_deref(),
        );
        if let Some(d) =
            first_difference(&json!([w, h]), &c[1], &format!("extent {:?}", c[0]), 1e-12)
        {
            wrong.push(d);
        }
    }
    for c in n["hatch_for_material"].as_array().unwrap() {
        let got = hatch_for_material(c[0].as_str().unwrap());
        if got != c[1].as_str().unwrap() {
            wrong.push(format!("hatch_for_material({}): {got:?} vs {}", c[0], c[1]));
        }
    }
    let patterns: Map<String, Value> = hatch_patterns()
        .iter()
        .map(|(k, h)| (k.clone(), h.to_json()))
        .collect();
    wrong.extend(first_difference(
        &Value::Object(patterns),
        &n["hatch_patterns"],
        "patterns",
        1e-12,
    ));
    for c in n["hatch_from_dict"].as_array().unwrap() {
        wrong.extend(first_difference(
            &Hatch::from_json(&c[0]).to_json(),
            &c[1],
            &format!("hatch {}", c[0]),
            1e-12,
        ));
    }
    wrong.extend(first_difference(
        &standard_title_block().to_json(),
        &n["standard_title_block"],
        "title block",
        1e-12,
    ));
    let styles: Map<String, Value> = default_styles()
        .iter()
        .map(|(k, s)| (k.clone(), s.to_json()))
        .collect();
    wrong.extend(first_difference(
        &Value::Object(styles),
        &n["default_styles"],
        "styles",
        1e-12,
    ));

    let (mut made, mut empty) = (0, 0);
    for c in n["hatch_lines"].as_array().unwrap() {
        let loops: Vec<Vec<(f64, f64)>> = c["loops"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| {
                l.as_array()
                    .unwrap()
                    .iter()
                    .map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap()))
                    .collect()
            })
            .collect();
        let h = &c["hatch"];
        let pattern = Hatch::new(
            h["name"].as_str().unwrap(),
            &nums(&h["angles"]),
            h["spacing"].as_f64().unwrap(),
            h["solid"].as_bool().unwrap(),
        );
        let got = hatch_lines(&loops, &pattern);
        let got = Value::Array(
            got.iter()
                .map(|(a, b)| json!([[a.0, a.1], [b.0, b.1]]))
                .collect(),
        );
        let name = format!("hatch {} {}", c["case"], c["pattern"]);
        made += c["lines"].as_array().unwrap().len();
        empty += usize::from(c["lines"].as_array().unwrap().is_empty());
        wrong.extend(first_difference(&got, &c["lines"], &name, 1e-9));
    }
    assert!(
        made > 3000 && empty >= 20,
        "{made} lines, {empty} cases without"
    );
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(20)].join("\n")
    );
}
