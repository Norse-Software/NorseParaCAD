//! The geometry toolkit as a script sees it: `box(..)`, `circle(..).extrude(..)`, `a + b`.
//!
//! The words and the defaults are the old program's. Rhai has no keyword arguments and no
//! optional ones, so each way of calling a function with fewer arguments is its own
//! overload (`rod`, `cylinder(r, h)` and `cylinder(r, h, "x")`), and every number may be a
//! whole number or a fraction.

use std::cell::RefCell;
use std::rc::Rc;

use rhai::{Dynamic, Engine, EvalAltResult, Position};

use crate::engine::{RhaiHost, ScriptError};
use crate::geometry::{self as geo, Axis, PathLine, Profile, Solid, V3};
use crate::named::ReadParams;
use crate::value::Value;

type Fail = Box<EvalAltResult>;

fn fail(message: impl Into<String>) -> Fail {
    EvalAltResult::ErrorRuntime(message.into().into(), Position::NONE).into()
}

fn ok<T>(r: geo::Result<T>) -> Result<T, Fail> {
    r.map_err(fail)
}

fn n(d: &Dynamic) -> Result<f64, Fail> {
    if let Ok(f) = d.as_float() {
        Ok(f)
    } else if let Ok(i) = d.as_int() {
        Ok(i as f64)
    } else {
        Err(fail(format!(
            "a number was expected, not {}",
            d.type_name()
        )))
    }
}

fn items(d: &Dynamic) -> Result<Vec<Dynamic>, Fail> {
    d.read_lock::<rhai::Array>()
        .map(|a| a.clone())
        .ok_or_else(|| fail(format!("a list was expected, not {}", d.type_name())))
}

fn point3(d: &Dynamic) -> Result<V3, Fail> {
    let l = items(d)?;
    if l.len() < 3 {
        return Err(fail("a point is three numbers: x, y, z"));
    }
    Ok([n(&l[0])?, n(&l[1])?, n(&l[2])?])
}

fn axis_of(d: &Dynamic) -> Result<Axis, Fail> {
    if d.is_string() {
        Ok(Axis::Named(d.clone().into_string().unwrap_or_default()))
    } else {
        Ok(Axis::Vector(point3(d)?))
    }
}

fn origin() -> V3 {
    [0.0; 3]
}

fn z() -> Axis {
    Axis::Named("z".to_owned())
}

/// A solid or a list of solids (lists inside lists are fine), flattened.
fn solids(d: &Dynamic, out: &mut Vec<Solid>) -> Result<(), Fail> {
    if let Some(s) = d.clone().try_cast::<Solid>() {
        out.push(s);
        return Ok(());
    }
    if d.is_unit() {
        return Ok(());
    }
    for item in items(d)? {
        solids(&item, out)?;
    }
    Ok(())
}

/// Count of copies as a whole number, from a whole number or a fraction.
fn count(d: &Dynamic) -> Result<i64, Fail> {
    Ok(n(d)?.trunc() as i64)
}

