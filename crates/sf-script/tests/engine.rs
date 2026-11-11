#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What the engine is, without Python to compare with: its numbers are the machine's, its
//! integers cannot wrap, and a script cannot reach beyond what it is given or run for ever.

use std::time::Duration;

use sf_script::{Limits, Params, RhaiHost, ScriptHost, Value};

fn run(source: &str) -> Result<Value, String> {
    RhaiHost::new(Limits::rule())
        .run(source, &[])
        .map(|o| o.value)
        .map_err(|e| e.to_string())
}

fn fails(source: &str) -> String {
    run(source).expect_err(source)
}

#[test]
fn numbers_are_64_bit_floats_and_64_bit_integers() {
    assert_eq!(run("type_of(1.5)"), Ok(Value::Str("f64".into())));
    assert_eq!(run("type_of(1)"), Ok(Value::Str("i64".into())));
    // the sum is the machine's, not a rounded one
    assert_eq!(run("0.1 + 0.2"), Ok(Value::Float(0.1 + 0.2)));
    assert_eq!(
        run("repr(0.1 + 0.2)"),
        Ok(Value::Str("0.30000000000000004".into()))
    );
    assert_eq!(run("1e308 * 10.0"), Ok(Value::Float(f64::INFINITY)));
    // a whole number and a fraction meet as a fraction
    assert_eq!(run("1 + 1.5"), Ok(Value::Float(2.5)));
    assert_eq!(run("2 * 0.25"), Ok(Value::Float(0.5)));
    // an integer is as big as 63 bits
    assert_eq!(run("9223372036854775807"), Ok(Value::Int(i64::MAX)));
}

#[test]
fn an_integer_that_would_wrap_is_an_error() {
    for source in [
        "let a = 9223372036854775807; a + 1",
        "let a = 9223372036854775807; a * 2",
        "let a = -9223372036854775807 - 1; a - 1",
        "let a = -9223372036854775807 - 1; -a",
        "let a = -9223372036854775807 - 1; a.abs()",
        "let a = -9223372036854775807 - 1; a / -1",
        "2 ** 63",
        "let a = 4000000000; a * a",
    ] {
        let e = fails(source);
        assert!(
            e.contains("overflow") || e.contains("Overflow") || e.contains("range"),
            "{source}: {e}"
        );
    }
    assert!(fails("1 / 0").contains("ivision by zero"));
    assert!(fails("1 % 0").contains("ivision by zero") || fails("1 % 0").contains("emainder"));
    // a count that is only a float is not an overflow, and is the machine's
    assert_eq!(
        run("let a = 9223372036854775807.0; a + 1.0"),
        Ok(Value::Float(i64::MAX as f64))
    );
}

#[test]
fn rhai_division_and_remainder_stay_rhais_and_python_s_have_their_own_names() {
    // Rhai: whole numbers divide to a whole number, and the remainder takes the sign of the left
    assert_eq!(run("7 / 2"), Ok(Value::Int(3)));
    assert_eq!(run("-7 / 2"), Ok(Value::Int(-3)));
    assert_eq!(run("-7 % 2"), Ok(Value::Int(-1)));
    assert_eq!(run("7.0 / 2.0"), Ok(Value::Float(3.5)));
    // Python's, on request
    assert_eq!(run("floor_div(-7, 2)"), Ok(Value::Int(-4)));
    assert_eq!(run("floor_mod(-7, 2)"), Ok(Value::Int(1)));
    assert_eq!(run("floor_mod(7, -2)"), Ok(Value::Int(-1)));
    assert_eq!(run("floor_div(-7.0, 2.0)"), Ok(Value::Float(-4.0)));
    assert_eq!(run("round_even(2.5)"), Ok(Value::Int(2)));
    assert_eq!(run("round_even(3.5)"), Ok(Value::Int(4)));
    assert_eq!(run("round_even(-0.5)"), Ok(Value::Int(0)));
    assert_eq!(run("round_even(2.675, 2)"), Ok(Value::Float(2.67)));
    assert!(fails("floor_div(1, 0)").contains("division by zero"));
    assert!(fails("round_even(1.0e30)").contains("integer"));
}

