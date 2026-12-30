#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Publishing presets, chapters and the description text (F15.3): the texts are compared whole,
//! written out by hand, and the sidecar file is read back.

mod common;

use common::{real_frames, scratch};
use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::model::{DocKind, Document};
use sf_core::params::ParameterTable;
use sf_core::session::Session;
use sf_video::publish::{
    Chapter, PRESETS, TimeInput, check_chapters, description_path, parse_time, sidecar_path,
    timestamp,
};
use std::path::{Path, PathBuf};
use std::rc::Rc;

struct Rig {
    r: Rc<CommandRegistry>,
    s: Session,
    dir: PathBuf,
}

fn rig(label: &str) -> Rig {
    let dir = scratch(label);
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_video::commands::register(&mut r);
    let r = Rc::new(r);
    let mut s = Session::new();
    s.project_dir = Some(dir.clone());
    s.attach_registry(Rc::clone(&r));
    Rig { r, s, dir }
}

impl Rig {
    fn call(&mut self, name: &str, args: Value) -> Value {
        self.r.call(&mut self.s, name, args).0
    }
    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.call(name, args);
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }
    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.dir.join(rel)).unwrap()
    }
    /// A part named "Gearbox" (by its Title), changed 20 Dec 2026, with two parameters.
    fn gearbox(&mut self) {
        let mut d = Document::new(DocKind::Part);
        let mut t = ParameterTable::new();
        t.add("length", "120", "mm", "").unwrap();
        t.add("ratio", "7 / 2", "", "").unwrap();
        t.evaluate_all();
        d.set_parameters(&t);
        d.model
            .insert("properties".to_owned(), json!({"Title": "Gearbox"}));
        d.modified = "2026-12-20T09:30:00Z".to_owned();
        let path = self.dir.join("other-name.npc");
        self.s.add_document(d, Some(path));
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn ch(start: Value, title: &str) -> Chapter {
    Chapter {
        start: serde_json::from_value::<TimeInput>(start).unwrap(),
        title: title.to_owned(),
    }
}

#[test]
fn times_are_written_and_read_as_sites_show_them() {
    assert_eq!(timestamp(0.0), "0:00");
    assert_eq!(timestamp(59.9), "0:59");
    assert_eq!(timestamp(75.0), "1:15");
    assert_eq!(timestamp(600.0), "10:00");
    // 3725 = 1 h, 2 min, 5 s
    assert_eq!(timestamp(3725.0), "1:02:05");
    assert_eq!(parse_time("1:15").unwrap(), 75.0);
    assert_eq!(parse_time("0:01:15").unwrap(), 75.0);
    assert_eq!(parse_time("1:02:05").unwrap(), 3725.0);
    assert_eq!(parse_time("12.5").unwrap(), 12.5);
    assert!(parse_time("1:75").is_err());
    assert!(parse_time("a:10").is_err());
    assert!(parse_time("1:2:3:4").is_err());
}

#[test]
fn chapters_are_checked_as_video_sites_need_them() {
    let good = [
        ch(json!(0), "Intro"),
        ch(json!("0:12"), "Parts"),
        ch(json!(30), "Assembly"),
    ];
    let (list, warn) = check_chapters(&good, Some(45.0)).unwrap();
    assert!(warn.is_empty(), "{warn:?}");
    assert_eq!(list[1].start_s, 12.0);
    // first at 5, two chapters, A only 3 s and B 8 s to the end at 16 s
    let bad = [ch(json!(5), "A"), ch(json!(8), "B")];
    let (_, warn) = check_chapters(&bad, Some(16.0)).unwrap();
    assert_eq!(
        warn,
        vec![
            "The first chapter does not start at 0:00; most video sites then show no chapters."
                .to_owned(),
            "There are 2 chapters; most video sites show chapters only from three.".to_owned(),
            "The chapter \"A\" is 3 seconds long; most video sites need at least 10.".to_owned(),
            "The chapter \"B\" is 8 seconds long; most video sites need at least 10.".to_owned(),
        ]
    );
    // out of order, no title, past the end
    assert!(check_chapters(&[ch(json!(10), "A"), ch(json!(10), "B")], None).is_err());
    assert!(check_chapters(&[ch(json!(0), " ")], None).is_err());
    assert!(check_chapters(&[ch(json!(0), "A"), ch(json!(50), "B")], Some(40.0)).is_err());
}

#[test]
fn the_description_is_made_from_the_project() {
    let mut r = rig("pub-desc");
    r.gearbox();
    let v = r.ok(
        "video.description",
        json!({
            "video": "film.mp4",
            "summary": "A two-stage reduction.",
            "chapters": [
                {"start": 0, "title": "Intro"},
                {"start": "0:12", "title": "Parts"},
                {"start": 65, "title": "Assembly"}
            ]
        }),
    );
    // the title from the Title property (not the file name), the date from the change time,
    // the parameters as name = value unit (7 / 2 = 3.5, no unit)
    let expected = "Gearbox\n\
                    \n\
                    A two-stage reduction.\n\
                    \n\
                    Date: 2026-12-20\n\
                    \n\
                    Chapters:\n\
                    0:00 Intro\n\
                    0:12 Parts\n\
                    1:05 Assembly\n\
                    \n\
                    Parameters:\n\
                    length = 120 mm\n\
                    ratio = 3.5\n\
                    \n\
                    Made with Norse ParaCAD.\n";
    assert_eq!(v["text"], json!(expected));
    assert_eq!(v["characters"], json!(expected.chars().count()));
    assert_eq!(
        v["chapters"],
        json!(["0:00 Intro", "0:12 Parts", "1:05 Assembly"])
    );
    // the files next to the film
    assert_eq!(r.read("film.description.txt"), expected);
    let side: Value = serde_json::from_str(&r.read("film.publish.json")).unwrap();
    assert_eq!(side["format"], json!("NORSEPARACAD-PUBLISH"));
    assert_eq!(side["video"], json!("film.mp4"));
    assert_eq!(side["title"], json!("Gearbox"));
    assert_eq!(side["description"], json!(expected));
    assert_eq!(
        side["chapters"],
        json!([
            {"start_s": 0.0, "title": "Intro"},
            {"start_s": 12.0, "title": "Parts"},
            {"start_s": 65.0, "title": "Assembly"}
        ])
    );
    // again without chapters: they come from the sidecar; a given parts list, no parameters,
    // no credit, another title and no date
    let v = r.ok(
        "video.description",
        json!({
            "video": "film.mp4",
            "title": "Gearbox, take two",
            "date": "",
            "parts": [{"name": "Bolt M6", "quantity": 4}, {"name": "Housing"}],
            "include_parameters": false,
            "credit": false
        }),
    );
    let expected = "Gearbox, take two\n\
                    \n\
                    Chapters:\n\
                    0:00 Intro\n\
                    0:12 Parts\n\
                    1:05 Assembly\n\
                    \n\
                    Parts:\n\
                    4 x Bolt M6\n\
                    1 x Housing\n";
    assert_eq!(v["text"], json!(expected));
    assert_eq!(r.read("film.description.txt"), expected);
}

#[test]
fn the_description_without_a_document_or_film() {
    let mut r = rig("pub-desc-bare");
    // no title and no document: refused
    let v = r.call("video.description", json!({}));
    assert_eq!(v["ok"], json!(false), "{v}");
    // only a title: the title and the credit, and nothing written
    let v = r.ok("video.description", json!({"title": "Clamp"}));
    assert_eq!(v["text"], json!("Clamp\n\nMade with Norse ParaCAD.\n"));
    assert_eq!(v["files"], json!(null));
    // writing needs a film
    let v = r.call(
        "video.description",
        json!({"title": "Clamp", "write": true}),
    );
    assert_eq!(v["ok"], json!(false), "{v}");
    // a bad date and short chapters give an error and warnings
    let v = r.call(
        "video.description",
        json!({"title": "Clamp", "date": "20.12.2026"}),
    );
    assert_eq!(v["ok"], json!(false), "{v}");
    let v = r.call(
        "video.description",
        json!({"title": "Clamp", "chapters": [{"start": 0, "title": "All"}]}),
    );
    assert_eq!(v["ok"], json!(true), "{v}");
    assert!(!v["warnings"].as_array().unwrap().is_empty(), "{v}");
}

#[test]
fn presets_are_listed_set_and_read_back_from_the_sidecar() {
    let mut r = rig("pub-preset");
    let v = r.ok("video.publish_preset", json!({"action": "list"}));
    let names: Vec<&str> = v["presets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names.len(), PRESETS.len());
    assert!(names.contains(&"web_1080p30") && names.contains(&"vertical_1080x1920"));
    for p in PRESETS {
        assert!(p.width % 2 == 0 && p.height % 2 == 0, "{}", p.name);
    }
    let v = r.ok(
        "video.publish_preset",
        json!({"action": "set", "preset": "web_1080p60", "video": "film.mp4",
               "video_kbps": 15000}),
    );
    assert_eq!(
        v["encode_options"],
        json!({"width": 1920, "height": 1080, "output_fps": 60.0, "codec": "h264",
               "bitrate_kbps": 15000})
    );
    let side: Value = serde_json::from_str(&r.read("film.publish.json")).unwrap();
    assert_eq!(side["settings"]["preset"], json!("web_1080p60"));
    assert_eq!(side["settings"]["video_kbps"], json!(15000));
    assert_eq!(side["settings"]["audio_kbps"], json!(192));
    assert_eq!(side["settings"]["thumbnail_width"], json!(1280));
    // a description afterwards keeps the settings in the same file
    r.ok(
        "video.description",
        json!({"video": "film.mp4", "title": "Gearbox"}),
    );
    let v = r.ok(
        "video.publish_preset",
        json!({"action": "get", "video": "film.mp4"}),
    );
    assert_eq!(v["settings"]["preset"], json!("web_1080p60"));
    assert_eq!(v["settings"]["fps"], json!(60.0));
    // and the session remembers the last set
    let v = r.ok("video.publish_preset", json!({"action": "get"}));
    assert_eq!(v["settings"]["video_kbps"], json!(15000));
    // refused: unknown preset, odd width, fps out of range, an unknown codec
    for bad in [
        json!({"action": "set", "preset": "nope"}),
        json!({"action": "set", "preset": "web_720p30", "width": 1281}),
        json!({"action": "set", "preset": "web_720p30", "fps": 500}),
        json!({"action": "set", "preset": "web_720p30", "codec": "gif"}),
        json!({"action": "set"}),
    ] {
        let v = r.call("video.publish_preset", bad.clone());
        assert_eq!(v["ok"], json!(false), "{bad}: {v}");
    }
    // a film with no sidecar has no settings
    let v = r.ok(
        "video.publish_preset",
        json!({"action": "get", "video": "other.mp4"}),
    );
    assert_eq!(v["settings"], json!(null));
}

#[test]
fn the_encode_options_are_accepted_by_video_plan() {
    let mut r = rig("pub-plan");
    real_frames(&r.dir, 4, 32, 18);
    let v = r.ok(
        "video.publish_preset",
        json!({"action": "set", "preset": "web_720p30"}),
    );
    let mut args = v["encode_options"].clone();
    args["frames_dir"] = json!("frames");
    args["output"] = json!("film.mp4");
    args["fps"] = json!(30);
    let plan = r.ok("video.plan", args);
    assert_eq!(plan["size"], json!([1280, 720]));
    let cmd = plan["command"].as_str().unwrap();
    assert!(cmd.contains("5000k"), "{cmd}");
}

#[test]
fn sidecar_names_sit_next_to_the_film() {
    let v = Path::new("/p/films/gear.mp4");
    assert_eq!(sidecar_path(v), Path::new("/p/films/gear.publish.json"));
    assert_eq!(
        description_path(v),
        Path::new("/p/films/gear.description.txt")
    );
}
