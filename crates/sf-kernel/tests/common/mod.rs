#![allow(clippy::unwrap_used, clippy::expect_used)]
#![allow(dead_code)]
//! Helpers shared by the kernel tests: the recipe language, and its replay.

use std::path::{Path, PathBuf};

use serde_json::Value;
use sf_kernel::{BoolOp, KernelError, Shape};

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

/// A fresh empty folder for one test.
pub fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-kernel-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("make temp dir");
    dir
}

/// Relative tolerance with a floor, for numbers the reference rounded to 12 digits.
pub fn close(got: f64, want: f64) -> bool {
    (got - want).abs() <= 1e-9 * got.abs().max(want.abs()).max(1.0)
}

pub fn fixture(name: &str) -> Value {
    let path = root().join("oracle").join(name);
    serde_json::from_str(
        &std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())),
    )
    .expect("parse fixture")
}

pub fn recipes() -> Vec<Value> {
    sf_kernel::init();
    fixture("kernel.json")["recipes"]
        .as_array()
        .expect("recipes")
        .clone()
}

pub fn v3(v: &Value) -> [f64; 3] {
    let a = v.as_array().expect("vector");
    [
        a[0].as_f64().unwrap(),
        a[1].as_f64().unwrap(),
        a[2].as_f64().unwrap(),
    ]
}

pub fn f(step: &Value, key: &str) -> f64 {
    step[key]
        .as_f64()
        .unwrap_or_else(|| panic!("missing number {key} in {step}"))
}

pub fn index_list(v: &Value) -> Vec<usize> {
    v.as_array()
        .expect("list")
        .iter()
        .map(|i| i.as_u64().unwrap() as usize)
        .collect()
}

pub fn op_of(step: &Value) -> BoolOp {
    BoolOp::parse(step["kind"].as_str().unwrap()).expect("boolean kind")
}

pub fn run_step(step: &Value, done: &[Shape]) -> Result<Shape, KernelError> {
    let at = |key: &str| &done[step[key].as_u64().unwrap() as usize];
    match step["op"].as_str().unwrap() {
        "box" => sf_kernel::box_shape(
            f(step, "dx"),
            f(step, "dy"),
            f(step, "dz"),
            v3(&step["origin"]),
            step["centred"].as_bool().unwrap(),
        ),
        "cylinder" => sf_kernel::cylinder(
            f(step, "radius"),
            f(step, "height"),
            v3(&step["origin"]),
            v3(&step["axis"]),
        ),
        "cone" => sf_kernel::cone(
            f(step, "r1"),
            f(step, "r2"),
            f(step, "height"),
            v3(&step["origin"]),
            v3(&step["axis"]),
        ),
        "sphere" => sf_kernel::sphere(f(step, "radius"), v3(&step["origin"])),
        "torus" => sf_kernel::torus(
            f(step, "r1"),
            f(step, "r2"),
            v3(&step["origin"]),
            v3(&step["axis"]),
        ),
        "translate" => sf_kernel::translate(at("shape"), v3(&step["delta"])),
        "rotate" => sf_kernel::rotate(
            at("shape"),
            v3(&step["origin"]),
            v3(&step["axis"]),
            f(step, "angle"),
        ),
        "scale" => sf_kernel::scale(at("shape"), f(step, "factor"), v3(&step["about"])),
        "mirror" => sf_kernel::mirror(
            at("shape"),
            v3(&step["origin"]),
            v3(&step["normal"]),
            v3(&step["xdir"]),
        ),
        "polygon_face" => {
            let points: Vec<[f64; 3]> = step["points"].as_array().unwrap().iter().map(v3).collect();
            sf_kernel::polygon_face(&points)
        }
        "circle_face" => {
            sf_kernel::circle_face(v3(&step["center"]), v3(&step["normal"]), f(step, "radius"))
        }
        "extrude" => sf_kernel::extrude_tapered(
            at("profile"),
            v3(&step["dir"]),
            f(step, "distance"),
            step.get("taper").and_then(Value::as_f64).unwrap_or(0.0),
        ),
        "polyline_wire" => {
            let points: Vec<[f64; 3]> = step["points"].as_array().unwrap().iter().map(v3).collect();
            sf_kernel::polyline_wire(&points, step["closed"].as_bool().unwrap())
        }
        "line_edge" => sf_kernel::line_edge(v3(&step["from"]), v3(&step["to"])),
        "arc_edge" => sf_kernel::arc_edge(v3(&step["from"]), v3(&step["through"]), v3(&step["to"])),
        "vertex" => sf_kernel::vertex_at(v3(&step["point"])),
        "wire_of" => {
            let list: Vec<&Shape> = index_list(&step["edges"])
                .iter()
                .map(|&i| &done[i])
                .collect();
            sf_kernel::wire_of(&list)
        }
        "sweep" => sf_kernel::sweep(at("profile"), at("path")),
        "loft" => {
            let list: Vec<&Shape> = index_list(&step["profiles"])
                .iter()
                .map(|&i| &done[i])
                .collect();
            sf_kernel::loft(
                &list,
                step["solid"].as_bool().unwrap(),
                step["ruled"].as_bool().unwrap(),
            )
        }
        "revolve" => sf_kernel::revolve(
            at("profile"),
            v3(&step["origin"]),
            v3(&step["axis"]),
            f(step, "angle"),
        ),
        "boolean" => sf_kernel::boolean(at("base"), at("tool"), op_of(step)),
        "combine" => sf_kernel::combine(at("base"), at("tool"), op_of(step)),
        "unify" => Ok(sf_kernel::unify(at("shape"))),
        "heal" => Ok(sf_kernel::heal(at("shape"))),
        "fuse_all" => {
            let list: Vec<&Shape> = index_list(&step["shapes"])
                .iter()
                .map(|&i| &done[i])
                .collect();
            sf_kernel::fuse_all(&list).ok_or_else(|| KernelError("nothing to fuse".into()))
        }
        "compound" => {
            let list: Vec<&Shape> = index_list(&step["shapes"])
                .iter()
                .map(|&i| &done[i])
                .collect();
            Ok(sf_kernel::compound(&list))
        }
        "fillet" => sf_kernel::fillet(at("shape"), &index_list(&step["edges"]), f(step, "radius")),
        "chamfer" => sf_kernel::chamfer(
            at("shape"),
            &index_list(&step["edges"]),
            f(step, "distance"),
        ),
        "shell" => sf_kernel::shell(
            at("shape"),
            &index_list(&step["faces"]),
            f(step, "thickness"),
        ),
        other => panic!("unknown op {other}"),
    }
}

/// Build one recipe's result from scratch: nothing meshed, nothing shared.
pub fn build(name: &str) -> Shape {
    let recipe = recipes()
        .into_iter()
        .find(|r| r["name"] == name)
        .unwrap_or_else(|| panic!("no recipe {name}"));
    let mut done: Vec<Shape> = Vec::new();
    for step in recipe["steps"].as_array().unwrap() {
        let shape = run_step(step, &done).unwrap_or_else(|e| panic!("{name}: {e}"));
        done.push(shape);
    }
    done.pop().unwrap()
}
