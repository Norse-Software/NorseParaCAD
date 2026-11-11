//! Parameter expressions: parse, check and evaluate.
//!
//! Old documents store every number as an expression string ("w / 2 - t",
//! "2 in", "sin(30 deg)"). They were evaluated with Python's operator rules, so
//! a file written by the old app must give the same numbers here. This module
//! therefore follows those rules on purpose: `//` and `%` floor towards minus
//! infinity, `**` binds tighter than a unary minus on its left, comparisons
//! chain, `round` goes to the even neighbour, and unit suffixes are found the
//! way the old text rewriting found them (see [`strip_units`]).
//!
//! Only a small, safe language exists: numbers, names, arithmetic, comparison,
//! `a if c else b`, tuples as call arguments, and a fixed set of functions.
//! Nothing is ever executed.

use std::collections::HashMap;
use std::fmt;

/// Why an expression could not be turned into a number. The text is what the
/// user sees, and for common mistakes it is the old app's wording.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExprError(pub String);

impl fmt::Display for ExprError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ExprError {}

fn err<T>(text: impl Into<String>) -> Result<T, ExprError> {
    Err(ExprError(text.into()))
}

/// Functions callable from an expression. Trigonometry works in degrees.
pub const FUNCTIONS: [&str; 20] = [
    "abs", "acos", "asin", "atan", "atan2", "ceil", "cos", "exp", "floor", "hypot", "ln", "log",
    "max", "min", "pow", "round", "sign", "sin", "sqrt", "tan",
];

/// Named constants. A parameter may not take these names.
pub const CONSTANTS: [(&str, f64); 2] = [("pi", std::f64::consts::PI), ("e", std::f64::consts::E)];

/// Unit suffixes and their size in document units (millimetres and degrees).
pub const UNITS: [(&str, f64); 9] = [
    ("mm", 1.0),
    ("cm", 10.0),
    ("m", 1000.0),
    ("in", 25.4),
    ("inch", 25.4),
    ("thou", 0.0254),
    ("mil", 0.0254),
    ("deg", 1.0),
    ("rad", 180.0 / std::f64::consts::PI),
];

fn is_function(name: &str) -> bool {
    FUNCTIONS.contains(&name)
}

fn constant(name: &str) -> Option<f64> {
    CONSTANTS.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
}

