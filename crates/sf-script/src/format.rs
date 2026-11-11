//! Python's `%` formatting, for the part of it a rule or a code feature needs, digit for digit.
//!
//! `"%d x %.1f" % [n, w]`, or `fmt("%5.2f", x)`. Floats are written from their exact value
//! (Rust and Python both round the exact decimal expansion, half to even), so the same number
//! gives the same text. What is not here (`%r` of a text, the `#` flag, `*` widths) is an error
//! that says so, never a different answer.

use sf_core::params::py_float_repr;

/// One value handed to a format.
#[derive(Debug, Clone, PartialEq)]
pub enum Arg {
    Int(i64),
    Float(f64),
    Str(String),
    Bool(bool),
    /// Anything else, already turned into text (`%s` only).
    Other(String),
}

#[derive(Default)]
struct Spec {
    minus: bool,
    plus: bool,
    space: bool,
    zero: bool,
    width: usize,
    precision: Option<usize>,
}

fn pad(spec: &Spec, sign: &str, body: &str, numeric: bool, zero_ok: bool) -> String {
    let len = sign.chars().count() + body.chars().count();
    if len >= spec.width {
        return format!("{sign}{body}");
    }
    let fill = spec.width - len;
    if spec.minus {
        format!("{sign}{body}{}", " ".repeat(fill))
    } else if spec.zero && numeric && zero_ok {
        format!("{sign}{}{body}", "0".repeat(fill))
    } else {
        format!("{}{sign}{body}", " ".repeat(fill))
    }
}

fn sign_of(negative: bool, spec: &Spec) -> &'static str {
    if negative {
        "-"
    } else if spec.plus {
        "+"
    } else if spec.space {
        " "
    } else {
        ""
    }
}

/// `1.5e5` as Rust writes it becomes Python's `1.5e+05`.
fn python_exponent(mantissa: &str, exp: i32, upper: bool) -> String {
    let e = if upper { 'E' } else { 'e' };
    format!(
        "{mantissa}{e}{}{:02}",
        if exp < 0 { '-' } else { '+' },
        exp.abs()
    )
}

fn split_exponent(text: &str) -> (&str, i32) {
    let (m, e) = text.split_once('e').unwrap_or((text, "0"));
    (m, e.parse().unwrap_or(0))
}

fn strip_zeros(text: &str) -> String {
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text.to_owned()
    }
}

fn float_body(conv: char, x: f64, precision: Option<usize>) -> String {
    let upper = conv.is_ascii_uppercase();
    if x.is_nan() {
        return if upper { "NAN" } else { "nan" }.to_owned();
    }
    if x.is_infinite() {
        return if upper { "INF" } else { "inf" }.to_owned();
    }
    match conv.to_ascii_lowercase() {
        'f' => format!("{:.*}", precision.unwrap_or(6), x),
        'e' => {
            let text = format!("{:.*e}", precision.unwrap_or(6), x);
            let (m, e) = split_exponent(&text);
            python_exponent(m, e, upper)
        }
        _ => {
            let p = precision.unwrap_or(6).max(1);
            let text = format!("{:.*e}", p - 1, x);
            let (m, e) = split_exponent(&text);
            if e < -4 || e >= p as i32 {
                python_exponent(&strip_zeros(m), e, upper)
            } else {
                let decimals = (p as i32 - 1 - e).max(0) as usize;
                strip_zeros(&format!("{x:.decimals$}"))
            }
        }
    }
}

fn type_name(a: &Arg) -> &'static str {
    match a {
        Arg::Int(_) => "int",
        Arg::Float(_) => "float",
        Arg::Str(_) | Arg::Other(_) => "str",
        Arg::Bool(_) => "bool",
    }
}

fn as_real(conv: char, a: &Arg) -> Result<f64, String> {
    match a {
        Arg::Int(i) => Ok(*i as f64),
        Arg::Float(f) => Ok(*f),
        Arg::Bool(b) => Ok(f64::from(u8::from(*b))),
        other => Err(format!(
            "%{conv} format: a real number is required, not {}",
            type_name(other)
        )),
    }
}

fn as_integer(conv: char, a: &Arg, whole_only: bool) -> Result<i64, String> {
    match a {
        Arg::Int(i) => Ok(*i),
        Arg::Bool(b) => Ok(i64::from(*b)),
        Arg::Float(f) if !whole_only => {
            if f.is_nan() {
                Err("cannot convert float NaN to integer".to_owned())
            } else if f.is_infinite() {
                Err("cannot convert float infinity to integer".to_owned())
            } else if f.abs() >= i64::MAX as f64 {
                Err(format!(
                    "%{conv} format: the number is outside what a script integer holds"
                ))
            } else {
                Ok(f.trunc() as i64)
            }
        }
        other => Err(format!(
            "%{conv} format: {} is required, not {}",
            if whole_only {
                "an integer"
            } else {
                "a real number"
            },
            type_name(other)
        )),
    }
}