pub fn install(engine: &mut Engine) {
    engine.register_type_with_name::<Solid>("Solid");
    engine.register_type_with_name::<Profile>("Profile");
    engine.register_type_with_name::<PathLine>("Path");

    // -- what a solid is
    engine.register_get("empty", |s: &mut Solid| s.is_empty());
    engine.register_get("volume", |s: &mut Solid| ok(s.volume()));
    engine.register_get("size", |s: &mut Solid| -> Result<rhai::Array, Fail> {
        Ok(ok(s.size())?.iter().map(|v| Dynamic::from(*v)).collect())
    });
    engine.register_get("centre", |s: &mut Solid| -> Result<rhai::Array, Fail> {
        Ok(ok(s.centre())?.iter().map(|v| Dynamic::from(*v)).collect())
    });
    engine.register_get("bbox", |s: &mut Solid| -> Result<rhai::Array, Fail> {
        Ok(ok(s.bbox())?.iter().map(|v| Dynamic::from(*v)).collect())
    });

    // -- moving
    engine.register_fn("move", |s: &mut Solid, x: Dynamic| {
        ok(s.translate(n(&x)?, 0.0, 0.0))
    });
    engine.register_fn("move", |s: &mut Solid, x: Dynamic, y: Dynamic| {
        ok(s.translate(n(&x)?, n(&y)?, 0.0))
    });
    engine.register_fn(
        "move",
        |s: &mut Solid, x: Dynamic, y: Dynamic, zz: Dynamic| {
            ok(s.translate(n(&x)?, n(&y)?, n(&zz)?))
        },
    );
    engine.register_fn(
        "move_to",
        |s: &mut Solid, x: Dynamic, y: Dynamic, zz: Dynamic| ok(s.move_to(n(&x)?, n(&y)?, n(&zz)?)),
    );
    engine.register_fn("rotate", |s: &mut Solid, a: Dynamic, deg: Dynamic| {
        ok(s.rotate(&axis_of(&a)?, n(&deg)?, origin()))
    });
    engine.register_fn(
        "rotate",
        |s: &mut Solid, a: Dynamic, deg: Dynamic, about: Dynamic| {
            ok(s.rotate(&axis_of(&a)?, n(&deg)?, point3(&about)?))
        },
    );
    engine.register_fn("mirror", |s: &mut Solid, plane: &str| {
        ok(s.mirror(plane, origin()))
    });
    engine.register_fn("mirror", |s: &mut Solid, plane: &str, about: Dynamic| {
        ok(s.mirror(plane, point3(&about)?))
    });
    engine.register_fn("scale", |s: &mut Solid, f: Dynamic| {
        ok(s.scale(n(&f)?, origin()))
    });
    engine.register_fn("scale", |s: &mut Solid, f: Dynamic, about: Dynamic| {
        ok(s.scale(n(&f)?, point3(&about)?))
    });

    // -- combining
    engine.register_fn("+", |a: Solid, b: Solid| ok(a.join(&b)));
    engine.register_fn("|", |a: Solid, b: Solid| ok(a.join(&b)));
    engine.register_fn("-", |a: Solid, b: Solid| ok(a.cut(&b)));
    engine.register_fn("&", |a: Solid, b: Solid| ok(a.common(&b)));
    engine.register_fn("fuse", |a: &mut Solid, b: Dynamic| {
        let mut all = vec![a.clone()];
        solids(&b, &mut all)?;
        ok(geo::union(&all))
    });
    engine.register_fn("cut", |a: &mut Solid, b: Dynamic| {
        let mut tools = Vec::new();
        solids(&b, &mut tools)?;
        let mut out = a.clone();
        for t in &tools {
            out = ok(out.cut(t))?;
        }
        Ok::<Solid, Fail>(out)
    });
    engine.register_fn("common", |a: &mut Solid, b: Solid| ok(a.common(&b)));
    engine.register_fn("union", |list: Dynamic| {
        let mut all = Vec::new();
        solids(&list, &mut all)?;
        ok(geo::union(&all))
    });
    engine.register_fn("union", |a: Solid, b: Solid| ok(geo::union(&[a, b])));

    // -- softening and repeating
    engine.register_fn("fillet", |s: &mut Solid, r: Dynamic| ok(s.fillet(n(&r)?)));
    engine.register_fn("chamfer", |s: &mut Solid, d: Dynamic| ok(s.chamfer(n(&d)?)));
    engine.register_fn("repeat", |s: &mut Solid, c: Dynamic| {
        ok(s.repeat(count(&c)?, 0.0, 0.0, 0.0))
    });
    engine.register_fn("repeat", |s: &mut Solid, c: Dynamic, x: Dynamic| {
        ok(s.repeat(count(&c)?, n(&x)?, 0.0, 0.0))
    });
    engine.register_fn(
        "repeat",
        |s: &mut Solid, c: Dynamic, x: Dynamic, y: Dynamic| {
            ok(s.repeat(count(&c)?, n(&x)?, n(&y)?, 0.0))
        },
    );
    engine.register_fn(
        "repeat",
        |s: &mut Solid, c: Dynamic, x: Dynamic, y: Dynamic, zz: Dynamic| {
            ok(s.repeat(count(&c)?, n(&x)?, n(&y)?, n(&zz)?))
        },
    );
    engine.register_fn("repeat_around", |s: &mut Solid, c: Dynamic| {
        ok(s.repeat_around(count(&c)?, &z(), 360.0, origin()))
    });
    engine.register_fn("repeat_around", |s: &mut Solid, c: Dynamic, a: Dynamic| {
        ok(s.repeat_around(count(&c)?, &axis_of(&a)?, 360.0, origin()))
    });
    engine.register_fn(
        "repeat_around",
        |s: &mut Solid, c: Dynamic, a: Dynamic, deg: Dynamic| {
            ok(s.repeat_around(count(&c)?, &axis_of(&a)?, n(&deg)?, origin()))
        },
    );
    engine.register_fn(
        "repeat_around",
        |s: &mut Solid, c: Dynamic, a: Dynamic, deg: Dynamic, about: Dynamic| {
            ok(s.repeat_around(count(&c)?, &axis_of(&a)?, n(&deg)?, point3(&about)?))
        },
    );

    // -- primitives
    engine.register_fn("box", |x: Dynamic, y: Dynamic, zz: Dynamic| {
        ok(geo::box_(n(&x)?, n(&y)?, n(&zz)?, false))
    });
    engine.register_fn(
        "box",
        |x: Dynamic, y: Dynamic, zz: Dynamic, centered: bool| {
            ok(geo::box_(n(&x)?, n(&y)?, n(&zz)?, centered))
        },
    );
    engine.register_fn("cylinder", |r: Dynamic, h: Dynamic| {
        ok(geo::cylinder(n(&r)?, n(&h)?, &z()))
    });
    engine.register_fn("cylinder", |r: Dynamic, h: Dynamic, a: Dynamic| {
        ok(geo::cylinder(n(&r)?, n(&h)?, &axis_of(&a)?))
    });
    engine.register_fn("cone", |b: Dynamic, t: Dynamic, h: Dynamic| {
        ok(geo::cone(n(&b)?, n(&t)?, n(&h)?, &z()))
    });
    engine.register_fn("cone", |b: Dynamic, t: Dynamic, h: Dynamic, a: Dynamic| {
        ok(geo::cone(n(&b)?, n(&t)?, n(&h)?, &axis_of(&a)?))
    });
    engine.register_fn("sphere", |r: Dynamic| ok(geo::sphere(n(&r)?)));
    engine.register_fn("torus", |ring: Dynamic, t: Dynamic| {
        ok(geo::torus(n(&ring)?, n(&t)?, &z()))
    });
    engine.register_fn("torus", |ring: Dynamic, t: Dynamic, a: Dynamic| {
        ok(geo::torus(n(&ring)?, n(&t)?, &axis_of(&a)?))
    });
    engine.register_fn("tube", |o: Dynamic, i: Dynamic, h: Dynamic| {
        ok(geo::tube(n(&o)?, n(&i)?, n(&h)?, &z()))
    });
    engine.register_fn("tube", |o: Dynamic, i: Dynamic, h: Dynamic, a: Dynamic| {
        ok(geo::tube(n(&o)?, n(&i)?, n(&h)?, &axis_of(&a)?))
    });
    engine.register_fn("rod", |a: Dynamic, b: Dynamic, r: Dynamic| {
        ok(geo::rod(point3(&a)?, point3(&b)?, n(&r)?))
    });
    engine.register_fn("beam", |a: Dynamic, b: Dynamic, w: Dynamic, h: Dynamic| {
        ok(geo::beam(point3(&a)?, point3(&b)?, n(&w)?, n(&h)?))
    });

    // -- profiles
    engine.register_fn("circle", |r: Dynamic| ok(geo::circle(n(&r)?)));
    engine.register_fn("rect", |w: Dynamic, h: Dynamic| {
        ok(geo::rect(n(&w)?, n(&h)?, true))
    });
    engine.register_fn("rect", |w: Dynamic, h: Dynamic, centered: bool| {
        ok(geo::rect(n(&w)?, n(&h)?, centered))
    });
    engine.register_fn("polygon", |points: Dynamic| {
        let pts: Vec<[f64; 2]> = items(&points)?
            .iter()
            .map(|p| {
                let l = items(p)?;
                if l.len() < 2 {
                    return Err(fail("a point of an outline is x and y"));
                }
                Ok([n(&l[0])?, n(&l[1])?])
            })
            .collect::<Result<_, Fail>>()?;
        ok(geo::polygon(&pts))
    });
    engine.register_fn("regular", |sides: Dynamic, r: Dynamic| {
        ok(geo::regular(count(&sides)?, n(&r)?))
    });
    engine.register_fn("extrude", |p: &mut Profile, h: Dynamic| {
        ok(p.extrude(n(&h)?, 0.0))
    });
    engine.register_fn("extrude", |p: &mut Profile, h: Dynamic, taper: Dynamic| {
        ok(p.extrude(n(&h)?, n(&taper)?))
    });
    engine.register_fn("revolve", |p: &mut Profile| {
        ok(p.revolve(360.0, &Axis::Named("y".to_owned())))
    });
    engine.register_fn("revolve", |p: &mut Profile, deg: Dynamic| {
        ok(p.revolve(n(&deg)?, &Axis::Named("y".to_owned())))
    });
    engine.register_fn("revolve", |p: &mut Profile, deg: Dynamic, a: Dynamic| {
        ok(p.revolve(n(&deg)?, &axis_of(&a)?))
    });
    engine.register_fn("sweep", |p: &mut Profile, along: PathLine| {
        ok(p.sweep(&along))
    });
    engine.register_fn("move", |p: &mut Profile, x: Dynamic| {
        ok(p.translate(n(&x)?, 0.0))
    });
    engine.register_fn("move", |p: &mut Profile, x: Dynamic, y: Dynamic| {
        ok(p.translate(n(&x)?, n(&y)?))
    });

    // -- paths
    fn points(d: &Dynamic) -> Result<Vec<V3>, Fail> {
        items(d)?
            .iter()
            .map(|p| {
                let l = items(p)?;
                match l.len() {
                    2 => Ok([n(&l[0])?, n(&l[1])?, 0.0]),
                    k if k >= 3 => Ok([n(&l[0])?, n(&l[1])?, n(&l[2])?]),
                    _ => Err(fail("a point of a path is x, y and z")),
                }
            })
            .collect()
    }
    engine.register_fn("path", |pts: Dynamic| ok(geo::path(&points(&pts)?, 0.0)));
    engine.register_fn("path", |pts: Dynamic, corner: Dynamic| {
        ok(geo::path(&points(&pts)?, n(&corner)?))
    });
    engine.register_fn("arc", |a: Dynamic, m: Dynamic, b: Dynamic| {
        ok(geo::arc(point3(&a)?, point3(&m)?, point3(&b)?))
    });
    engine.register_fn("helix", |r: Dynamic, p: Dynamic, h: Dynamic| {
        ok(geo::helix(n(&r)?, n(&p)?, n(&h)?))
    });
}

