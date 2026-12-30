#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The user's own catalogue through its commands: an entry made from an open part (a box of
//! w x d x h), variants with supplier data, CSV out and in, and variants placed in an assembly.
//! Every volume is worked out here from the table (w x d x h), not by the code under test.

use std::path::PathBuf;
use std::rc::Rc;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4
}

fn registry() -> CommandRegistry {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    r
}

struct T {
    r: Rc<CommandRegistry>,
    s: Session,
    dir: PathBuf,
}

impl T {
    fn new(name: &str) -> T {
        let dir = std::env::temp_dir().join(format!("sf-owncat-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let r = Rc::new(registry());
        let mut s = Session::new();
        s.project_dir = Some(dir.clone());
        s.attach_registry(r.clone());
        T { r, s, dir }
    }

    fn run(&mut self, name: &str, args: Value) -> Value {
        self.r.call(&mut self.s, name, args).0
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.run(name, args);
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }

    fn code(&mut self, name: &str, args: Value) -> String {
        let v = self.run(name, args);
        assert_eq!(v["ok"], json!(false), "{name}: {v}");
        v["error"]["code"].as_str().unwrap().to_owned()
    }

    /// A box w x d x h with the parameters 20, 10, 5, open and active.
    fn block(&mut self) {
        self.ok("part.new", json!({}));
        for (n, v) in [("w", 20), ("d", 10), ("h", 5)] {
            self.ok("param.set", json!({"name": n, "expression": v}));
        }
        self.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": "w", "b": "d", "c": "h"}),
        );
    }

    fn entry(&mut self, name: &str) -> Value {
        let l = self.ok("catalog.own_list", json!({}));
        l["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["name"] == name)
            .cloned()
            .unwrap_or(Value::Null)
    }
}

fn row<'a>(entry: &'a Value, name: &str) -> &'a Value {
    entry["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == name)
        .unwrap()
}

#[test]
fn an_entry_made_from_the_open_part_has_its_parameters_as_columns_and_is_kept_in_the_project() {
    let mut t = T::new("create");
    t.block();
    let e = t.ok(
        "catalog.own_create",
        json!({"name": "Block", "group": "Spacers", "currency": "EUR"}),
    );
    // every parameter written as a plain number is a column; one row, the part as it is
    assert_eq!(e["columns"], json!(["w", "d", "h"]));
    assert_eq!(
        e["properties"],
        json!(["Vendor", "ArticleNumber", "Cost", "Mass"])
    );
    assert_eq!(
        e["rows"],
        json!([{"name": "Default", "values": {"w": "20", "d": "10", "h": "5"}, "properties": {}}])
    );
    let folder = t.dir.join("catalogue").join("block");
    assert!(folder.join("entry.json").exists());
    assert!(folder.join("part.sforge").exists());
    assert_eq!(
        t.code("catalog.own_create", json!({"name": "Block"})),
        "name_taken"
    );
    assert_eq!(
        t.code(
            "catalog.own_create",
            json!({"name": "Other", "columns": ["nope"]})
        ),
        "unknown_parameter"
    );
    // a part with a family table brings its rows
    t.ok(
        "part.family_set",
        json!({"columns": ["w"], "rows": [{"name": "narrow", "values": {"w": 8}}, {"name": "wide", "values": {"w": 80}}]}),
    );
    let f = t.ok("catalog.own_create", json!({"name": "Block family"}));
    assert_eq!(f["columns"], json!(["w"]));
    let names: Vec<&str> = f["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["narrow", "wide"]);
    // the user's catalogue is somewhere else
    let user = t.dir.join("user-catalogue");
    sf_catalog::own::set_user_folder(Some(user.clone()));
    t.ok(
        "catalog.own_create",
        json!({"name": "Mine", "scope": "user"}),
    );
    sf_catalog::own::set_user_folder(None);
    assert!(user.join("mine").join("entry.json").exists());
}

#[test]
fn variants_placed_in_an_assembly_have_the_size_of_their_row_and_the_supplier_data_as_properties() {
    let mut t = T::new("insert");
    t.block();
    t.ok(
        "catalog.own_create",
        json!({"name": "Block", "currency": "EUR"}),
    );
    t.ok(
        "catalog.own_set_row",
        json!({"entry": "Block", "variant": "B-40", "values": {"w": 40},
               "properties": {"Vendor": "Example Ltd", "ArticleNumber": "B40-123", "Cost": 2.5, "Mass": "0,0157"}}),
    );
    // a cell can be an expression over the other parameters: h = 3 w = 60
    t.ok(
        "catalog.own_set_row",
        json!({"entry": "Block", "variant": "B-tall", "values": {"h": "w * 3"},
               "properties": {"ArticleNumber": "BT-1", "Colour": "red"}}),
    );
    // a cell the part cannot work out is refused, and nothing is changed
    assert_eq!(
        t.code(
            "catalog.own_set_row",
            json!({"entry": "Block", "variant": "B-bad", "values": {"h": "nowhere * 2"}})
        ),
        "invalid_input"
    );
    let e = t.entry("Block");
    assert_eq!(e["rows"].as_array().unwrap().len(), 3);
    assert_eq!(
        e["properties"],
        json!(["Vendor", "ArticleNumber", "Cost", "Mass", "Colour"])
    );
    assert_eq!(row(&e, "B-40")["properties"]["Mass"], "0.0157");

    t.ok("assembly.new", json!({}));
    let placed = t.ok(
        "catalog.own_insert",
        json!({"entry": "Block", "variant": "B-40"}),
    );
    assert_eq!(placed["variant"], "B-40");
    t.ok(
        "catalog.own_insert",
        json!({"entry": "Block", "variant": "B-tall", "position": [100, 0, 0]}),
    );
    // the same variant again uses its file again
    t.ok(
        "catalog.own_insert",
        json!({"entry": "Block", "variant": "B-40", "position": [200, 0, 0]}),
    );
    let m = t.ok("assembly.measure", json!({}));
    let parts = m["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 3);
    for (name, w, d, h) in [
        ("Block B-40:1", 40.0, 10.0, 5.0),
        ("Block B-tall:1", 20.0, 10.0, 60.0),
        ("Block B-40:2", 40.0, 10.0, 5.0),
    ] {
        let p = parts
            .iter()
            .find(|p| p["occurrence"] == name)
            .unwrap_or_else(|| panic!("{name} in {m}"));
        assert!(
            near(p["volume"].as_f64().unwrap(), w * d * h),
            "{name}: {p}"
        );
    }
    // the file of a placed variant: its properties are the row's, with their units
    let file = t.dir.join("catalogue-parts").join("Block B-40.sforge");
    let doc = sf_io::sforge::read(&file, None).unwrap();
    let props = &doc.model["properties"];
    assert_eq!(props["Vendor"], "Example Ltd");
    assert_eq!(props["ArticleNumber"], "B40-123");
    assert_eq!(props["Title"], "Block B-40");
    let p = sf_core::properties::Properties::from_model(&doc.model);
    let cost = p.property("Cost").unwrap();
    assert_eq!((cost.value.as_str(), cost.unit.as_str()), ("2.5", "EUR"));
    let mass = p.property("Mass").unwrap();
    assert_eq!((mass.value.as_str(), mass.unit.as_str()), ("0.0157", "kg"));
    assert!(doc.model.get("family").is_none());
    assert_eq!(doc.model["catalogue_source"]["variant"], "B-40");
    let tall = sf_io::sforge::read(
        &t.dir.join("catalogue-parts").join("Block B-tall.sforge"),
        None,
    )
    .unwrap();
    assert_eq!(tall.model["properties"]["Colour"], "red");
    assert!(tall.model["properties"].get("Vendor").is_none());
    // a file of the same name that is not this variant is not written over
    std::fs::copy(
        &file,
        t.dir.join("catalogue-parts").join("Block Default.sforge"),
    )
    .unwrap();
    assert_eq!(
        t.code(
            "catalog.own_insert",
            json!({"entry": "Block", "variant": "Default"})
        ),
        "name_taken"
    );
    assert_eq!(
        t.code(
            "catalog.own_insert",
            json!({"entry": "Block", "variant": "none"})
        ),
        "unknown_variant"
    );
    assert_eq!(
        t.code(
            "catalog.own_insert",
            json!({"entry": "Nothing", "variant": "B-40"})
        ),
        "unknown_entry"
    );
    // undo takes the last placement back out
    t.ok("session.undo", json!({}));
    let m = t.ok("assembly.measure", json!({}));
    assert_eq!(m["parts"].as_array().unwrap().len(), 2);
}

#[test]
fn the_table_goes_out_as_csv_and_comes_back_changed_from_a_spreadsheet() {
    let mut t = T::new("csv");
    t.block();
    t.ok(
        "catalog.own_create",
        json!({"name": "Block", "currency": "NOK"}),
    );
    t.ok(
        "catalog.own_set_row",
        json!({"entry": "Block", "variant": "B-40", "values": {"w": 40}, "properties": {"Vendor": "Example, Ltd", "Cost": 12}}),
    );
    let out = t.ok(
        "catalog.own_export_csv",
        json!({"entry": "Block", "path": "block.csv"}),
    );
    assert_eq!(out["rows"], 2);
    let text = std::fs::read_to_string(t.dir.join("block.csv")).unwrap();
    assert_eq!(
        text,
        "Variant,w,d,h,Vendor,ArticleNumber,Cost,Mass\r\nDefault,20,10,5,,,,\r\nB-40,40,,,\"Example, Ltd\",,12,\r\n"
    );
    // as edited in a spreadsheet set to decimal commas: semicolons, a new row, a changed cost,
    // a new parameter column (the part's `d` is already one) and a new property column
    std::fs::write(
        t.dir.join("edited.csv"),
        "Variant;w;h;Cost;Url\nB-40;40;;13,5;https://example.com/b40\nB-50;50;7,5;;\n",
    )
    .unwrap();
    let r = t.ok(
        "catalog.own_import_csv",
        json!({"entry": "Block", "path": "edited.csv"}),
    );
    assert_eq!(r["added"], json!(["B-50"]));
    assert_eq!(r["changed"], json!(["B-40"]));
    assert_eq!(r["new_properties"], json!(["Url"]));
    let e = t.entry("Block");
    assert_eq!(row(&e, "B-40")["properties"]["Cost"], "13.5");
    assert_eq!(row(&e, "B-40")["properties"]["Vendor"], "Example, Ltd");
    assert_eq!(row(&e, "B-50")["values"], json!({"w": "50", "h": "7.5"}));
    // B-50 placed: 50 x 10 x 7.5
    t.ok("assembly.new", json!({}));
    t.ok(
        "catalog.own_insert",
        json!({"entry": "Block", "variant": "B-50"}),
    );
    let m = t.ok("assembly.measure", json!({}));
    assert!(near(
        m["parts"][0]["volume"].as_f64().unwrap(),
        50.0 * 10.0 * 7.5
    ));
    // a file with a cell the part cannot work out changes nothing
    std::fs::write(t.dir.join("bad.csv"), "Variant,w\nB-40,40 +\n").unwrap();
    assert_eq!(
        t.code(
            "catalog.own_import_csv",
            json!({"entry": "Block", "path": "bad.csv"})
        ),
        "invalid_input"
    );
    assert_eq!(t.entry("Block"), e);
    // replace: the file's rows are the rows
    t.ok(
        "catalog.own_import_csv",
        json!({"entry": "Block", "path": "edited.csv", "replace": true}),
    );
    let names: Vec<Value> = t.entry("Block")["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].clone())
        .collect();
    assert_eq!(names, [json!("B-40"), json!("B-50")]);
}

#[test]
fn an_entry_is_edited_renamed_and_deleted() {
    let mut t = T::new("edit");
    t.block();
    t.ok("catalog.own_create", json!({"name": "Block"}));
    t.ok(
        "catalog.own_set_row",
        json!({"entry": "Block", "variant": "B-40", "values": {"w": 40, "h": 9}, "properties": {"Vendor": "X"}}),
    );
    let e = t.ok(
        "catalog.own_edit",
        json!({"entry": "Block", "rename": "Spacer block", "columns": ["w"], "properties": ["ArticleNumber"], "description": "steel"}),
    );
    assert_eq!(e["name"], "Spacer block");
    assert_eq!(row(&e, "B-40")["values"], json!({"w": "40"}));
    assert_eq!(row(&e, "B-40")["properties"], json!({}));
    assert!(
        t.dir
            .join("catalogue")
            .join("spacer-block")
            .join("part.sforge")
            .exists()
    );
    assert!(!t.dir.join("catalogue").join("block").exists());
    assert_eq!(
        t.code(
            "catalog.own_edit",
            json!({"entry": "Spacer block", "columns": ["zz"]})
        ),
        "unknown_parameter"
    );
    t.ok(
        "catalog.own_set_row",
        json!({"entry": "Spacer block", "variant": "B-40", "rename": "B-41"}),
    );
    t.ok(
        "catalog.own_delete_row",
        json!({"entry": "Spacer block", "variant": "Default"}),
    );
    let e = t.entry("Spacer block");
    assert_eq!(e["rows"].as_array().unwrap().len(), 1);
    assert_eq!(e["rows"][0]["name"], "B-41");
    t.ok("catalog.own_delete", json!({"entry": "Spacer block"}));
    assert!(t.entry("Spacer block").is_null());
    assert!(!t.dir.join("catalogue").join("spacer-block").exists());
}

#[test]
fn the_parts_list_shows_the_supplier_data_of_the_placed_variants() {
    let mut t = T::new("bom");
    t.block();
    t.ok(
        "catalog.own_create",
        json!({"name": "Block", "currency": "EUR"}),
    );
    t.ok(
        "catalog.own_set_row",
        json!({"entry": "Block", "variant": "B-40", "values": {"w": 40},
               "properties": {"Vendor": "Example Ltd", "ArticleNumber": "B40-123", "Cost": 2.5}}),
    );
    t.ok(
        "catalog.own_set_row",
        json!({"entry": "Block", "variant": "B-50", "values": {"w": 50},
               "properties": {"Vendor": "Other Ltd", "ArticleNumber": "B50-9"}}),
    );
    t.ok("assembly.new", json!({}));
    // B-40 twice, B-50 once: two lines, 2 and 1
    for (v, x) in [("B-40", 0), ("B-50", 100), ("B-40", 200)] {
        t.ok(
            "catalog.own_insert",
            json!({"entry": "Block", "variant": v, "position": [x, 0, 0]}),
        );
    }
    let b = t.ok("assembly.bom_table", json!({}));
    let rows = b["rows"].as_array().unwrap();
    let line = |article: &str| {
        rows.iter()
            .find(|r| r["properties"]["ArticleNumber"] == article)
            .unwrap_or_else(|| panic!("{article} in {b}"))
            .clone()
    };
    let b40 = line("B40-123");
    assert_eq!(b40["quantity"], 2);
    assert_eq!(b40["properties"]["Vendor"], "Example Ltd");
    assert!(
        b40["properties"]["Cost"]
            .as_str()
            .unwrap()
            .starts_with("2.5"),
        "{b40}"
    );
    let b50 = line("B50-9");
    assert_eq!(b50["quantity"], 1);
    assert_eq!(b50["properties"]["Vendor"], "Other Ltd");
    // the supplier columns are columns of the list
    let ids: Vec<&str> = b["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    for c in ["Vendor", "ArticleNumber"] {
        assert!(ids.contains(&c), "{c} in {ids:?}");
    }
}
