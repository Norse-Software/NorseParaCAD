#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The short tool list a client gets unless it asks for every command: how much there is to read,
//! that every command is reached through it (found, explained, run), that the guides are the full
//! instructions cut in pieces, and that a read-only server is as closed through `commands_run` as
//! it is to a call of the command itself. (The gate is in `shared.rs`.)

mod common;

use common::{Client, scratch};
use serde_json::{Value, json};
use sf_mcp::short;

/// The length of the tool list and the instructions as they go over the wire.
fn cost(c: &mut Client) -> (usize, Vec<Value>) {
    let init = c.request(
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "0"}}),
    );
    let how = init["result"]["instructions"].as_str().unwrap().len();
    let v = c.request("tools/list", json!({}));
    let tools = v["result"]["tools"].as_array().unwrap().clone();
    (how + v["result"]["tools"].to_string().len(), tools)
}

#[test]
fn the_list_is_short_and_the_full_one_is_there_for_the_asking() {
    let mut c = Client::start_short(&[]);
    let (short_cost, tools) = cost(&mut c);
    println!("short: {} tools, {short_cost} characters", tools.len());
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names.len(), short::DIRECT.len() + 4, "{names:?}");
    for n in [short::FIND, short::HELP, short::RUN, short::GUIDE] {
        assert!(names.contains(&n), "{n}");
    }
    for d in short::DIRECT {
        assert!(names.contains(&sf_mcp::tool_name(d).as_str()), "{d}");
    }
    // about 4 characters to a token: under 5 000 tokens to begin
    assert!(short_cost < 20_000, "{short_cost} characters");
    let hint =
        |n: &str, h: &str| tools.iter().find(|t| t["name"] == n).unwrap()["annotations"][h].clone();
    assert_eq!(hint(short::FIND, "readOnlyHint"), json!(true));
    assert_eq!(hint(short::RUN, "readOnlyHint"), json!(false));
    assert_eq!(hint(short::RUN, "destructiveHint"), json!(true));
    assert!(c.finish().success());

    let mut c = Client::start_short(&["--all-tools"]);
    let (full_cost, tools) = cost(&mut c);
    println!("full: {} tools, {full_cost} characters", tools.len());
    assert!(tools.len() > 500 && full_cost > 50 * short_cost);
    assert!(tools.iter().all(|t| t["name"] != short::RUN));
    assert!(c.finish().success());
}

#[test]
fn every_command_is_found_by_its_module_and_explained_with_its_schema() {
    let mut c = Client::start_short(&[]);
    // a tool that is not on the list can still be called
    let all = c.ok("commands_list", json!({}));
    let all = all["commands"].as_array().unwrap();
    let modules = c.ok(short::FIND, json!({}));
    let modules = modules["modules"].as_object().unwrap().clone();
    let total: u64 = modules.values().map(|n| n.as_u64().unwrap()).sum();
    assert_eq!(total as usize, all.len());
    let mut listed = Vec::new();
    for (m, n) in &modules {
        let r = c.ok(short::FIND, json!({"module": m}));
        let of = r["commands"].as_array().unwrap();
        assert_eq!(of.len() as u64, n.as_u64().unwrap(), "{m}");
        listed.extend(of.iter().map(|x| x["command"].as_str().unwrap().to_owned()));
    }
    for ten in all.chunks(short::HELP_LIMIT) {
        let names: Vec<&str> = ten.iter().map(|s| s["name"].as_str().unwrap()).collect();
        assert!(names.iter().all(|n| listed.iter().any(|l| l == n)));
        let r = c.ok(short::HELP, json!({"commands": names}));
        for (spec, told) in ten.iter().zip(r["commands"].as_array().unwrap()) {
            assert_eq!(told["command"], spec["name"]);
            assert_eq!(told["input_schema"], spec["input_schema"]);
            assert_eq!(told["description"], spec["description"]);
        }
    }
    let e = c.err(short::HELP, json!({"commands": ["feature.add_extrud"]}));
    assert_eq!(e["code"], "unknown_command");
    assert_eq!(e["near"][0]["near"][0], "feature.add_extrude", "{e}");
    let e = c.err(short::HELP, json!({"commands": []}));
    assert_eq!(e["code"], "invalid_input");
    let e = c.err(short::FIND, json!({"module": "nothing"}));
    assert_eq!(e["code"], "unknown_module");
    assert!(c.finish().success());
}