/// What a code feature's script made.
#[derive(Debug, Clone)]
pub struct Built {
    /// Nothing, if the script made nothing.
    pub solid: Option<Solid>,
    pub log: Vec<String>,
    pub operations: u64,
}

impl RhaiHost {
    /// Run a script that builds a solid: it hands the solid back with `result(solid)`, or leaves
    /// it in a variable called `body`. The variables are in scope (read only to the script in
    /// the sense that nothing reads them back).
    pub fn build_solid(
        &self,
        source: &str,
        variables: &[(String, Value)],
    ) -> Result<Built, ScriptError> {
        self.build_solid_with(source, variables, None)
    }

    /// As `build_solid`, with the parameters of the part as `params` (readable by name, and
    /// nothing a script can set).
    pub fn build_solid_with(
        &self,
        source: &str,
        variables: &[(String, Value)],
        params: Option<&ReadParams>,
    ) -> Result<Built, ScriptError> {
        let handed: Rc<RefCell<Vec<Solid>>> = Rc::default();
        let log: Rc<RefCell<Vec<String>>> = Rc::default();
        let (outcome, operations, body) = {
            let handed = Rc::clone(&handed);
            let sink_log = Rc::clone(&log);
            let params = params.cloned();
            self.run_script_with_scope(source, variables, &log, move |engine, scope| {
                install(engine);
                if let Some(p) = &params {
                    p.register(engine);
                    scope.push("params", p.clone());
                }
                crate::env::install_log(engine, &sink_log);
                let sink = Rc::clone(&handed);
                engine.register_fn("result", move |s: Solid| sink.borrow_mut().push(s));
            })
        };
        outcome?;
        let solid = handed
            .borrow()
            .last()
            .cloned()
            .or_else(|| body.and_then(|d| d.try_cast::<Solid>()));
        let lines = log.borrow().clone();
        Ok(Built {
            solid: solid.filter(|s| !s.is_empty()),
            log: lines,
            operations,
        })
    }
}
