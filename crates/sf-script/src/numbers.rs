//! The numbers a script computes with: what Rhai has, and what Python had that it lacks.
//!
//! Where Python and Rhai disagree, the script gets both: Rhai's own (`%`, `/` on integers,
//! `round`) stay as Rhai defines them, and the Python ones are there under their own names
//! (`floor_div`, `floor_mod`, `round_even`). Every one is compared with Python on a seeded set
//! (oracle/script_numbers.json).

use rhai::{Engine, EvalAltResult, Position};
use sf_core::expr::{py_floor_div, py_hypot, py_mod, py_round};

type Fail = Box<EvalAltResult>;

fn fail(message: impl Into<String>) -> Fail {
    EvalAltResult::ErrorRuntime(message.into().into(), Position::NONE).into()
}

fn int_floor_div(a: i64, b: i64) -> Result<i64, Fail> {
    if b == 0 {
        return Err(fail("division by zero"));
    }
    let q = a
        .checked_div(b)
        .ok_or_else(|| fail("integer overflow in floor_div"))?;
    Ok(if a % b != 0 && ((a < 0) != (b < 0)) {
        q - 1
    } else {
        q
    })
}

fn int_floor_mod(a: i64, b: i64) -> Result<i64, Fail> {
    if b == 0 {
        return Err(fail("division by zero"));
    }
    let m = a.checked_rem(b).unwrap_or(0);
    Ok(if m != 0 && ((m < 0) != (b < 0)) {
        m + b
    } else {
        m
    })
}

fn real(r: Result<f64, sf_core::expr::ExprError>) -> Result<f64, Fail> {
    r.map_err(|e| fail(e.to_string()))
}

/// `atanh`, from `log1p` of `2a/(1-a)`. Rust's own
/// `atanh` is wrong in the 13th digit for numbers near -1. This is within one unit of the
/// last digit of the C library's, and the test says how often it is that one off.
fn atanh(x: f64) -> f64 {
    let a = x.abs();
    if a.is_nan() || a > 1.0 {
        return f64::NAN;
    }
    if a == 1.0 {
        return x / 0.0;
    }
    if a < 3.725_290_298_461_914e-9 {
        return x;
    }
    let t = 0.5 * ((a + a) / (1.0 - a)).ln_1p();
    t.copysign(x)
}

/// Whole-number arithmetic that stops on overflow, written here so that the error carries the
/// line it happened on (Rhai's own fast path for these loses it).
fn checked_integers(engine: &mut Engine) {
    engine.register_fn("+", |a: i64, b: i64| {
        a.checked_add(b)
            .ok_or_else(|| fail(format!("Addition overflow: {a} + {b}")))
    });
    engine.register_fn("-", |a: i64, b: i64| {
        a.checked_sub(b)
            .ok_or_else(|| fail(format!("Subtraction overflow: {a} - {b}")))
    });
    engine.register_fn("*", |a: i64, b: i64| {
        a.checked_mul(b)
            .ok_or_else(|| fail(format!("Multiplication overflow: {a} * {b}")))
    });
    engine.register_fn("/", |a: i64, b: i64| {
        if b == 0 {
            Err(fail(format!("Division by zero: {a} / {b}")))
        } else {
            a.checked_div(b)
                .ok_or_else(|| fail(format!("Division overflow: {a} / {b}")))
        }
    });
    engine.register_fn("%", |a: i64, b: i64| {
        if b == 0 {
            Err(fail(format!("Division by zero: {a} % {b}")))
        } else {
            a.checked_rem(b)
                .ok_or_else(|| fail(format!("Remainder overflow: {a} % {b}")))
        }
    });
    engine.register_fn("-", |a: i64| {
        a.checked_neg()
            .ok_or_else(|| fail(format!("Negation overflow: -({a})")))
    });
    engine.register_fn("abs", |a: i64| {
        a.checked_abs()
            .ok_or_else(|| fail(format!("Absolute value overflow: abs({a})")))
    });
}

pub fn register(engine: &mut Engine) {
    checked_integers(engine);
    engine.register_fn("hypot", |a: f64, b: f64| py_hypot(&[a, b]));
    engine.register_fn("atanh", atanh);
    engine.register_fn("floor_div", int_floor_div);
    engine.register_fn("floor_div", |a: f64, b: f64| real(py_floor_div(a, b)));
    engine.register_fn("floor_div", |a: i64, b: f64| {
        real(py_floor_div(a as f64, b))
    });
    engine.register_fn("floor_div", |a: f64, b: i64| {
        real(py_floor_div(a, b as f64))
    });
    engine.register_fn("floor_mod", int_floor_mod);
    engine.register_fn("floor_mod", |a: f64, b: f64| real(py_mod(a, b)));
    engine.register_fn("floor_mod", |a: i64, b: f64| real(py_mod(a as f64, b)));
    engine.register_fn("floor_mod", |a: f64, b: i64| real(py_mod(a, b as f64)));

    // Python's round(): halves go to the even neighbour. Without digits it gives an integer.
    engine.register_fn("round_even", |x: f64| -> Result<i64, Fail> {
        let r = real(py_round(x, None))?;
        if r.is_finite() && r.abs() < i64::MAX as f64 {
            Ok(r as i64)
        } else {
            Err(fail(
                "round_even: the result is outside what a script integer holds",
            ))
        }
    });
    engine.register_fn("round_even", |x: f64, digits: i64| -> Result<f64, Fail> {
        if digits < 0 {
            return Err(fail("round_even: digits cannot be negative"));
        }
        real(py_round(x, Some(digits as f64)))
    });
    engine.register_fn("round_even", |x: i64| x);

    // names Python has for what Rhai calls something else
    engine.register_fn("ceil", f64::ceil);
    engine.register_fn("atan2", f64::atan2);
    engine.register_fn("log10", f64::log10);
    engine.register_fn("pow", f64::powf);
    engine.register_fn("radians", f64::to_radians);
    engine.register_fn("degrees", f64::to_degrees);
}
