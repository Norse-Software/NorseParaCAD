//! The program a plan makes, before it is written in a dialect: rapid moves, cutting moves (lines
//! and arcs in the XY plane), drilling cycles and tool changes, all in millimetres in the work
//! coordinates. [`expand`] turns it into plain moves (cycles worked out as the controller does
//! them), which is what the time, the simulation, the preview and the G-code check all read.

use super::geom::{P2, Seg};

pub type P3 = [f64; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    Rapid,
    Feed,
}

/// A move from where the tool is to `to`; with `arc` it goes round a centre in the XY plane
/// (counter-clockwise when the flag is set), the height running evenly from start to end.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Move {
    pub motion: Motion,
    pub to: P3,
    pub arc: Option<(P2, bool)>,
    /// mm/min (cutting moves).
    pub feed: f64,
}

/// A drilling cycle at one place: rapid to `r` above the hole, feed down to `bottom` (in pecks of
/// `peck` when it is more than 0, back up to `r` after each), then rapid back up to `back`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cycle {
    pub at: P2,
    pub r: f64,
    pub bottom: f64,
    pub peck: f64,
    pub feed: f64,
    pub back: f64,
}

/// How far above the bottom already drilled a peck cycle comes down quickly before it feeds again.
pub const PECK_CLEAR: f64 = 0.5;

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Comment(String),
    /// Change to a tool and run the spindle (clockwise) at a speed.
    Tool {
        number: u32,
        label: String,
        rpm: f64,
    },
    Move(Move),
    Cycle(Cycle),
}

/// One operation's part of the program.
#[derive(Debug, Clone, PartialEq)]
pub struct OpProgram {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub tool: u32,
    pub blocks: Vec<Block>,
    /// Facts the plan worked out, for the person and the tests (passes, levels, holes ...).
    pub facts: serde_json::Map<String, serde_json::Value>,
    pub warnings: Vec<String>,
}

/// A move as it is made: from, to, and the way it goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    pub from: P3,
    pub mv: Move,
}

impl Step {
    /// How long it is: arcs along the helix, lines straight.
    pub fn length(&self) -> f64 {
        let (a, b) = (self.from, self.mv.to);
        let dz = b[2] - a[2];
        match self.mv.arc {
            None => ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + dz * dz).sqrt(),
            Some((c, ccw)) => {
                let s = self.seg_xy(c, ccw);
                s.length().hypot(dz)
            }
        }
    }

    fn seg_xy(&self, c: P2, ccw: bool) -> Seg {
        Seg::arc_through(
            c,
            [self.from[0], self.from[1]],
            [self.mv.to[0], self.mv.to[1]],
            ccw,
        )
    }

    /// The arc in the XY plane, if it is one.
    pub fn arc(&self) -> Option<Seg> {
        self.mv.arc.map(|(c, ccw)| self.seg_xy(c, ccw))
    }

    /// Points along it (arcs every 5 degrees).
    pub fn points(&self) -> Vec<P3> {
        match self.arc() {
            None => vec![self.from, self.mv.to],
            Some(s) => {
                let pts = s.sample(5f64.to_radians());
                let n = (pts.len() - 1).max(1) as f64;
                pts.iter()
                    .enumerate()
                    .map(|(k, p)| {
                        let t = k as f64 / n;
                        [
                            p[0],
                            p[1],
                            self.from[2] + (self.mv.to[2] - self.from[2]) * t,
                        ]
                    })
                    .collect()
            }
        }
    }
}

/// The plain moves of a program, with the cycles worked out, starting from `start`.
pub fn expand(blocks: &[Block], start: P3, rapid: f64) -> Vec<Step> {
    let mut at = start;
    let mut out = Vec::new();
    let go = |out: &mut Vec<Step>, at: &mut P3, motion: Motion, to: P3, feed: f64| {
        if (to[0] - at[0]).abs() + (to[1] - at[1]).abs() + (to[2] - at[2]).abs() < 1e-12 {
            return;
        }
        out.push(Step {
            from: *at,
            mv: Move {
                motion,
                to,
                arc: None,
                feed,
            },
        });
        *at = to;
    };
    for b in blocks {
        match b {
            Block::Move(m) => {
                if m.arc.is_none() {
                    go(&mut out, &mut at, m.motion, m.to, m.feed);
                } else {
                    out.push(Step { from: at, mv: *m });
                    at = m.to;
                }
            }
            Block::Cycle(c) => {
                let z0 = at[2];
                go(
                    &mut out,
                    &mut at,
                    Motion::Rapid,
                    [c.at[0], c.at[1], z0],
                    rapid,
                );
                go(
                    &mut out,
                    &mut at,
                    Motion::Rapid,
                    [c.at[0], c.at[1], c.r],
                    rapid,
                );
                if c.peck > 0.0 {
                    let mut done = c.r;
                    loop {
                        let next = (done - c.peck).max(c.bottom);
                        if done < c.r {
                            go(
                                &mut out,
                                &mut at,
                                Motion::Rapid,
                                [c.at[0], c.at[1], done + PECK_CLEAR],
                                rapid,
                            );
                        }
                        go(
                            &mut out,
                            &mut at,
                            Motion::Feed,
                            [c.at[0], c.at[1], next],
                            c.feed,
                        );
                        done = next;
                        if done <= c.bottom + 1e-9 {
                            break;
                        }
                        go(
                            &mut out,
                            &mut at,
                            Motion::Rapid,
                            [c.at[0], c.at[1], c.r],
                            rapid,
                        );
                    }
                } else {
                    go(
                        &mut out,
                        &mut at,
                        Motion::Feed,
                        [c.at[0], c.at[1], c.bottom],
                        c.feed,
                    );
                }
                go(
                    &mut out,
                    &mut at,
                    Motion::Rapid,
                    [c.at[0], c.at[1], c.back],
                    rapid,
                );
            }
            Block::Comment(_) | Block::Tool { .. } => {}
        }
    }
    out
}

/// Lengths and the time a run of moves takes.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Totals {
    pub cut_length: f64,
    pub rapid_length: f64,
    /// Minutes.
    pub cut_time: f64,
    pub rapid_time: f64,
}

impl Totals {
    pub fn time(&self) -> f64 {
        self.cut_time + self.rapid_time
    }

    pub fn of(steps: &[Step], rapid: f64) -> Totals {
        let mut t = Totals::default();
        for s in steps {
            let l = s.length();
            match s.mv.motion {
                Motion::Rapid => {
                    t.rapid_length += l;
                    t.rapid_time += l / rapid.max(1e-9);
                }
                Motion::Feed => {
                    t.cut_length += l;
                    t.cut_time += l / s.mv.feed.max(1e-9);
                }
            }
        }
        t
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "cut_length": round(self.cut_length, 4), "rapid_length": round(self.rapid_length, 4),
            "cut_minutes": round(self.cut_time, 4), "rapid_minutes": round(self.rapid_time, 4),
            "minutes": round(self.time(), 4),
        })
    }
}

pub fn round(x: f64, places: i32) -> f64 {
    let k = 10f64.powi(places);
    (x * k).round() / k
}
