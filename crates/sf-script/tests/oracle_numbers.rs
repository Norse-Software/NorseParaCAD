#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Rhai computes what Python computed: the same function of the same 64 bits gives the same
//! 64 bits. Cases are in `oracle/script_numbers.json` (made by `oracle/export_script_numbers.py`
//! from the frozen Python program's numbers).

use std::path::PathBuf;

use serde_json::Value as Json;
use sf_script::{Limits, RhaiHost, ScriptHost, Value};

fn fixture() -> Json {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../oracle/script_numbers.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn unbits(s: &str) -> f64 {
    let b: Vec<u8> = (0..8)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
        .collect();
    f64::from_be_bytes(b.try_into().unwrap())
}

fn bits(x: f64) -> String {
    x.to_be_bytes().iter().map(|b| format!("{b:02x}")).collect()
}

fn host() -> RhaiHost {
    RhaiHost::new(Limits::rule())
}

fn eval(source: &str, vars: Vec<(&str, Value)>) -> Result<Value, String> {
    let vars: Vec<(String, Value)> = vars.into_iter().map(|(n, v)| (n.to_owned(), v)).collect();
    host()
        .run(source, &vars)
        .map(|o| o.value)
        .map_err(|e| e.to_string())
}

fn same_float(a: f64, b: f64) -> bool {
    (a.is_nan() && b.is_nan()) || a.to_bits() == b.to_bits()
}

struct Misses {
    what: &'static str,
    count: usize,
    total: usize,
    first: Vec<String>,
}

impl Misses {
    fn new(what: &'static str) -> Misses {
        Misses {
            what,
            count: 0,
            total: 0,
            first: vec![],
        }
    }
    fn check(&mut self, ok: bool, describe: impl FnOnce() -> String) {
        self.total += 1;
        if !ok {
            self.count += 1;
            if self.first.len() < 8 {
                self.first.push(describe());
            }
        }
    }
    fn done(self) {
        assert!(
            self.count == 0,
            "{}: {} of {} differ from Python\n{}",
            self.what,
            self.count,
            self.total,
            self.first.join("\n")
        );
        assert!(self.total > 100, "{}: only {} cases", self.what, self.total);
    }
}

fn float_case(name: &str, args: &[Json], want: f64, m: &mut Misses) {
    let xs: Vec<f64> = args.iter().map(|a| unbits(a.as_str().unwrap())).collect();
    let call = match xs.len() {
        1 => format!("{name}(a)"),
        _ => format!("{name}(a, b)"),
    };
    let mut vars = vec![("a", Value::Float(xs[0]))];
    if xs.len() > 1 {
        vars.push(("b", Value::Float(xs[1])));
    }
    let got = eval(&call, vars);
    // Python's floor and ceil give an integer, which has no negative zero
    let value_only = matches!(name, "floor" | "ceil");
    // `atanh` is written here (Rust's own is poor) and is one last digit from the C library's
    // newer one for a few numbers (see the roadmap). Every other function is the C library's.
    let one_ulp = |g: f64| {
        name == "atanh" && g.is_finite() && (g.to_bits() as i64 - want.to_bits() as i64).abs() <= 1
    };
    m.check(
        matches!(&got, Ok(Value::Float(g)) if same_float(*g, want) || (value_only && *g == want) || one_ulp(*g)),
        || format!("{call} with {xs:?}: Python {want:e} ({}), Rhai {got:?}", bits(want)),
    );
}

#[test]
fn the_maths_functions_give_the_same_64_bits_as_python() {
    let f = fixture();
    let mut m = Misses::new("one number");
    for c in f["unary"].as_array().unwrap() {
        float_case(
            c["f"].as_str().unwrap(),
            c["a"].as_array().unwrap(),
            unbits(c["r"].as_str().unwrap()),
            &mut m,
        );
    }
    m.done();
    // how many atanh answers are the one-off ones: said, and bounded
    let (mut total, mut off) = (0, 0);
    for c in f["unary"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["f"] == "atanh")
    {
        let a = unbits(c["a"][0].as_str().unwrap());
        let want = unbits(c["r"].as_str().unwrap());
        let got = eval("atanh(a)", vec![("a", Value::Float(a))]);
        total += 1;
        off += usize::from(!matches!(got, Ok(Value::Float(g)) if g.to_bits() == want.to_bits()));
    }
    eprintln!("atanh: {off} of {total} are one digit from Python's");
    assert!(
        off * 4 <= total,
        "atanh: {off} of {total} are one digit off"
    );
    let mut m = Misses::new("two numbers");
    for c in f["binary"].as_array().unwrap() {
        float_case(
            c["f"].as_str().unwrap(),
            c["a"].as_array().unwrap(),
            unbits(c["r"].as_str().unwrap()),
            &mut m,
        );
    }
    m.done();
}

#[test]
fn round_even_is_pythons_round() {
    let f = fixture();
    let mut m = Misses::new("round");
    for c in f["rounding"].as_array().unwrap() {
        let a = unbits(c["a"][0].as_str().unwrap());
        match c["f"].as_str().unwrap() {
            "round_even" => {
                let want: i64 = c["r"].as_str().unwrap().parse().unwrap();
                let got = eval("round_even(a)", vec![("a", Value::Float(a))]);
                m.check(got == Ok(Value::Int(want)), || {
                    format!("round({a:e}): Python {want}, Rhai {got:?}")
                });
            }
            _ => {
                let d = c["a"][1].as_i64().unwrap();
                let want = unbits(c["r"].as_str().unwrap());
                let got = eval(
                    "round_even(a, d)",
                    vec![("a", Value::Float(a)), ("d", Value::Int(d))],
                );
                m.check(
                    matches!(&got, Ok(Value::Float(g)) if same_float(*g, want)),
                    || format!("round({a:e}, {d}): Python {want:e}, Rhai {got:?}"),
                );
            }
        }
    }
    m.done();
}

#[test]
fn integers_floor_and_truncate_as_python_does() {
    let f = fixture();
    let mut m = Misses::new("integers");
    for c in f["integers"].as_array().unwrap() {
        let a = &c["a"];
        match c["f"].as_str().unwrap() {
            name @ ("int_floor_div" | "int_floor_mod") => {
                let (x, y) = (a[0].as_i64().unwrap(), a[1].as_i64().unwrap());
                let want: i64 = c["r"].as_str().unwrap().parse().unwrap();
                let call = if name == "int_floor_div" {
                    "floor_div(a, b)"
                } else {
                    "floor_mod(a, b)"
                };
                let got = eval(call, vec![("a", Value::Int(x)), ("b", Value::Int(y))]);
                m.check(got == Ok(Value::Int(want)), || {
                    format!("{call} {x} {y}: Python {want}, Rhai {got:?}")
                });
            }
            _ => {
                let x = unbits(a[0].as_str().unwrap());
                let want: i64 = c["r"].as_str().unwrap().parse().unwrap();
                let got = eval("a.to_int()", vec![("a", Value::Float(x))]);
                m.check(got == Ok(Value::Int(want)), || {
                    format!("int({x:e}): Python {want}, Rhai {got:?}")
                });
            }
        }
    }
    m.done();
}

fn arg(a: &Json) -> Value {
    if let Some(f) = a.get("f") {
        Value::Float(unbits(f.as_str().unwrap()))
    } else if let Some(i) = a.get("i") {
        Value::Int(i.as_i64().unwrap())
    } else if let Some(b) = a.get("b") {
        Value::Bool(b.as_bool().unwrap())
    } else {
        Value::Str(a["s"].as_str().unwrap().to_owned())
    }
}

#[test]
fn percent_formatting_writes_what_python_writes() {
    let f = fixture();
    let mut m = Misses::new("formats");
    for c in f["formats"].as_array().unwrap() {
        let fmt = c["fmt"].as_str().unwrap();
        let args: Vec<Value> = c["args"].as_array().unwrap().iter().map(arg).collect();
        let want = c["r"].as_str().unwrap();
        // the operator as a script writes it, and the function
        let got = eval(
            "f % args",
            vec![
                ("f", Value::Str(fmt.into())),
                ("args", Value::Array(args.clone())),
            ],
        );
        m.check(got == Ok(Value::Str(want.into())), || {
            format!("{fmt:?} % {args:?}: Python {want:?}, Rhai {got:?}")
        });
        let got = eval(
            "fmt(f, args)",
            vec![
                ("f", Value::Str(fmt.into())),
                ("args", Value::Array(args.clone())),
            ],
        );
        m.check(got == Ok(Value::Str(want.into())), || {
            format!("fmt({fmt:?}, {args:?}): Python {want:?}, Rhai {got:?}")
        });
    }
    m.done();
}

#[test]
fn a_float_is_written_as_pythons_repr_writes_it() {
    let f = fixture();
    let mut m = Misses::new("repr");
    for c in f["repr"].as_array().unwrap() {
        let x = unbits(c["a"][0].as_str().unwrap());
        let want = c["r"].as_str().unwrap();
        for call in ["repr(a)", "a.to_string()", "`${a}`", "\"\" + a"] {
            let got = eval(call, vec![("a", Value::Float(x))]);
            m.check(got == Ok(Value::Str(want.into())), || {
                format!("{call} of {x:e}: Python {want:?}, Rhai {got:?}")
            });
        }
    }
    m.done();
}

#[test]
fn hypot_of_any_number_of_values_is_pythons_and_the_expression_language_uses_it() {
    let f = fixture();
    let mut m = Misses::new("hypot of many");
    for c in f["hypot_n"].as_array().unwrap() {
        let xs: Vec<f64> = c["a"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| unbits(a.as_str().unwrap()))
            .collect();
        let want = unbits(c["r"].as_str().unwrap());
        let got = sf_core::expr::py_hypot(&xs);
        m.check(same_float(got, want), || {
            format!("hypot {xs:?}: Python {want:e}, here {got:e}")
        });
        // the same through the expression language
        let text = format!(
            "hypot({})",
            xs.iter()
                .map(|x| sf_core::params::py_float_repr(*x))
                .collect::<Vec<_>>()
                .join(", ")
        );
        let via = sf_core::expr::evaluate(&text, &std::collections::HashMap::new());
        m.check(matches!(via, Ok(v) if same_float(v, want)), || {
            format!("{text}: Python {want:e}, expression {via:?}")
        });
    }
    m.done();
}