/// `format % args`, as Python writes it.
pub fn py_format(format: &str, args: &[Arg]) -> Result<String, String> {
    let mut out = String::new();
    let chars: Vec<char> = format.chars().collect();
    let (mut i, mut used) = (0, 0);
    while i < chars.len() {
        if chars[i] != '%' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        i += 1;
        let mut spec = Spec::default();
        while i < chars.len() && "-+ 0#".contains(chars[i]) {
            match chars[i] {
                '-' => spec.minus = true,
                '+' => spec.plus = true,
                ' ' => spec.space = true,
                '0' => spec.zero = true,
                _ => return Err("the # flag is not supported in a format".to_owned()),
            }
            i += 1;
        }
        let digits = |i: &mut usize| {
            let start = *i;
            while *i < chars.len() && chars[*i].is_ascii_digit() {
                *i += 1;
            }
            chars[start..*i].iter().collect::<String>()
        };
        if i < chars.len() && chars[i] == '*' {
            return Err("a * width is not supported in a format".to_owned());
        }
        let w = digits(&mut i);
        if !w.is_empty() {
            spec.width = w.parse().map_err(|_| "the width is too large".to_owned())?;
        }
        if i < chars.len() && chars[i] == '.' {
            i += 1;
            let p = digits(&mut i);
            spec.precision = Some(if p.is_empty() {
                0
            } else {
                p.parse()
                    .map_err(|_| "the precision is too large".to_owned())?
            });
        }
        while i < chars.len() && "hlL".contains(chars[i]) {
            i += 1;
        }
        let Some(&conv) = chars.get(i) else {
            return Err("incomplete format".to_owned());
        };
        i += 1;
        if conv == '%' {
            out.push('%');
            continue;
        }
        let Some(arg) = args.get(used) else {
            return Err("not enough arguments for format string".to_owned());
        };
        used += 1;
        match conv {
            'd' | 'i' | 'u' => {
                let n = as_integer(conv, arg, false)?;
                let mut body = n.unsigned_abs().to_string();
                if let Some(p) = spec.precision
                    && body.len() < p
                {
                    body = format!("{}{body}", "0".repeat(p - body.len()));
                }
                out.push_str(&pad(&spec, sign_of(n < 0, &spec), &body, true, true));
            }
            'x' | 'X' | 'o' => {
                let n = as_integer(conv, arg, true)?;
                let mut body = match conv {
                    'x' => format!("{:x}", n.unsigned_abs()),
                    'X' => format!("{:X}", n.unsigned_abs()),
                    _ => format!("{:o}", n.unsigned_abs()),
                };
                if let Some(p) = spec.precision
                    && body.len() < p
                {
                    body = format!("{}{body}", "0".repeat(p - body.len()));
                }
                out.push_str(&pad(&spec, sign_of(n < 0, &spec), &body, true, true));
            }
            'f' | 'F' | 'e' | 'E' | 'g' | 'G' => {
                let x = as_real(conv, arg)?;
                let body = float_body(conv, x.abs(), spec.precision);
                let negative = x.is_sign_negative() && !x.is_nan();
                out.push_str(&pad(&spec, sign_of(negative, &spec), &body, true, true));
            }
            's' | 'r' => {
                let text = match arg {
                    Arg::Int(n) => n.to_string(),
                    Arg::Float(f) => py_float_repr_any(*f),
                    Arg::Bool(true) => "True".to_owned(),
                    Arg::Bool(false) => "False".to_owned(),
                    Arg::Str(s) if conv == 's' => s.clone(),
                    Arg::Other(s) if conv == 's' => s.clone(),
                    _ => return Err("%r of a text is not supported in a format".to_owned()),
                };
                let text = match spec.precision {
                    Some(p) => text.chars().take(p).collect(),
                    None => text,
                };
                out.push_str(&pad(&spec, "", &text, false, false));
            }
            'c' => {
                let text = match arg {
                    Arg::Int(n) => u32::try_from(*n)
                        .ok()
                        .and_then(char::from_u32)
                        .map(String::from)
                        .ok_or_else(|| "%c arg not in range".to_owned())?,
                    Arg::Str(s) if s.chars().count() == 1 => s.clone(),
                    _ => return Err("%c requires int or char".to_owned()),
                };
                out.push_str(&pad(&spec, "", &text, false, false));
            }
            other => return Err(format!("unsupported format character '{other}'")),
        }
    }
    if used < args.len() {
        return Err("not all arguments converted during string formatting".to_owned());
    }
    Ok(out)
}

/// `str(float)`: `repr`, with `inf` and `nan` as Python writes them.
pub fn py_float_repr_any(x: f64) -> String {
    if x.is_nan() {
        "nan".to_owned()
    } else if x.is_infinite() {
        if x < 0.0 { "-inf" } else { "inf" }.to_owned()
    } else {
        py_float_repr(x)
    }
}
