#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `example.list` and `example.open` through the real server: listed with the right hints, the
//! hinge written inside the project and nowhere else, and a read-only server writes nothing.

mod common;

use common::{Client, scratch};
use serde_json::json;

#[test]
fn an_agent_lists_the_examples_and_opens_a_copy_in_its_project() {
    let project = scratch("examples");
    let p = project.display().to_string();
    let mut c = Client::start(&["--project", &p]);
    let v = c.request("tools/list", json!({}));
    let tools = v["result"]["tools"].as_array().unwrap();
    let find = |n: &str| tools.iter().find(|t| t["name"] == n).cloned().expect(n);
    assert_eq!(find("example_list")["annotations"]["readOnlyHint"], true);
    let open = find("example_open");
    assert_eq!(open["annotations"]["destructiveHint"], true);
    assert_eq!(open["inputSchema"]["required"], json!(["name"]));

    let list = c.ok("example_list", json!({}));
    assert_eq!(list["examples"].as_array().unwrap().len(), 5, "{list}");
    let r = c.ok("example_open", json!({"name": "sheet_box"}));
    assert_eq!(r["path"], json!(null));
    let r = c.ok("example_open", json!({"name": "hinge", "path": "hinge"}));
    assert_eq!(r["kind"], json!("assembly"), "{r}");
    for f in ["hinge.sforge", "Base.sforge", "Arm.sforge"] {
        assert!(project.join(f).is_file(), "{f}");
    }
    let e = c.err(
        "example_open",
        json!({"name": "flange", "path": "/tmp/x.sforge"}),
    );
    assert_eq!(e["code"], json!("outside_project"), "{e}");
    c.finish();

    let mut r = Client::start(&["--read-only", "--project", &p]);
    let names = r.tool_names();
    assert!(names.contains(&"example_list".to_owned()));
    assert!(!names.contains(&"example_open".to_owned()), "{names:?}");
    r.finish();
}