/// Round to 12 significant digits, the way `%.12g` does before re-parsing.
fn round12(x: f64) -> f64 {
    if x == 0.0 || !x.is_finite() {
        return x;
    }
    format!("{x:.11e}").parse().unwrap_or(x)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Rewrite `12mm` / `30 deg` into `12 * 1` / `30 * 1`.
///
/// A unit counts when it follows a digit, a closing bracket or whitespace
/// (optionally with spaces in between) and is not the start of a longer word.
/// That is exactly what the old text rewriting did, including its side effect:
/// a bare name like `m` or `in` after a space is taken for a unit. Files rely
/// on this, so it is kept.
pub fn strip_units(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut units: Vec<(&str, f64)> = UNITS.to_vec();
    units.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
    let mut out = String::with_capacity(text.len() + 8);
    let mut i = 0;
    while i < chars.len() {
        let behind_ok = i > 0
            && (chars[i - 1].is_ascii_digit()
                || chars[i - 1] == ')'
                || chars[i - 1].is_whitespace());
        if behind_ok {
            let mut j = i;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            let hit = units.iter().find(|(name, _)| {
                let n: Vec<char> = name.chars().collect();
                chars.len() >= j + n.len()
                    && chars[j..j + n.len()] == n[..]
                    && chars.get(j + n.len()).is_none_or(|c| !is_word(*c))
            });
            if let Some((name, factor)) = hit {
                out.push_str(&format!(" * {}", fmt_g12(*factor)));
                i = j + name.chars().count();
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// `%.12g` formatting, enough for the factors above.
fn fmt_g12(x: f64) -> String {
    let r = round12(x);
    let s = format!("{r}");
    s
}

// ---------------------------------------------------------------- syntax tree

#[derive(Debug, Clone, Copy, PartialEq)]
enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    FloorDiv,
    Mod,
    Pow,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum CmpOp {
    Lt,
    Gt,
    Le,
    Ge,
    Eq,
    Ne,
}

#[derive(Debug, Clone)]
enum Node {
    Num(f64),
    Str,
    NoneC,
    Complex,
    Name(String),
    Neg(Box<Node>),
    Pos(Box<Node>),
    Bin(Box<Node>, BinOp, Box<Node>),
    Compare(Box<Node>, Vec<CmpOp>, Vec<Node>),
    IfExp(Box<Node>, Box<Node>, Box<Node>),
    Call(Box<Node>, Vec<Node>, Vec<Node>),
    Tuple(Vec<Node>),
    /// An allowed node (a binary operation, a comparison) that holds a
    /// refused operator. It is never reported itself, only what is inside.
    Wrap(Vec<Node>),
    /// Something the old checker names and refuses. Children are kept so that
    /// names inside still count as references.
    Disallowed(&'static str, Vec<Node>),
}

impl Node {
    fn children(&self) -> Vec<&Node> {
        match self {
            Node::Num(_) | Node::Str | Node::NoneC | Node::Complex | Node::Name(_) => vec![],
            Node::Neg(a) | Node::Pos(a) => vec![a],
            Node::Bin(a, _, b) => vec![a, b],
            Node::Compare(a, _, rest) => std::iter::once(&**a).chain(rest.iter()).collect(),
            Node::IfExp(a, b, c) => vec![a, b, c],
            Node::Call(f, args, kws) => std::iter::once(&**f)
                .chain(args.iter())
                .chain(kws.iter())
                .collect(),
            Node::Tuple(items) => items.iter().collect(),
            Node::Disallowed(_, kids) | Node::Wrap(kids) => kids.iter().collect(),
        }
    }
}

// ------------------------------------------------------------------ tokenizer

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Imag,
    Str(bool),
    Name(String),
    Op(&'static str),
}

const OPS: [&str; 31] = [
    "**", "//", "<<", ">>", "<=", ">=", "==", "!=", "+", "-", "*", "/", "%", "<", ">", "(", ")",
    ",", "@", "&", "|", "^", "~", "[", "]", "{", "}", ".", ":", "=", ";",
];

fn lex(text: &str) -> Result<Vec<Tok>, ()> {
    let c: Vec<char> = text.chars().collect();
    let mut toks = Vec::new();
    let mut i = 0;
    let mut depth = 0i32;
    while i < c.len() {
        let ch = c[i];
        if ch == ' ' || ch == '\t' || ch == '\x0c' {
            i += 1;
        } else if ch == '\n' || ch == '\r' {
            if depth > 0 {
                i += 1;
            } else if c[i..].iter().all(|x| x.is_whitespace()) {
                i = c.len();
            } else {
                return Err(());
            }
        } else if ch == '#' {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
        } else if ch.is_ascii_digit()
            || (ch == '.' && c.get(i + 1).is_some_and(|d| d.is_ascii_digit()))
        {
            let (tok, next) = lex_number(&c, i)?;
            toks.push(tok);
            i = next;
        } else if ch == '_' || ch.is_alphabetic() {
            let start = i;
            while i < c.len() && is_word(c[i]) {
                i += 1;
            }
            let word: String = c[start..i].iter().collect();
            if matches!(c.get(i), Some('\'') | Some('"'))
                && word.len() <= 2
                && word.chars().all(|x| "rRuUbBfF".contains(x))
            {
                let fstr = word.to_lowercase().contains('f');
                i = lex_string(&c, i)?;
                toks.push(Tok::Str(fstr));
            } else {
                toks.push(Tok::Name(word));
            }
        } else if ch == '\'' || ch == '"' {
            i = lex_string(&c, i)?;
            toks.push(Tok::Str(false));
        } else {
            let rest: String = c[i..c.len().min(i + 2)].iter().collect();
            match OPS.iter().find(|op| rest.starts_with(**op)) {
                Some(op) => {
                    match *op {
                        "(" | "[" | "{" => depth += 1,
                        ")" | "]" | "}" => depth -= 1,
                        _ => {}
                    }
                    toks.push(Tok::Op(op));
                    i += op.len();
                }
                None => return Err(()),
            }
        }
    }
    Ok(toks)
}

fn lex_string(c: &[char], start: usize) -> Result<usize, ()> {
    let quote = c[start];
    let mut i = start + 1;
    while i < c.len() {
        if c[i] == '\\' {
            i += 2;
        } else if c[i] == quote {
            return Ok(i + 1);
        } else if c[i] == '\n' {
            return Err(());
        } else {
            i += 1;
        }
    }
    Err(())
}

fn lex_number(c: &[char], start: usize) -> Result<(Tok, usize), ()> {
    let mut i = start;
    let digits = |i: &mut usize, ok: fn(char) -> bool| -> Result<String, ()> {
        let mut s = String::new();
        let mut last_us = true;
        while *i < c.len() && (ok(c[*i]) || c[*i] == '_') {
            if c[*i] == '_' {
                if last_us {
                    return Err(());
                }
                last_us = true;
            } else {
                s.push(c[*i]);
                last_us = false;
            }
            *i += 1;
        }
        if last_us && !s.is_empty() {
            return Err(());
        }
        Ok(s)
    };
    if c[i] == '0' && matches!(c.get(i + 1), Some('x' | 'X' | 'o' | 'O' | 'b' | 'B')) {
        let radix = match c[i + 1].to_ascii_lowercase() {
            'x' => 16,
            'o' => 8,
            _ => 2,
        };
        i += 2;
        let s = digits(&mut i, |ch| ch.is_ascii_hexdigit())?;
        let v = u128::from_str_radix(&s, radix).map_err(|_| ())?;
        if c.get(i).is_some_and(|ch| is_word(*ch)) {
            return Err(());
        }
        return Ok((Tok::Num(v as f64), i));
    }
    let int = digits(&mut i, |ch| ch.is_ascii_digit())?;
    let mut text = int.clone();
    let mut is_float = false;
    if c.get(i) == Some(&'.') {
        is_float = true;
        i += 1;
        let frac = digits(&mut i, |ch| ch.is_ascii_digit())?;
        text.push('.');
        text.push_str(&frac);
    }
    if matches!(c.get(i), Some('e' | 'E')) {
        let mut j = i + 1;
        let mut exp = String::from("e");
        if matches!(c.get(j), Some('+' | '-')) {
            exp.push(c[j]);
            j += 1;
        }
        if c.get(j).is_some_and(|ch| ch.is_ascii_digit()) {
            let d = digits(&mut j, |ch| ch.is_ascii_digit())?;
            exp.push_str(&d);
            text.push_str(&exp);
            is_float = true;
            i = j;
        } else {
            return Err(());
        }
    }
    let _ = is_float;
    if matches!(c.get(i), Some('j' | 'J')) {
        i += 1;
        if c.get(i).is_some_and(|ch| is_word(*ch)) {
            return Err(());
        }
        return Ok((Tok::Imag, i));
    }
    if c.get(i).is_some_and(|ch| is_word(*ch)) {
        return Err(());
    }
    let text = if text.starts_with('.') {
        format!("0{text}")
    } else {
        text
    };
    let text = text.replace(".e", ".0e");
    let text = if text.ends_with('.') {
        format!("{text}0")
    } else {
        text
    };
    Ok((Tok::Num(text.parse::<f64>().map_err(|_| ())?), i))
}

// --------------------------------------------------------------------- parser

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
}

type P<T> = Result<T, ()>;

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn op(&mut self, s: &str) -> bool {
        if matches!(self.peek(), Some(Tok::Op(o)) if *o == s) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn kw(&mut self, s: &str) -> bool {
        if matches!(self.peek(), Some(Tok::Name(n)) if n == s) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn peek_kw(&self, s: &str) -> bool {
        matches!(self.peek(), Some(Tok::Name(n)) if n == s)
    }

    /// expression := or_test ['if' or_test 'else' expression] | lambda
    fn expression(&mut self) -> P<Node> {
        if self.kw("lambda") {
            // parameters are not parsed in detail; any valid body is enough
            while !self.op(":") {
                if self.pos >= self.toks.len() {
                    return Err(());
                }
                self.pos += 1;
            }
            let body = self.expression()?;
            return Ok(Node::Disallowed("Lambda", vec![body]));
        }
        let body = self.or_test()?;
        if self.kw("if") {
            let test = self.or_test()?;
            if !self.kw("else") {
                return Err(());
            }
            let orelse = self.expression()?;
            return Ok(Node::IfExp(
                Box::new(test),
                Box::new(body),
                Box::new(orelse),
            ));
        }
        Ok(body)
    }

    fn or_test(&mut self) -> P<Node> {
        let mut items = vec![self.and_test()?];
        while self.kw("or") {
            items.push(self.and_test()?);
        }
        Ok(if items.len() == 1 {
            items.remove(0)
        } else {
            Node::Disallowed("BoolOp", items)
        })
    }

    fn and_test(&mut self) -> P<Node> {
        let mut items = vec![self.not_test()?];
        while self.kw("and") {
            items.push(self.not_test()?);
        }
        Ok(if items.len() == 1 {
            items.remove(0)
        } else {
            Node::Disallowed("BoolOp", items)
        })
    }

    fn not_test(&mut self) -> P<Node> {
        if self.kw("not") {
            let inner = self.not_test()?;
            // the operator node comes before the operand in a breadth-first walk
            return Ok(Node::Wrap(vec![Node::Disallowed("Not", vec![]), inner]));
        }
        self.comparison()
    }

    fn comparison(&mut self) -> P<Node> {
        let first = self.bit_or()?;
        let mut ops = Vec::new();
        let mut rest = Vec::new();
        let mut bad: Vec<&'static str> = Vec::new();
        loop {
            let op = match self.peek() {
                Some(Tok::Op("<")) => Some(CmpOp::Lt),
                Some(Tok::Op(">")) => Some(CmpOp::Gt),
                Some(Tok::Op("<=")) => Some(CmpOp::Le),
                Some(Tok::Op(">=")) => Some(CmpOp::Ge),
                Some(Tok::Op("==")) => Some(CmpOp::Eq),
                Some(Tok::Op("!=")) => Some(CmpOp::Ne),
                _ => None,
            };
            if let Some(op) = op {
                self.pos += 1;
                ops.push(op);
                rest.push(self.bit_or()?);
            } else if self.peek_kw("is") {
                self.pos += 1;
                bad.push(if self.kw("not") { "IsNot" } else { "Is" });
                rest.push(self.bit_or()?);
            } else if self.peek_kw("in") {
                self.pos += 1;
                bad.push("In");
                rest.push(self.bit_or()?);
            } else {
                break;
            }
        }
        if rest.is_empty() {
            return Ok(first);
        }
        if bad.is_empty() {
            return Ok(Node::Compare(Box::new(first), ops, rest));
        }
        let mut kids = vec![first];
        kids.extend(bad.into_iter().map(|b| Node::Disallowed(b, vec![])));
        kids.extend(rest);
        Ok(Node::Wrap(kids))
    }

    fn bin_level(
        &mut self,
        ops: &[(&'static str, Option<BinOp>, &'static str)],
        next: fn(&mut Self) -> P<Node>,
    ) -> P<Node> {
        let mut left = next(self)?;
        'outer: loop {
            for (sym, op, name) in ops {
                if self.op(sym) {
                    let right = next(self)?;
                    left = match op {
                        Some(op) => Node::Bin(Box::new(left), *op, Box::new(right)),
                        None => Node::Wrap(vec![left, Node::Disallowed(name, vec![]), right]),
                    };
                    continue 'outer;
                }
            }
            return Ok(left);
        }
    }

    fn bit_or(&mut self) -> P<Node> {
        self.bin_level(&[("|", None, "BitOr")], Self::bit_xor)
    }
    fn bit_xor(&mut self) -> P<Node> {
        self.bin_level(&[("^", None, "BitXor")], Self::bit_and)
    }
    fn bit_and(&mut self) -> P<Node> {
        self.bin_level(&[("&", None, "BitAnd")], Self::shift)
    }
    fn shift(&mut self) -> P<Node> {
        self.bin_level(
            &[("<<", None, "LShift"), (">>", None, "RShift")],
            Self::arith,
        )
    }
    fn arith(&mut self) -> P<Node> {
        self.bin_level(
            &[("+", Some(BinOp::Add), ""), ("-", Some(BinOp::Sub), "")],
            Self::term,
        )
    }
    fn term(&mut self) -> P<Node> {
        self.bin_level(
            &[
                ("*", Some(BinOp::Mul), ""),
                ("/", Some(BinOp::Div), ""),
                ("//", Some(BinOp::FloorDiv), ""),
                ("%", Some(BinOp::Mod), ""),
                ("@", None, "MatMult"),
            ],
            Self::factor,
        )
    }

    fn factor(&mut self) -> P<Node> {
        if self.op("-") {
            return Ok(Node::Neg(Box::new(self.factor()?)));
        }
        if self.op("+") {
            return Ok(Node::Pos(Box::new(self.factor()?)));
        }
        if self.op("~") {
            let inner = self.factor()?;
            return Ok(Node::Wrap(vec![Node::Disallowed("Invert", vec![]), inner]));
        }
        self.power()
    }

    fn power(&mut self) -> P<Node> {
        let base = self.primary()?;
        if self.op("**") {
            let exp = self.factor()?;
            return Ok(Node::Bin(Box::new(base), BinOp::Pow, Box::new(exp)));
        }
        Ok(base)
    }

    fn primary(&mut self) -> P<Node> {
        let mut node = self.atom()?;
        loop {
            if self.op("(") {
                let (args, kws) = self.call_args()?;
                node = Node::Call(Box::new(node), args, kws);
            } else if self.op("[") {
                let index = self.expression()?;
                if !self.op("]") {
                    return Err(());
                }
                node = Node::Disallowed("Subscript", vec![node, index]);
            } else if self.op(".") {
                match self.peek() {
                    Some(Tok::Name(_)) => self.pos += 1,
                    _ => return Err(()),
                }
                node = Node::Disallowed("Attribute", vec![node]);
            } else {
                return Ok(node);
            }
        }
    }

    fn call_args(&mut self) -> P<(Vec<Node>, Vec<Node>)> {
        let mut args = Vec::new();
        let mut kws = Vec::new();
        if self.op(")") {
            return Ok((args, kws));
        }
        loop {
            let is_kw = matches!(self.toks.get(self.pos), Some(Tok::Name(_)))
                && matches!(self.toks.get(self.pos + 1), Some(Tok::Op("=")));
            if is_kw {
                self.pos += 2;
                kws.push(Node::Disallowed("keyword", vec![self.expression()?]));
            } else {
                args.push(self.expression()?);
            }
            if self.op(",") {
                if self.op(")") {
                    break;
                }
            } else if self.op(")") {
                break;
            } else {
                return Err(());
            }
        }
        Ok((args, kws))
    }

    fn atom(&mut self) -> P<Node> {
        let tok = self.peek().cloned().ok_or(())?;
        self.pos += 1;
        match tok {
            Tok::Num(v) => Ok(Node::Num(v)),
            Tok::Imag => Ok(Node::Complex),
            Tok::Str(true) => Ok(Node::Disallowed("JoinedStr", vec![])),
            Tok::Str(false) => Ok(Node::Str),
            Tok::Name(n) => match n.as_str() {
                "True" => Ok(Node::Num(1.0)),
                "False" => Ok(Node::Num(0.0)),
                "None" => Ok(Node::NoneC),
                "if" | "else" | "and" | "or" | "not" | "in" | "is" | "lambda" | "for" | "while"
                | "def" | "class" | "return" | "import" | "from" | "with" | "as" | "pass"
                | "del" | "try" | "except" | "finally" | "raise" | "assert" | "global"
                | "nonlocal" | "yield" | "await" | "async" | "break" | "continue" | "elif" => {
                    Err(())
                }
                _ => Ok(Node::Name(n)),
            },
            Tok::Op("(") => {
                if self.op(")") {
                    return Ok(Node::Tuple(vec![]));
                }
                let first = self.expression()?;
                if self.op(")") {
                    return Ok(first);
                }
                let mut items = vec![first];
                while self.op(",") {
                    if matches!(self.peek(), Some(Tok::Op(")"))) {
                        break;
                    }
                    items.push(self.expression()?);
                }
                if !self.op(")") {
                    return Err(());
                }
                Ok(Node::Tuple(items))
            }
            Tok::Op("[") => {
                let mut items = Vec::new();
                if !self.op("]") {
                    loop {
                        items.push(self.expression()?);
                        if self.op(",") {
                            if self.op("]") {
                                break;
                            }
                        } else if self.op("]") {
                            break;
                        } else {
                            return Err(());
                        }
                    }
                }
                Ok(Node::Disallowed("List", items))
            }
            Tok::Op("{") => {
                let mut keys = Vec::new();
                let mut values = Vec::new();
                if self.op("}") {
                    return Ok(Node::Disallowed("Dict", vec![]));
                }
                let first = self.expression()?;
                if self.op(":") {
                    keys.push(first);
                    values.push(self.expression()?);
                    while self.op(",") {
                        if matches!(self.peek(), Some(Tok::Op("}"))) {
                            break;
                        }
                        keys.push(self.expression()?);
                        if !self.op(":") {
                            return Err(());
                        }
                        values.push(self.expression()?);
                    }
                    if !self.op("}") {
                        return Err(());
                    }
                    keys.extend(values);
                    return Ok(Node::Disallowed("Dict", keys));
                }
                let mut items = vec![first];
                while self.op(",") {
                    if matches!(self.peek(), Some(Tok::Op("}"))) {
                        break;
                    }
                    items.push(self.expression()?);
                }
                if !self.op("}") {
                    return Err(());
                }
                Ok(Node::Disallowed("Set", items))
            }
            _ => Err(()),
        }
    }
}

fn parse(text: &str) -> Result<Node, ()> {
    // ast.parse in eval mode refuses leading blanks
    if text.starts_with(' ') || text.starts_with('\t') {
        return Err(());
    }
    let toks = lex(text)?;
    if toks.is_empty() {
        return Err(());
    }
    let mut p = Parser { toks, pos: 0 };
    let node = p.expression()?;
    if p.pos != p.toks.len() {
        return Err(());
    }
    Ok(node)
}

// ------------------------------------------------------------ names and checks

/// Breadth-first walk, like the old checker, so the first problem found is the
/// same one it reported.
fn walk(root: &Node) -> Vec<&Node> {
    let mut queue = std::collections::VecDeque::from([root]);
    let mut out = Vec::new();
    while let Some(node) = queue.pop_front() {
        out.push(node);
        queue.extend(node.children());
    }
    out
}

/// Names an expression depends on, in the order the old walk found them.
/// Functions and constants are not dependencies. An expression that does not
/// parse has none.
pub fn referenced_names(expression: &str) -> Vec<String> {
    let Ok(tree) = parse(&strip_units(expression)) else {
        return vec![];
    };
    let mut out: Vec<String> = Vec::new();
    for node in walk(&tree) {
        if let Node::Name(n) = node
            && !is_function(n)
            && constant(n).is_none()
            && !out.contains(n)
        {
            out.push(n.clone());
        }
    }
    out
}

fn check(tree: &Node) -> Result<(), ExprError> {
    for node in walk(tree) {
        if let Node::Disallowed(kind, _) = node {
            return err(format!("{kind} is not allowed in an expression"));
        }
        if let Node::Call(func, _, _) = node
            && !matches!(&**func, Node::Name(n) if is_function(n))
        {
            return err("unknown function in expression");
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ evaluation

#[derive(Debug, Clone)]
enum Value {
    Num(f64),
    Str,
    None,
    Complex,
    Tuple(Vec<Value>),
    Func,
}

fn py_repr(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::new();
    out.push(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

fn num(v: &Value) -> Result<f64, ExprError> {
    match v {
        Value::Num(x) => Ok(*x),
        _ => err("unsupported operand type(s)"),
    }
}

/// `hypot` of any number of values as Python computes it: the square root of the exact sum of the
/// squares, rounded once. The squares and their sum are held in two numbers each, so nothing is
/// lost before the root (the C library's `hypot` and a plain sum of squares are each off in the
/// last digit for some inputs).
pub fn py_hypot(values: &[f64]) -> f64 {
    if values.iter().any(|v| v.is_infinite()) {
        return f64::INFINITY;
    }
    if values.iter().any(|v| v.is_nan()) {
        return f64::NAN;
    }
    let big = values.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
    if big == 0.0 {
        return 0.0;
    }
    // scale by a power of two, which is exact, so the squares cannot overflow or vanish
    let scale = 2f64.powi(-(big.log2().floor() as i32));
    // the sum of the squares as a pair: a leading part and what it leaves out
    let (mut hi, mut lo) = (0.0_f64, 0.0_f64);
    for v in values {
        let x = v.abs() * scale;
        let (sq, err) = (x * x, x.mul_add(x, -(x * x)));
        let sum = hi + sq;
        let t = sum - hi;
        lo += (hi - (sum - t)) + (sq - t) + err;
        hi = sum;
    }
    let sum = hi + lo;
    lo -= sum - hi;
    hi = sum;
    let root = hi.sqrt();
    let correction = (-root).mul_add(root, hi) + lo;
    (root + correction / (2.0 * root)) / scale
}

pub fn py_mod(a: f64, b: f64) -> Result<f64, ExprError> {
    if b == 0.0 {
        return err("division by zero");
    }
    let mut m = a % b;
    if m != 0.0 {
        if (b < 0.0) != (m < 0.0) {
            m += b;
        }
    } else {
        m = 0.0_f64.copysign(b);
    }
    Ok(m)
}

pub fn py_floor_div(a: f64, b: f64) -> Result<f64, ExprError> {
    if b == 0.0 {
        return err("division by zero");
    }
    let m = a % b;
    let mut div = (a - m) / b;
    if m != 0.0 && (b < 0.0) != (m < 0.0) {
        div -= 1.0;
    }
    if div != 0.0 {
        let f = div.floor();
        Ok(if div - f > 0.5 { f + 1.0 } else { f })
    } else {
        Ok(0.0_f64.copysign(a / b))
    }
}

fn py_pow(x: f64, y: f64) -> Result<Value, ExprError> {
    if x == 0.0 && y < 0.0 {
        return err("division by zero");
    }
    if x < 0.0 && y.is_finite() && y.fract() != 0.0 {
        return Ok(Value::Complex);
    }
    let r = x.powf(y);
    if !r.is_finite() && x.is_finite() && y.is_finite() {
        return err("(34, 'Numerical result out of range')");
    }
    Ok(Value::Num(r))
}

fn round_even(x: f64) -> f64 {
    let r = x.round();
    if (x - x.trunc()).abs() == 0.5 && r % 2.0 != 0.0 {
        r - x.signum()
    } else {
        r
    }
}

pub fn py_round(x: f64, digits: Option<f64>) -> Result<f64, ExprError> {
    let Some(d) = digits else {
        return Ok(round_even(x));
    };
    if d.fract() != 0.0 {
        return err("'float' object cannot be interpreted as an integer");
    }
    let n = d as i64;
    if n >= 0 {
        if n > 300 || !x.is_finite() {
            return Ok(x);
        }
        let s = format!("{:.*}", n as usize, x);
        Ok(s.parse().unwrap_or(x))
    } else {
        let p = 10f64.powi((-n).min(300) as i32);
        Ok(round_even(x / p) * p)
    }
}

fn domain<T>() -> Result<T, ExprError> {
    err("math domain error")
}

fn call(name: &str, args: &[Value]) -> Result<Value, ExprError> {
    let want = |n: usize, what: &str| -> Result<(), ExprError> {
        if args.len() == n {
            Ok(())
        } else {
            err(format!(
                "{what}() takes exactly {n} argument{} ({} given)",
                if n == 1 { "" } else { "s" },
                args.len()
            ))
        }
    };
    let one = |f: fn(f64) -> Result<f64, ExprError>| -> Result<Value, ExprError> {
        want(1, name)?;
        Ok(Value::Num(f(num(&args[0])?)?))
    };
    match name {
        "abs" => one(|x| Ok(x.abs())),
        "sqrt" => one(|x| if x < 0.0 { domain() } else { Ok(x.sqrt()) }),
        "exp" => one(|x| {
            let r = x.exp();
            if r.is_infinite() {
                err("math range error")
            } else {
                Ok(r)
            }
        }),
        "ln" => one(|x| if x <= 0.0 { domain() } else { Ok(x.ln()) }),
        "log" => one(|x| if x <= 0.0 { domain() } else { Ok(x.log10()) }),
        "sin" => one(|x| Ok(x.to_radians().sin())),
        "cos" => one(|x| Ok(x.to_radians().cos())),
        "tan" => one(|x| Ok(x.to_radians().tan())),
        "asin" => one(|x| {
            if !(-1.0..=1.0).contains(&x) {
                domain()
            } else {
                Ok(x.asin().to_degrees())
            }
        }),
        "acos" => one(|x| {
            if !(-1.0..=1.0).contains(&x) {
                domain()
            } else {
                Ok(x.acos().to_degrees())
            }
        }),
        "atan" => one(|x| Ok(x.atan().to_degrees())),
        "floor" => one(|x| Ok(x.floor())),
        "ceil" => one(|x| Ok(x.ceil())),
        "sign" => one(|x| Ok(f64::from(u8::from(x > 0.0)) - f64::from(u8::from(x < 0.0)))),
        "atan2" => {
            want(2, name)?;
            Ok(Value::Num(
                num(&args[0])?.atan2(num(&args[1])?).to_degrees(),
            ))
        }
        "pow" => {
            want(2, name)?;
            py_pow(num(&args[0])?, num(&args[1])?)
        }
        "hypot" => {
            let mut values = Vec::with_capacity(args.len());
            for a in args {
                values.push(num(a)?);
            }
            Ok(Value::Num(py_hypot(&values)))
        }
        "round" => match args.len() {
            1 => Ok(Value::Num(py_round(num(&args[0])?, None)?)),
            2 => Ok(Value::Num(py_round(num(&args[0])?, Some(num(&args[1])?))?)),
            n => err(format!("round() takes at most 2 arguments ({n} given)")),
        },
        "max" | "min" => {
            let items: Vec<Value> = match args {
                [] => return err(format!("{name} expected at least 1 argument, got 0")),
                [Value::Tuple(t)] => t.clone(),
                _ => args.to_vec(),
            };
            if items.is_empty() {
                return err(format!("{name}() iterable argument is empty"));
            }
            if let Value::Tuple(_) = items[0] {
                // tuples compare element by element; the result is still a
                // tuple, which is not a number, so only the first one matters
                if items.iter().all(|i| matches!(i, Value::Tuple(_))) {
                    return Ok(items[0].clone());
                }
            }
            let mut best = num(&items[0])?;
            for item in &items[1..] {
                let x = num(item)?;
                if (name == "max" && x > best) || (name == "min" && x < best) {
                    best = x;
                }
            }
            Ok(Value::Num(best))
        }
        _ => err("unknown function in expression"),
    }
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Num(x) => *x != 0.0,
        Value::Str | Value::Func | Value::Complex => true,
        Value::None => false,
        Value::Tuple(t) => !t.is_empty(),
    }
}

fn eval(node: &Node, scope: &HashMap<String, f64>) -> Result<Value, ExprError> {
    Ok(match node {
        Node::Num(x) => Value::Num(*x),
        Node::Str => Value::Str,
        Node::NoneC => Value::None,
        Node::Complex => Value::Complex,
        Node::Name(n) => {
            if is_function(n) {
                Value::Func
            } else if let Some(v) = scope.get(n) {
                Value::Num(*v)
            } else if let Some(v) = constant(n) {
                Value::Num(v)
            } else {
                // the old message was Python's, with its word "name" swapped
                return err(
                    format!("name {} is not defined", py_repr(n)).replace("name", "parameter")
                );
            }
        }
        Node::Neg(a) => Value::Num(-num(&eval(a, scope)?)?),
        Node::Pos(a) => Value::Num(num(&eval(a, scope)?)?),
        Node::Bin(a, op, b) => {
            let (l, r) = (eval(a, scope)?, eval(b, scope)?);
            if let (Value::Num(x), Value::Num(y)) = (&l, &r) {
                let (x, y) = (*x, *y);
                match op {
                    BinOp::Add => Value::Num(x + y),
                    BinOp::Sub => Value::Num(x - y),
                    BinOp::Mul => Value::Num(x * y),
                    BinOp::Div => {
                        if y == 0.0 {
                            return err("division by zero");
                        }
                        Value::Num(x / y)
                    }
                    BinOp::FloorDiv => Value::Num(py_floor_div(x, y)?),
                    BinOp::Mod => Value::Num(py_mod(x, y)?),
                    BinOp::Pow => py_pow(x, y)?,
                }
            } else {
                return err("unsupported operand type(s) for a binary operator");
            }
        }
        Node::Compare(first, ops, rest) => {
            let mut left = num(&eval(first, scope)?)?;
            let mut result = 1.0;
            for (op, node) in ops.iter().zip(rest) {
                let right = num(&eval(node, scope)?)?;
                let ok = match op {
                    CmpOp::Lt => left < right,
                    CmpOp::Gt => left > right,
                    CmpOp::Le => left <= right,
                    CmpOp::Ge => left >= right,
                    CmpOp::Eq => left == right,
                    CmpOp::Ne => left != right,
                };
                if !ok {
                    result = 0.0;
                    break;
                }
                left = right;
            }
            Value::Num(result)
        }
        Node::IfExp(test, body, orelse) => {
            if truthy(&eval(test, scope)?) {
                eval(body, scope)?
            } else {
                eval(orelse, scope)?
            }
        }
        Node::Call(func, args, _) => {
            let Node::Name(name) = &**func else {
                return err("unknown function in expression");
            };
            let values = args
                .iter()
                .map(|a| eval(a, scope))
                .collect::<Result<Vec<_>, _>>()?;
            call(name, &values)?
        }
        Node::Tuple(items) => Value::Tuple(
            items
                .iter()
                .map(|a| eval(a, scope))
                .collect::<Result<_, _>>()?,
        ),
        Node::Disallowed(kind, _) => return err(format!("{kind} is not allowed in an expression")),
        Node::Wrap(_) => return err("expression is not allowed"),
    })
}

/// Evaluate an expression to a number in document units.
pub fn evaluate(expression: &str, scope: &HashMap<String, f64>) -> Result<f64, ExprError> {
    let text = expression.trim();
    if text.is_empty() {
        return err("empty expression");
    }
    let tree =
        parse(&strip_units(text)).or_else(|()| err(format!("cannot parse {}", py_repr(text))))?;
    check(&tree)?;
    match eval(&tree, scope)? {
        Value::Num(x) if x.is_finite() => Ok(x),
        Value::Num(_) => err("expression produced a non-finite value"),
        _ => err("expression did not produce a number"),
    }
}

// ------------------------------------------------------------------ a value picked from a list

/// The list and the index of `[a, b, c][i]`: the whole text is a list of values followed by the
/// index that picks one. `None` for any other text.
fn split_choice(text: &str) -> Option<Result<(Vec<&str>, &str), ExprError>> {
    let text = text.trim();
    if !text.starts_with('[') || !text.ends_with(']') {
        return None;
    }
    // the bracket that closes the first one
    let mut depth = 0_i32;
    let mut close = None;
    for (i, c) in text.char_indices() {
        match c {
            '[' | '(' => depth += 1,
            ']' | ')' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(i);
                    break;
                }
                if depth < 0 {
                    return None;
                }
            }
            _ => {}
        }
    }
    let close = close?;
    let rest = text[close + 1..].trim();
    if !rest.starts_with('[') || !rest.ends_with(']') || rest.len() < 3 {
        return None;
    }
    let index = &rest[1..rest.len() - 1];
    // the index is one expression: its brackets balance
    let mut d = 0_i32;
    for c in index.chars() {
        match c {
            '[' | '(' => d += 1,
            ']' | ')' => d -= 1,
            _ => {}
        }
        if d < 0 {
            return None;
        }
    }
    if d != 0 {
        return None;
    }
    let inner = &text[1..close];
    let mut items: Vec<&str> = Vec::new();
    let (mut start, mut d) = (0, 0_i32);
    for (i, c) in inner.char_indices() {
        match c {
            '[' | '(' => d += 1,
            ']' | ')' => d -= 1,
            ',' if d == 0 => {
                items.push(inner[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    items.push(inner[start..].trim());
    if items.iter().any(|t| t.is_empty()) {
        return Some(err("the list of values has an empty value"));
    }
    Some(Ok((items, index.trim())))
}

/// Like [`evaluate`], and also takes a list of values with the index that picks one, counting
/// from 0: `[1, 1.5, 2][pick]` is 1.5 when `pick` is 1. Each value and the index are expressions.
/// Only the value that is picked is worked out. A list on its own is still refused.
pub fn evaluate_lists(expression: &str, scope: &HashMap<String, f64>) -> Result<f64, ExprError> {
    match split_choice(expression) {
        None => evaluate(expression, scope),
        Some(Err(e)) => Err(e),
        Some(Ok((items, index))) => {
            let at = evaluate(index, scope)?;
            if at.fract() != 0.0 {
                return err(format!(
                    "the index {} that picks from the list must be a whole number",
                    fmt_g12(at)
                ));
            }
            if at < 0.0 || at >= items.len() as f64 {
                return err(format!(
                    "the index {} is outside the list: it has {} value{} (0 to {})",
                    fmt_g12(at),
                    items.len(),
                    if items.len() == 1 { "" } else { "s" },
                    items.len() - 1
                ));
            }
            evaluate(items[at as usize], scope)
        }
    }
}