#[test]
fn words_find_the_command_a_person_would_mean() {
    let mut c = Client::start_short(&[]);
    for (query, wanted) in [
        ("round edges", "feature.add_fillet"),
        ("extrude", "feature.add_extrude"),
        ("parts list", "drawing.add_parts_list"),
        ("export step", "part.export_step"),
        ("hole", "feature.add_hole"),
        ("flat pattern", "sheetmetal.flat_pattern"),
        ("bill of materials", "assembly.bom"),
        ("render picture", "view.render"),
        ("mass volume", "part.measure"),
    ] {
        let r = c.ok(short::FIND, json!({"query": query, "limit": 5}));
        let got: Vec<&str> = r["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["command"].as_str().unwrap())
            .collect();
        assert!(got.len() <= 5 && got.contains(&wanted), "{query}: {got:?}");
    }
    let v = c.ok(short::FIND, json!({"query": "zzqqxx"}));
    assert_eq!(v["found"], 0);
    assert!(c.finish().success());
}

#[test]
fn a_part_is_made_through_the_short_list_alone() {
    let mut c = Client::start_short(&[]);
    c.ok("part_new", json!({"title": "Block"}));
    // 20 x 10 x 5 = 1000 mm3, by the registry's name
    let r = c.ok(
        short::RUN,
        json!({"command": "feature.add_primitive", "args": {"kind": "box", "a": 20, "b": 10, "c": 5}}),
    );
    assert!((r["bodies"][0]["volume"].as_f64().unwrap() - 1000.0).abs() < 1e-6);
    // a second, 4 x 4 x 4 = 64 on its own, by the tool's name and with the input as text
    let r = c.ok(
        short::RUN,
        json!({"command": "feature_add_primitive",
               "args": "{\"kind\": \"box\", \"a\": 4, \"b\": 4, \"c\": 4, \"origin\": [100, 0, 0]}"}),
    );
    let sum: f64 = r["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["volume"].as_f64().unwrap())
        .sum();
    assert!((sum - 1064.0).abs() < 1e-6, "{r}");
    // no input at all, and a picture comes as a picture
    let r = c.ok(short::RUN, json!({"command": "part.rebuild"}));
    assert!(r["bodies"].is_array());
    let v = c.request(
        "tools/call",
        json!({"name": short::RUN, "arguments": {"command": "view.render", "args": {"width": 120, "height": 90}}}),
    );
    let content = v["result"]["content"].as_array().unwrap();
    assert!(content.iter().any(|x| x["type"] == "image"), "{v}");
    // wrong input says where the schema is; a field beside `args` is not lost in silence
    let e = c.err(
        short::RUN,
        json!({"command": "feature.add_primitive", "args": {"kindd": "box"}}),
    );
    assert_eq!(e["code"], "invalid_input", "{e}");
    assert!(e["see"].as_str().unwrap().contains("feature.add_primitive"));
    let e = c.err(
        short::RUN,
        json!({"command": "part.measure", "body": "Box"}),
    );
    assert_eq!(e["code"], "invalid_input");
    assert!(e["message"].as_str().unwrap().contains("`body`"), "{e}");
    for args in [
        json!({}),
        json!({"command": "part.measure", "args": 3}),
        json!({"command": "part.measure", "args": "x"}),
    ] {
        assert_eq!(c.err(short::RUN, args)["code"], "invalid_input");
    }
    // it cannot be used to run itself
    let e = c.err(
        short::RUN,
        json!({"command": "commands_run", "args": {"command": "part.measure"}}),
    );
    assert_ne!(e["code"], json!(null));
    assert!(c.finish().success());
}

#[test]
fn a_read_only_server_is_closed_through_run_too() {
    let project = scratch("short-ro");
    let mut c = Client::start_short(&["--read-only", "--project", project.to_str().unwrap()]);
    for command in [
        "param.set",
        "param_set",
        "document.save",
        "feature.add_primitive",
    ] {
        let direct = c.err(
            &sf_mcp::tool_name(&short::registry_name(command)),
            json!({}),
        );
        let run = c.err(short::RUN, json!({"command": command}));
        assert_eq!(run["code"], "read_only", "{command}");
        assert_eq!(run, direct, "{command}");
    }
    let r = c.ok(short::FIND, json!({"query": "extrude", "limit": 50}));
    assert!(
        r["commands"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x["kind"] != "write"),
        "{r}"
    );
    let e = c.err(short::HELP, json!({"commands": ["feature.add_extrude"]}));
    assert_eq!(e["code"], "unknown_command");
    // what only looks works
    c.ok(short::RUN, json!({"command": "document.list"}));
    let v = c.request("tools/list", json!({}));
    let tools = v["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().all(|t| t["name"] != "param_set"));
    let run = tools.iter().find(|t| t["name"] == short::RUN).unwrap();
    assert_eq!(run["annotations"]["readOnlyHint"], json!(true));
    assert!(c.finish().success());
}

#[test]
fn the_guides_are_the_full_instructions_cut_in_pieces() {
    let mut c = Client::start_short(&[]);
    let r = c.ok(short::GUIDE, json!({}));
    let topics: Vec<String> = r["topics"].as_object().unwrap().keys().cloned().collect();
    assert_eq!(topics.len(), 11);
    let mut seen = Vec::new();
    for t in &topics {
        assert!(
            short::INSTRUCTIONS.contains(&format!("`{t}`")),
            "{t} is not named"
        );
        let r = c.ok(short::GUIDE, json!({"topic": t}));
        for line in r["text"]
            .as_str()
            .unwrap()
            .lines()
            .filter(|l| !l.is_empty())
        {
            assert!(sf_mcp::INSTRUCTIONS.contains(line), "{t}: {line}");
            let n: u32 = line.split('.').next().unwrap().parse().unwrap_or(0);
            assert!(n > 0, "{t}: {line}");
            seen.push(n);
        }
    }
    // every numbered section is in one guide, and in one only
    seen.sort_unstable();
    let last = (1..)
        .take_while(|n| sf_mcp::INSTRUCTIONS.contains(&format!("\n{n}. ")))
        .last()
        .unwrap();
    assert_eq!(seen, (1..=last).collect::<Vec<_>>());
    let e = c.err(short::GUIDE, json!({"topic": "cooking"}));
    assert_eq!(e["code"], "unknown_topic");
    assert!(c.finish().success());
}
