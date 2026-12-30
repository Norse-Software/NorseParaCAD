//! Combine: join, cut or intersect whole bodies of the part with each other.

use serde_json::Value;

use super::Header;
use crate::context::BuildContext;
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, flag, text};

fn names(f: &Fields, key: &str) -> Vec<String> {
    f.get(key)
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn build(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let target = text(f, "target", "");
    let tools = names(f, "tools");
    let op = match text(f, "operation", "join").as_str() {
        "join" => sf_kernel::BoolOp::Join,
        "cut" => sf_kernel::BoolOp::Cut,
        "intersect" => sf_kernel::BoolOp::Intersect,
        other => {
            return fail(format!(
                "{name}: unknown operation `{other}`; use join, cut or intersect"
            ));
        }
    };
    let keep = flag(f, "keep_tools", false);
    let have: Vec<String> = ctx.live().iter().map(|b| b.name.clone()).collect();
    let meshes: Vec<String> = ctx.meshes.iter().map(|m| m.name.clone()).collect();
    let unknown = |what: &str, wanted: &str| {
        if meshes.iter().any(|m| m == wanted) {
            return FeatureError(format!("{name}: {}", crate::meshref::not_a_solid(wanted)));
        }
        FeatureError(format!(
            "{name}: there is no {what} body called `{wanted}`; the bodies are {}",
            have.join(", ")
        ))
    };
    if target.is_empty() {
        return fail(format!("{name}: choose the body to change (`target`)"));
    }
    if tools.is_empty() {
        return fail(format!("{name}: choose at least one tool body (`tools`)"));
    }
    let at = ctx
        .body_named(&target)
        .filter(|&i| ctx.bodies[i].valid())
        .ok_or_else(|| unknown("target", &target))?;
    let mut tool_at = Vec::new();
    for t in &tools {
        let i = ctx
            .body_named(t)
            .filter(|&i| ctx.bodies[i].valid())
            .ok_or_else(|| unknown("tool", t))?;
        if i == at {
            return fail(format!(
                "{name}: the body `{t}` cannot be combined with itself"
            ));
        }
        if !tool_at.contains(&i) {
            tool_at.push(i);
        }
    }
    let mut shape = ctx.bodies[at].shape.clone();
    for &i in &tool_at {
        shape = sf_kernel::combine(&shape, &ctx.bodies[i].shape, op)
            .map_err(|e| FeatureError(format!("{name}: {e}")))?;
        let empty = shape.is_null() || shape.properties().map_or(true, |p| p.volume < 1e-9);
        if empty {
            return fail(format!(
                "{name}: nothing is left - the bodies do not overlap, or the tool swallows the target"
            ));
        }
    }
    ctx.bodies[at].shape = shape;
    if !keep {
        tool_at.sort_unstable_by(|a, b| b.cmp(a));
        for i in tool_at {
            ctx.bodies.remove(i);
        }
    }
    Ok(())
}
