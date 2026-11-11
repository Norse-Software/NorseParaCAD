# Writing a Python rule or code feature again in Rhai

Documents written by the program this one replaces can carry **rules** and **code features** in
Python. Norse ParaCAD keeps them in the file exactly as they are and never runs them: Python cannot be
made safe inside a program that opens files from other people. What they did can be written again in
Rhai, which is what this page is for. `script_legacy` (or `rule_list` and `part_rebuild`) shows what a
document has, with the source; `rule_set` puts a new rule in the place of an old one (it keeps its
triggers) and `feature_update` does the same for a code feature.

`script_help` describes the language and what a script can reach. The examples on this page marked
`rhai` are run by the test suite, so they work.

The stair railing the old program shipped is here in both forms: the Python is in the old program's
`examples/railing/Stair Railing.pdat`, and the Rhai is in `examples/railing/` (`stair.rhai`,
`railing.rhai`, `size.rhai`, `comfortable.rhai`). The test suite builds the stair for eighteen sizes
with both and finds the same bodies: the same volume, area, centre and box, and the same number of
solids, faces and edges.

## The differences that matter

| Python | Rhai |
|---|---|
| `x = 5` | `let x = 5;` (every statement ends with `;`, blocks use braces, indentation means nothing) |
| `params.width = 120` | `params.width = 120;` for a parameter that is there when the script starts, `params["width"] = 120;` for a new one |
| `if a and b or not c:` | `if a && b \|\| !c { }` |
| `for i in range(n):` | `for i in 0..n { }` |
| `for x, step in ((a, 0), (b, 1)):` | `for p in [[a, 0], [b, 1]] { let x = p[0]; let step = p[1]; }` (no tuples: use lists) |
| `a if c else b` | `if c { a } else { b }` |
| `7 / 2` is `3.5` | `7 / 2` is `3`: whole numbers divide to a whole number. Write `7.0 / 2.0` or use a parameter (always a fraction) |
| `-7 // 2`, `-7 % 2` | `floor_div(-7, 2)`, `floor_mod(-7, 2)` |
| `round(2.5)` is `2` | `round_even(2.5)`; Rhai's own `round` rounds halves away from zero |
| `int(x)`, `float(n)` | `x.to_int()`, `n.to_float()` |
| `math.ceil(x)`, `math.sqrt(x)`, `math.pi` | `ceil(x)`, `sqrt(x)`, `PI()` (no `math.`) |
| `max(1, k)`, `min(a, b)` | the same |
| `"%d x %s" % (n, name)` | `"%d x %s" % [n, name]` (a list instead of a tuple) |
| `log(a, b)` | the same: it writes to the log. The logarithm is `ln(x)` and `log10(x)` |
| `def f(x): return rise + x` | `fn f(x, rise) { rise + x }` |
| a function reads the variables around it | **a function does not**: Rhai functions see only what they are given, so pass `rise` and `going` in |
| `[a, b][0]`, `len(xs)`, `xs.append(y)` | `[a, b][0]`, `xs.len()`, `xs.push(y)` |
| `", ".join(names)` | `names.join(", ")` |
| `None`, `True`, `False` | `()`, `true`, `false` |
| `form("T", a, b)` | `form("T", a, b)` or `form("T", [a, b])`; `slider("w", 20, 200, 5)` takes the same numbers |

## A rule

```python
if "length" not in params:
    params.length = 120
params.height = params.length * 0.6
if "Gusset" in features:
    features.suppress("Gusset", params.length < 120)
props.PartNumber = "BR-%d" % params.length
log("%.0f x %.0f" % (params.length, params.height))
```

```rhai
if !("length" in params) {
    params["length"] = 120;
}
params["height"] = params["length"] * 0.6;
if "Gusset" in features {
    features.suppress("Gusset", params["length"] < 120.0);
}
props.PartNumber = "BR-%d" % [params["length"]];
log("%.0f x %.0f" % [params["length"], params["height"]]);
```

`length` is made by the script, so it is read with an index: a dot works only for the names a
parameter table has when the script starts.

What a rule can reach is the same: `params`, `dims`, `sketches`, `features`, `components`, `props`,
`material()`, `appearance()`, `units`, `log` and the forms. A rule asked for a form with no one
there writes `(form 'Bracket' not shown: no interface)` to the log and gets `false`; give
`rule_run` an `answers` map to answer it (`{"length": 150}`).

## A code feature

```python
n, rise, going = int(params.steps), params.rise, params.going
parts = []
for i in range(n):
    parts.append(box(going + 25, params.width, 40).move(i * going - 25, 0, (i + 1) * rise - 40))
result(union(parts))
```

```rhai
let n = params.steps.to_int();
let rise = params.rise;
let going = params.going;
let parts = [];
for i in 0..n {
    parts.push(box(going + 25, params.width, 40).move(i * going - 25, 0, (i + 1) * rise - 40));
}
result(union(parts));
```

The toolkit has the same names (`box`, `cylinder`, `cone`, `sphere`, `torus`, `tube`, `rod`, `beam`,
`circle`, `rect`, `polygon`, `regular`, `path`, `arc`, `helix`, `union`) and the same methods
(`move`, `move_to`, `rotate`, `mirror`, `scale`, `repeat`, `repeat_around`, `fillet`, `chamfer`,
`extrude`, `revolve`, `sweep`, `volume`, `size`, `bbox`, `centre`, and `+ - &` for the booleans).
Python's keyword arguments are written out in order: `place(0, 0, 50, rz=90)` is
`place(0, 0, 50, 0, 0, 90)`; `repeat(n, x=60)` is `repeat(n, 60)`; `revolve(180, axis="x")` is
`revolve(180, "x")`; `path(points, corner=120)` is `path(points, 120)`.

A function with variables of the script around it, as `pitch` in the stair, takes them as arguments:

```rhai
let rise = 175.0;
let going = 250.0;

fn pitch(x, rise, going) {
    rise + x * rise / going
}

let heights = [];
for i in 0..4 {
    heights.push(pitch(i * going, rise, going));
}
log(heights);
```

## What to look for when the result is not the same

- **A whole number divided by a whole number.** `n / 2` is `6` for 13 steps in Rhai and `6.5` in
  Python. Parameters are always fractions, so `params.x / 2` is right; a count you made yourself
  (`let n = params.steps.to_int();`) needs `n / 2.0`.
- **`round`.** Python rounds halves to the even neighbour, Rhai away from zero; `round_even` is
  Python's.
- **A function that cannot see a variable.** Rhai says `Variable not found` and the line. Pass it in.
- **A name that is not there yet.** `params.clearance` for a parameter the script makes is an error;
  `params["clearance"]` works for any name.
- **`params` in a code feature cannot be set.** It never could; the old program had the same rule.
  Set the parameter from a rule.
- **A list is not a tuple.** `for a, b in pairs` becomes `for p in pairs { let a = p[0]; let b = p[1]; }`.

A script is checked without being run by `script_check`, which gives the line of a mistake.
