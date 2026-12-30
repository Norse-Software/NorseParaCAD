#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What Settings > Agent and menus gives to paste into an AI program: the MCP settings as JSON,
//! the one line for Claude Code, and the bare command. The oracles are a JSON parser and the
//! shell's own quoting rules, not the code under test.

use sf_gui::settingsui::{claude_code_command, mcp_json};

#[test]
fn the_mcp_settings_are_valid_json_with_the_command_and_its_argument() {
    for exe in [
        "/home/a/Apps/NorseParaCAD-26.11.1-alpha-x86_64.AppImage",
        "/home/a b/with \"quotes\"/norseparacad",
        "C:\\odd\\back\\slash",
    ] {
        let v: serde_json::Value = serde_json::from_str(&mcp_json(exe)).expect("valid JSON");
        let s = &v["mcpServers"]["norseparacad"];
        assert_eq!(s["command"], exe);
        assert_eq!(s["args"], serde_json::json!(["--mcp-stdio"]));
    }
}

#[test]
fn the_claude_code_line_quotes_the_path_for_a_shell() {
    let line = claude_code_command("/home/a b/it's/norseparacad");
    assert_eq!(
        line,
        "claude mcp add norseparacad -- '/home/a b/it'\\''s/norseparacad' --mcp-stdio"
    );
    assert!(claude_code_command("/x/p").ends_with("'/x/p' --mcp-stdio"));
}

#[test]
fn the_fixed_link_is_made_followed_and_never_replaces_a_real_file() {
    use sf_gui::agentlink::ensure_at;
    let d = std::env::temp_dir().join(format!("sf-link-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let (a, b) = (
        d.join("NorseParaCAD-1.AppImage"),
        d.join("NorseParaCAD-2.AppImage"),
    );
    std::fs::write(&a, "a").unwrap();
    std::fs::write(&b, "b").unwrap();
    let link = d.join("bin/norseparacad");
    ensure_at(&link, &a).unwrap();
    assert_eq!(std::fs::read_link(&link).unwrap(), a);
    ensure_at(&link, &a).unwrap();
    ensure_at(&link, &b).unwrap();
    assert_eq!(
        std::fs::read_to_string(&link).unwrap(),
        "b",
        "followed to the new file"
    );
    let own = d.join("bin/own");
    std::fs::write(&own, "mine").unwrap();
    assert!(ensure_at(&own, &a).is_err());
    assert_eq!(std::fs::read_to_string(&own).unwrap(), "mine");
    let _ = std::fs::remove_dir_all(&d);
}
