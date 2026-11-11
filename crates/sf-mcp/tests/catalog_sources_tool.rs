#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `catalog.sources` as an MCP tool through the real server: listed (also in the read-only
//! server, since it only reads), named in the instructions, and answering with the registry; and
//! `catalog_dimensions` says the source and the verified flag of a size.

mod common;

use common::Client;
use serde_json::json;

#[test]
fn an_agent_asks_where_the_numbers_come_from() {
    assert!(sf_mcp::INSTRUCTIONS.contains("`catalog_sources`"));
    assert!(sf_mcp::INSTRUCTIONS.contains("`verified`"));
    let mut c = Client::start(&[]);
    assert!(c.tool_names().contains(&"catalog_sources".to_owned()));
    let all = c.ok("catalog_sources", json!({}));
    let ids: Vec<&str> = all["sources"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|s| s["id"].as_str())
        .collect();
    assert!(ids.contains(&"iso4762") && ids.contains(&"own"), "{ids:?}");
    let d = c.ok(
        "catalog_dimensions",
        json!({"kind": "iso4762", "size": "M5", "length": 20}),
    );
    assert_eq!(d["verified"], "unverified");
    assert_eq!(d["source"]["summary"], "ISO 4762 (values re-keyed)");
    c.finish();
    let mut r = Client::start(&["--read-only"]);
    assert!(r.tool_names().contains(&"catalog_sources".to_owned()));
    r.finish();
}