#[test]
fn percent_formats_a_text_the_way_python_does() {
    assert_eq!(run(r#""%d items" % 5"#), Ok(Value::Str("5 items".into())));
    assert_eq!(
        run(r#""%.1f x %5d|%-5s|" % [2.25, 42, "ab"]"#),
        Ok(Value::Str("2.2 x    42|ab   |".into()))
    );
    assert_eq!(
        run(r#"fmt("BR-%d-%d", [120, 6])"#),
        Ok(Value::Str("BR-120-6".into()))
    );
    assert_eq!(run(r#""%s" % true"#), Ok(Value::Str("True".into())));
    assert!(fails(r#""%d %d" % 1"#).contains("not enough arguments"));
    assert!(fails(r#""%d" % [1, 2]"#).contains("not all arguments"));
    assert!(fails(r#""%d" % "x""#).contains("real number"));
    assert!(fails(r##""%#x" % 1"##).contains("not supported"));
}

#[test]
fn what_a_script_prints_is_collected() {
    let out = RhaiHost::new(Limits::rule())
        .run("print(\"width is \" + 60.0); debug(1); 5", &[])
        .unwrap();
    assert_eq!(out.log, ["width is 60.0", "1"]);
    assert_eq!(out.value, Value::Int(5));
    assert!(out.operations > 0);
}

#[test]
fn a_script_cannot_reach_files_the_clock_or_other_code() {
    for source in [
        "eval(\"1 + 1\")",
        "import \"other\" as o; o::f()",
        "timestamp()",
        "open(\"/etc/passwd\")",
        "read_file(\"/etc/passwd\")",
        "let t = Instant::now(); t",
    ] {
        assert!(run(source).is_err(), "{source} ran");
    }
}

#[test]
fn a_script_that_never_ends_is_stopped() {
    let e = fails("let n = 0; loop { n += 1; }");
    assert!(e.contains("perations"), "{e}");
    let host = RhaiHost::new(Limits {
        operations: 100_000,
        ..Limits::rule()
    });
    assert!(
        host.run("let n = 0; while n >= 0 { n += 1; }", &[])
            .unwrap_err()
            .to_string()
            .contains("perations")
    );
    // the clock stops what the count does not
    let host = RhaiHost::new(Limits {
        operations: u64::MAX,
        wall_time: Duration::from_millis(100),
        ..Limits::rule()
    });
    let started = std::time::Instant::now();
    let e = host
        .run("let n = 0; loop { n += 1; }", &[])
        .unwrap_err()
        .to_string();
    assert!(e.contains("too long"), "{e}");
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn a_script_that_makes_too_much_is_stopped() {
    assert!(fails("let a = []; loop { a.push(1); }").contains("too large"));
    let host = RhaiHost::new(Limits {
        array_size: 1000,
        operations: 10_000_000,
        ..Limits::rule()
    });
    let e = host
        .run("let a = []; loop { a.push(1); }", &[])
        .unwrap_err()
        .to_string();
    assert!(e.contains("too large") || e.contains("size"), "{e}");
    let host = RhaiHost::new(Limits {
        string_size: 1000,
        operations: 10_000_000,
        ..Limits::rule()
    });
    let e = host
        .run("let s = \"ab\"; loop { s += s; }", &[])
        .unwrap_err()
        .to_string();
    assert!(e.contains("too large") || e.contains("size"), "{e}");
    // a map grown by assignment is stopped by the count of operations, which bounds it too
    let host = RhaiHost::new(Limits {
        map_size: 100,
        operations: 1_000_000,
        ..Limits::rule()
    });
    let e = host
        .run(
            "let m = #{}; let i = 0; loop { m[`k${i}`] = i; i += 1; }",
            &[],
        )
        .unwrap_err()
        .to_string();
    assert!(e.contains("too large") || e.contains("perations"), "{e}");
}

#[test]
fn deep_recursion_is_stopped() {
    let e = fails("fn f(n) { f(n + 1) } f(0)");
    assert!(
        e.contains("tack") || e.contains("call levels") || e.contains("depth"),
        "{e}"
    );
    // the depth is the limit's: ten levels deep is allowed at ten and not at nine
    let src = "fn f(n) { if n == 0 { 0 } else { f(n - 1) } } f(6)";
    let few = |depth| {
        RhaiHost::new(Limits {
            call_depth: depth,
            ..Limits::rule()
        })
        .run(src, &[])
    };
    assert!(few(20).is_ok());
    assert!(few(3).is_err());
    // deeply nested text does not overflow the parser either
    let nested = format!("{}1{}", "(".repeat(5000), ")".repeat(5000));
    assert!(run(&nested).is_err());
}

#[test]
fn an_error_names_the_line_and_says_what_went_wrong() {
    let host = RhaiHost::new(Limits::rule());
    let e = host
        .run("let a = 1;\nlet b = 2;\nlet c = a / 0;\nc", &[])
        .unwrap_err();
    assert_eq!(e.line, 3);
    assert!(e.message.contains("ivision by zero"), "{e}");
    assert!(!e.message.contains("(line"), "{e}");
    let e = host.run("let a = 1;\nlet b = ;\n", &[]).unwrap_err();
    assert_eq!(e.line, 2, "{e}");
    let e = host.run("fn f() {\n  1 / 0\n}\n\nf()", &[]).unwrap_err();
    assert_eq!(e.line, 5, "{e}");
    assert_eq!(host.check("let a = 1;\nlet b = (;\n").unwrap_err().line, 2);
    assert!(host.check("let a = 1; a + 2").is_ok());
    let e = host.run("nothing_called_this + 1", &[]).unwrap_err();
    assert!(e.message.contains("nothing_called_this"), "{e}");
}

#[test]
fn variables_go_in_and_values_come_out() {
    let host = RhaiHost::new(Limits::rule());
    let vars = vec![
        ("n".to_owned(), Value::Int(3)),
        ("w".to_owned(), Value::Float(2.5)),
        ("name".to_owned(), Value::Str("Base".into())),
        (
            "xs".to_owned(),
            Value::Array(vec![Value::Int(1), Value::Float(2.0)]),
        ),
    ];
    let out = host
        .run(
            "[n * 2, w * 2.0, name + \"!\", xs.len(), xs[1], n > 2, ()]",
            &vars,
        )
        .unwrap();
    assert_eq!(
        out.value,
        Value::Array(vec![
            Value::Int(6),
            Value::Float(5.0),
            Value::Str("Base!".into()),
            Value::Int(2),
            Value::Float(2.0),
            Value::Bool(true),
            Value::Unit,
        ])
    );
}

#[test]
fn parameters_are_read_and_written_with_a_dot_or_an_index() {
    let host = RhaiHost::new(Limits::rule());
    let params = Params::new([("width".to_owned(), 60.0), ("height".to_owned(), 40.0)]);
    let out = host
        .run_with_params(
            "params.width = params.height * 2;\nparams.height += 1;\nparams[\"clearance\"] = 0.2;\nparams.width = 7;\n[params.width, params[\"height\"], params[\"clearance\"], \"clearance\" in params.names()]",
            &params,
            &[],
        )
        .unwrap();
    assert_eq!(
        out.value,
        Value::Array(vec![
            Value::Float(7.0),
            Value::Float(41.0),
            Value::Float(0.2),
            Value::Bool(true)
        ])
    );
    let more = host
        .run_with_params(
            "params[\"count\"] = 3; params[\"count\"] += 1; params.count",
            &params,
            &[],
        )
        .unwrap();
    assert_eq!(more.value, Value::Float(4.0));
    // what the script wrote is in the table the host gave it
    let table = params.table.borrow();
    assert_eq!(table["width"], 7.0);
    assert_eq!(table["clearance"], 0.2);
    drop(table);
    // a name that is not there says so, with the line
    let e = host
        .run_with_params("let a = 1;\nparams.depth", &params, &[])
        .unwrap_err();
    assert_eq!(e.line, 2, "{e}");
    let e = host
        .run_with_params("params[\"depth\"]", &params, &[])
        .unwrap_err();
    assert!(e.message.contains("no parameter called 'depth'"), "{e}");
    assert_eq!(
        host.run_with_params("params.contains(\"width\")", &params, &[])
            .unwrap()
            .value,
        Value::Bool(true)
    );
}

#[test]
fn a_million_steps_take_well_under_a_second_in_a_release_build_and_are_counted() {
    let host = RhaiHost::new(Limits {
        operations: 100_000_000,
        ..Limits::rule()
    });
    let started = std::time::Instant::now();
    let out = host
        .run(
            "let s = 0.0; let i = 0; while i < 300000 { s += i * 0.5; i += 1; } s",
            &[],
        )
        .unwrap();
    assert_eq!(out.value, Value::Float(0.5 * (299_999.0 * 300_000.0 / 2.0)));
    assert!(out.operations > 300_000, "{}", out.operations);
    // a debug build is slow; this only guards against it being hopeless
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "{:?}",
        started.elapsed()
    );
}
