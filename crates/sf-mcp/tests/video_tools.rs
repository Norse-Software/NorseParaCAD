#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The video commands as MCP tools: listed with schemas and examples, kept out of a read-only
//! server (the one that writes a file), and a dry run through the real server.

mod common;

use common::{Client, scratch};
use serde_json::json;

const TOOLS: &[&str] = &[
    "video_encoders",
    "video_plan",
    "video_encode",
    "video_probe",
    "video_edit_plan",
    "video_edit_render",
    "video_edit_split",
    "video_thumbnail",
    "video_publish_preset",
    "video_description",
];

#[test]
fn the_video_commands_are_tools_with_schemas_and_encode_writes_a_file() {
    let mut c = Client::start(&[]);
    let names = c.tool_names();
    for t in TOOLS {
        assert!(names.contains(&(*t).to_owned()), "{t} is not listed");
    }
    assert_eq!(
        names.iter().filter(|n| n.starts_with("video_")).count(),
        TOOLS.len()
    );
    let listed = c.ok("commands_list", json!({}));
    let specs = listed["commands"].as_array().unwrap();
    for t in TOOLS {
        let name = t.replacen('_', ".", 1);
        let spec = specs.iter().find(|s| s["name"] == json!(name)).unwrap();
        assert!(
            spec["description"].as_str().unwrap().contains("Example: {"),
            "{name} has no example"
        );
        assert!(spec["input_schema"].is_object());
    }
    let find = |n: &str| specs.iter().find(|s| s["name"] == n).unwrap();
    assert_eq!(find("video.encode")["writes_files"], json!(true));
    assert_eq!(find("video.encode")["kind"], "session");
    assert_eq!(find("video.plan")["writes_files"], json!(false));
    assert_eq!(find("video.edit_render")["writes_files"], json!(true));
    assert_eq!(find("video.edit_render")["kind"], "session");
    assert_eq!(find("video.edit_plan")["writes_files"], json!(false));
    assert_eq!(find("video.edit_split")["writes_files"], json!(false));
    let props = &find("video.encode")["input_schema"]["properties"];
    for p in [
        "frames_dir",
        "output",
        "codec",
        "crf",
        "bitrate_kbps",
        "audio",
        "fallback",
        "overwrite",
    ] {
        assert!(props[p].is_object(), "{p}");
    }
    assert!(c.finish().success());
}

#[test]
fn a_read_only_server_does_not_encode() {
    let mut c = Client::start(&["--read-only"]);
    let names = c.tool_names();
    for t in ["video_encoders", "video_plan", "video_probe"] {
        assert!(names.contains(&t.to_owned()), "{t}");
    }
    assert!(!names.contains(&"video_encode".to_owned()));
    c.finish();
}

#[test]
fn an_agent_gets_the_command_line_from_a_dry_run() {
    let dir = scratch("video-plan");
    let frames = dir.join("shots");
    std::fs::create_dir_all(&frames).unwrap();
    for k in 1..=4 {
        std::fs::write(frames.join(format!("frame_{k:04}.png")), b"").unwrap();
    }
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let r = c.ok(
        "video_plan",
        json!({"frames_dir": "shots", "output": "film.webm", "fps": 24}),
    );
    assert_eq!(r["encoder"], "libvpx-vp9");
    assert_eq!(r["frames"], 4);
    let line = r["command"].as_str().unwrap();
    assert!(line.contains("-framerate 24"), "{line}");
    assert!(line.ends_with("film.webm"), "{line}");
    // nothing was written
    assert!(!dir.join("film.webm").exists());
    // and a refusal is explained
    let e = c.err(
        "video_plan",
        json!({"frames_dir": "shots", "output": "film.webm", "codec": "h264"}),
    );
    assert!(e.to_string().contains("cannot go into a .webm file"), "{e}");
    assert!(c.finish().success());
}
