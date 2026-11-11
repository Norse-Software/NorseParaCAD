//! The language and what a rule can reach, as one text an agent (or a person) can read. Every
//! example in it that is marked `rhai` is run by a test, against a small part, so the text
//! cannot say what is no longer true. Examples marked `rhai assembly` run on an assembly.

/// How to write a Python rule or code feature again in Rhai (the guide that ships in `docs/`).
pub const PORTING: &str = include_str!("../../../docs/PORTING-DLOGIC.md");

pub const HELP: &str = r#"# Rules in Norse ParaCAD

A rule is a short script that belongs to a document. It reads the document, decides something
and changes it: parameters, sketch dimensions, features, properties, material, an assembly's
components. The language is Rhai. A rule runs when it is asked to (`rule_run`), and, if it says
so, when the document is opened (`on_open`), changes (`on_rebuild`, or `watch` for particular
parameters) or is about to be saved (`before_save`). A rule never loops: what a rule does does
not set rules off again.

New rules run only when asked. Rules in a document that came from a file do not run at all until
the document is allowed (`script_allow`, which only the person using the program can do, or the
server is started with `--allow-scripts`). Rules written in the old program's language (Python)
are kept in the file and never run; `script_legacy` lists them with their source so they can be
written again in Rhai with `rule_set`.

## What a rule can reach

| name | what it is |
|---|---|
| `params` | parameters: `params.width`, `params["width"]`; set with `=`; `"width" in params`, `params.names()`, `params.expression("width")` |
| `dims`, `sketches` | named sketch dimensions: `dims.d1`, `sketches["Base"].dims.d1`; `dims.names()`, `sketches.names()` |
| `features` | `features["Gusset"].suppressed = true`, `features.suppress("Gusset", true)`, `features.names()`, `"Gusset" in features` |
| `props` | properties: `props.PartNumber = "BR-1"`, `props["Custom"]`, `props.names()` |
| `material(..)`, `appearance(..)` | read: `material()`; set: `material("Steel, Mild")` |
| `components` | an assembly's components: `components["Bolt:1"]`, `.like("Bolt")`, `.all()`, `.names()`, `.len()` |
| `units` | `"mm"` or `"in"` |
| `log(..)` | what the rule says; `log("a", 1, 2.5)` writes `a 1 2.5` |
| `form(..)` | ask: `slider`, `number`, `choice`, `note` |
| `cmd(name, #{..})` | run any command on this document |

A dot works for the names that exist when the rule starts. A new name is made with an index:
`params["clearance"] = 0.2`.

### Parameters

Reading gives the value. Setting gives a number (written as an expression, `60.0`) or a text that
is the expression itself and keeps following what it names. Writing what is already there is not
a change.

```rhai
params.width = params.height * 2.0;
params.thickness = "height / 5";
params["clearance"] = 0.2;
log(params.width, params.thickness, "clearance" in params);
```

### Sketch dimensions

Every dimension in a sketch has a name (`d1`, `d2`, ..). When two sketches share a name `dims`
refuses and names them; say which with `sketches["Name"].dims.d1`.

### Features, properties, material

```rhai
features.suppress("Gusset", params.thickness < 4.0);
props.PartNumber = "BR-%d-%d" % [params.width, params.thickness];
props.Description = "Bracket, " + params.width + " wide";
material("Steel, Mild");
log(material(), features.names().join(", "));
```

### Components

```rhai assembly
for c in components.like("Base") {
    c.move(10, 0, 0);
}
let side = components["Side Panel:1"];
side.place(0, 0, 50, 0, 0, 90);   // x, y, z, then turns about x, y, z in degrees
side.visible = false;
log(components.len(), side.position[2]);
```

### Forms

```rhai
let ok = form("Size", [note("Drag to size it."), slider("width", 20, 200, 5),
                       choice("material", ["Steel, Mild", "Aluminium 6061"])]);
log(if ok { "answered" } else { "nobody answered" });
```

Without answers `form` gives `false` and the answer lists what it asked (`forms` in the result of
`rule_run`). Give `answers` to `rule_run` to answer: `{"width": 120, "material": "Steel, Mild"}`.
A slider answer must be inside its range and on its step; a choice must be one of its options; a
choice that is not a material must be a number.

### Commands

```rhai session
let r = cmd("param.set", #{name: "depth", expression: 7});
params["twice"] = params.depth * 2.0;
```

A command runs on this document, and sees what the rule has done so far. Commands that open,
save, close or delete, that write files or that change the rules cannot be called.

## Numbers

Numbers are 64-bit: `f64` for 60.0, `i64` for 60. An integer that would overflow is an error,
never a wrap. Parameters are always `f64`.

