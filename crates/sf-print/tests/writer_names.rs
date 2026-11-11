#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The program's own writer word in a print recipe, and the names an exported 3MF file carries
//! (the `Application` of a plain file, the `paracad:` metadata and its namespace).

mod common;

use common::Rig;
use serde_json::json;
use sf_print::model::Writer;
use sf_print::threemf;

#[test]
fn the_writer_word_is_read_and_written() {
    let w: Writer = serde_json::from_value(json!("norse_paracad")).unwrap();
    assert_eq!(w, Writer::NorseParacad);
    // and it is written with the new word
    assert_eq!(
        serde_json::to_value(Writer::NorseParacad).unwrap(),
        json!("norse_paracad")
    );
    assert_eq!(Writer::NorseParacad.as_str(), "norse_paracad");
    assert_eq!(Writer::NorseParacad.as_str(), sf_core::names::PRINT_WRITER);
    // another word is refused
    assert!(serde_json::from_value::<Writer>(json!("norse-paracad")).is_err());
    assert!(serde_json::from_value::<Writer>(json!("paracad")).is_err());
}

#[test]
fn the_command_takes_the_word_and_answers_with_it() {
    let mut rig = Rig::new("writer-word");
    rig.boxed(10.0, 20.0, 30.0);
    rig.ok("print.create", json!({}));
    let o = rig.ok("print.set_options", json!({"writer": "norse_paracad"}));
    assert_eq!(o["writer"], json!("norse_paracad"));
    assert_eq!(
        rig.ok("print.get", json!({}))["writer"],
        json!("norse_paracad")
    );
}

#[test]
fn an_exported_file_names_the_program() {
    let mut rig = Rig::new("writer-export");
    rig.boxed(10.0, 20.0, 30.0);
    rig.ok("print.create", json!({}));
    rig.ok(
        "print.export",
        json!({"path": "plain.3mf", "writer": "norse_paracad"}),
    );
    let bytes = std::fs::read(rig.dir.join("plain.3mf")).unwrap();
    let back = threemf::read(&bytes).unwrap();
    let meta = |name: &str| {
        back.metadata
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
    };
    let version = format!("Norse ParaCAD {} alpha", env!("CARGO_PKG_VERSION"));
    assert_eq!(meta("Application").as_deref(), Some(version.as_str()));
    assert_eq!(meta("paracad:writer").as_deref(), Some(version.as_str()));
    assert_eq!(threemf::PARACAD_NS, "urn:norseparacad:print:2026");
    // every part of the package, unpacked: the namespace is declared
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut all = String::new();
    for i in 0..zip.len() {
        let mut part = zip.by_index(i).unwrap();
        let mut text = String::new();
        std::io::Read::read_to_string(&mut part, &mut text).unwrap();
        all.push_str(&text.to_lowercase());
    }
    assert!(all.contains("xmlns:paracad=\"urn:norseparacad:print:2026\""));
}