| Python | Rhai |
|---|---|
| `7 / 2` is `3.5` | `7 / 2` is `3` (whole numbers divide to a whole number); `7.0 / 2.0` is `3.5` |
| `-7 // 2`, `-7 % 2` | `floor_div(-7, 2)`, `floor_mod(-7, 2)` (`%` is the remainder with the sign of the left) |
| `round(2.5)` is `2` | `round_even(2.5)`; `round_even(2.675, 2)`; `round` rounds halves away from zero |
| `"%d x %.1f" % (n, w)` | `"%d x %.1f" % [n, w]` or `fmt("%d x %.1f", [n, w])` |
| `int(x)`, `float(n)` | `x.to_int()`, `n.to_float()` |
| `math.sqrt(x)`, `math.pi` | `sqrt(x)`, `PI()`; also `sin cos tan asin acos atan atan2 sinh cosh tanh exp ln log10 pow hypot floor ceil abs min max radians degrees` |
| `str(x)` of a float | `repr(x)` gives `0.1`, `1e+16`; a float in text is written the same way |
| `a if c else b` | `if c { a } else { b }` |
| `range(3)` | `0..3` |
| `x in params` | `"x" in params` |

`log` writes to the log, so the logarithm is `ln` and `log10`. `fmt` and `%` follow Python's
`%` for `d i u x X o f F e E g G s c` with flags `- + space 0`, width and precision.

```rhai
log(7 / 2, floor_div(-7, 2), round_even(2.5), "%5.2f|%-4d|" % [3.14159, 42], repr(0.1 + 0.2));
```

## Limits

A script cannot read files or the clock, load other code or `eval` text. It is stopped after
2 000 000 operations or 10 seconds (the person who starts the server can change that), and by limits on the size of text, lists and maps and on how
deep it recurses. A script that is stopped fails with the line it was on; what it had changed
stays (take it back with `session_undo`).

## Code features

A rule changes a document. A **code feature** builds a solid: it sits in a part's feature tree
(`feature_add_code`, and `feature_update` to change its `source`), runs on every rebuild and joins,
cuts, intersects or stands beside the rest of the part as its `operation` says (a new body when left
out). It is for what is a structure and not a size: a staircase with as many treads as `steps`
says, a row of posts, a railing. It reads the parameters with `params.width` (and cannot set them;
a rule does that), and hands the solid back with `result(solid)` or leaves it in a variable called
`body`. It has the same numbers and limits as a rule (20 million operations, 60 seconds), and the
toolkit below. In a document that came from a file it does not run until the document is allowed.
Code from the old program is Python: it is kept, does not build, and `script_legacy` lists it.

| | |
|---|---|
| solids | `box(x, y, z)` (`, true` to centre it), `cylinder(r, h)` (`, "x"` to lay it down), `cone(r1, r2, h)`, `sphere(r)`, `torus(R, r)`, `tube(outer, inner, h)`, `rod(a, b, r)` and `beam(a, b, w, h)` between two points |
| outlines | `circle(r)`, `rect(w, h)`, `regular(sides, r)`, `polygon([[x, y], ..])`, drawn on XY about the origin, then `.extrude(h)` (`, taper`), `.revolve(360, "y")` or `.sweep(path)` |
| paths | `path([[x, y, z], ..], corner)` (straight legs, rounded at each bend), `arc(a, mid, b)`, `helix(r, pitch, h)` |
| operations | `a + b`, `a - b`, `a & b`, `union(list)`, `.move(x, y, z)`, `.move_to(x, y, z)`, `.rotate("z", 45)`, `.mirror("yz")`, `.scale(2)`, `.repeat(n, dx, dy, dz)`, `.repeat_around(n, "z")`, `.fillet(r)`, `.chamfer(d)` |
| measuring | `.volume`, `.size`, `.bbox`, `.centre` |

Every operation gives a new solid and leaves the first alone, so one solid can stand for a hundred
copies. Angles are degrees. A sweep carries its outline to the start of the path and turns it to
face along it.

```rhai code
// a row of posts on a plate
let post = cylinder(10, params.height * 4.0);
let row = post.repeat(params.width.to_int() / 20, 60);
let plate = box(60 * 3, 40, 10).move(-30, -20, -10);
result(plate + row);
```

```rhai code
// a handrail: a tube swept along a path with rounded bends
let rail = circle(20).sweep(path([[0, 0, 900], [1000, 0, 900], [1000, 600, 1500]], 150));
let stringer = beam([0, 0, 0], [1000, 0, 600], 40, 200);
result(rail + stringer);
```

## Examples

A bracket that keeps its proportions, numbers itself and loses its gusset when it gets small:

```rhai
if !("length" in params) { params["length"] = 120; }
params["height"] = params.length * 0.6;
params["hole"] = params.thickness * 1.5;
if "Gusset" in features {
    features.suppress("Gusset", params.length < 120.0);
}
props.PartNumber = "BR-%d-%d" % [params.length, params.thickness];
log("%.0f x %.0f, %.0f thick" % [params.length, params.height, params.thickness]);
```
"#;
