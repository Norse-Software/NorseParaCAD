//! The form a thread is modelled with, beyond the basic profile of the tables: a tolerance class
//! of a metric thread (ISO 965-1) and the tapered pipe threads (NPT, R and Rc).
//!
//! **Tolerance classes (ISO 965-1).** A class is a tolerance grade and a position: `6g` for a bolt
//! (lower case), `6H` for a nut (upper case), or two grades, `5g6g`, the first for the pitch
//! diameter and the second for the crest (the major diameter of a bolt, the minor one of a nut).
//! The deviations and tolerances (ISO 965-1 formulas, medium length of engagement) come from
//! `sf_standards::tolerance`. The thread is modelled in the middle of its zone: a bolt's profile
//! is moved in until its pitch diameter is the middle of the pitch zone and the crest is turned to
//! the middle of the major zone; a nut's profile is moved out to the middle of its pitch zone and
//! the hole opened to the middle of its minor zone.
//!
//! **Tapered pipe threads.** 1 in 16 on the diameter (the radius changes by 1/32 for each unit of
//! length), modelled on a cone; the thread starts at the small end of a pipe and at the opening of
//! a fitting.
//!
//! * NPT (ASME B1.20.1), 60 degrees between the flanks, thread height `h = 0.8 P`, flats of
//!   `0.033 P` (height) at crest and root. Pitch diameter at the small end of the pipe
//!   `E0 = D - (0.05 D + 1.1) P` (D the pipe's outside diameter, in inches), at the opening of the
//!   fitting `E1 = E0 + L1 / 16` (L1 the hand-tight engagement, a table below), effective length
//!   `L2 = (0.8 D + 6.8) P`, the length used when none is given.
//! * R (external) and Rc (internal), ISO 7-1: the profile of ISO 228 (55 degrees, as `G` of the
//!   tables), with the basic diameters of `G` at the gauge plane; that plane lies the gauge length
//!   in from the small end of a pipe and at the opening of a fitting. The length used when none is
//!   given is the standard's useful thread length.
//!
//! The tables of hand-tight engagement, gauge length and useful thread length below were written
//! in from the standards' tables and must be checked against them by a person (release checklist);
//! they belong in `sf-standards` and will move there.

use sf_standards::{Family, Profile, Thread};

/// The key of a thread feature's build report that holds the form it was built with
/// ([`Form::to_json`], with `internal` and `length`).
pub const FORM_KEY: &str = "thread_form";

/// The radius of a tapered pipe thread changes by this much for every unit of length along it.
pub const PIPE_TAPER: f64 = 1.0 / 32.0;

const INCH: f64 = 25.4;

/// NPT (ASME B1.20.1): the size and the hand-tight engagement L1 in inches.
const NPT_L1: &[(&str, f64)] = &[
    ("1/8", 0.1615),
    ("1/4", 0.2278),
    ("3/8", 0.240),
    ("1/2", 0.320),
    ("3/4", 0.339),
    ("1", 0.400),
    ("1 1/4", 0.420),
    ("1 1/2", 0.420),
    ("2", 0.436),
];

/// R and Rc (ISO 7-1): the size, the basic gauge length and the useful thread length of a pipe
/// (for the basic gauge length), in mm.
const ISO7: &[(&str, f64, f64)] = &[
    ("1/8", 4.0, 6.5),
    ("1/4", 6.0, 9.7),
    ("3/8", 6.4, 10.1),
    ("1/2", 8.2, 13.2),
    ("3/4", 9.5, 14.5),
    ("1", 10.4, 16.8),
    ("1 1/4", 12.7, 19.1),
    ("1 1/2", 12.7, 19.1),
    ("2", 15.9, 23.4),
];

use sf_standards::tolerance as iso965;
pub use sf_standards::tolerance::ToleranceClass;

/// Read a class as it is written (`6g`, `6H`, `5g6g`, spaces anywhere), or say what is wrong.
pub fn parse_class(text: &str) -> Result<ToleranceClass, String> {
    let t: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    iso965::ToleranceClass::parse(&t).ok_or_else(|| {
        format!(
            "`{text}` is not a thread tolerance class: write a grade and a position, such as 6g for a bolt or 6H for a nut, or 5g6g (the pitch grade, then the crest grade); a bolt's pitch grade is 3 to 9 and its crest grade 4, 6 or 8, a nut's grades are 4 to 8"
        )
    })
}

/// The limits a class gives a thread, in mm: `(smallest, largest)`; `None` where the standard
/// sets no limit (the largest major diameter of a nut, the smallest minor one of a bolt). The
/// numbers come from `sf_standards::tolerance`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    pub major: (Option<f64>, Option<f64>),
    pub pitch: (f64, f64),
    pub minor: (Option<f64>, Option<f64>),
    /// The fundamental deviation (es or EI) in mm.
    pub deviation: f64,
}

impl Limits {
    /// The limits of `thread` in `class`. Only metric threads have these formulas.
    pub fn of(thread: &Thread, class: &ToleranceClass) -> Result<Limits, String> {
        let not_metric = || {
            format!(
                "tolerance classes are worked out for metric threads (ISO 965-1); {} is {}",
                thread.designation,
                thread.family.label()
            )
        };
        let deviation = iso965::fundamental_deviation_um(class.position, thread.pitch) / 1000.0;
        if class.position.is_external() {
            let l = iso965::external_limits(thread, *class).ok_or_else(not_metric)?;
            Ok(Limits {
                major: (Some(l.major_min), Some(l.major_max)),
                pitch: (l.pitch_min, l.pitch_max),
                minor: (None, Some(l.minor_max)),
                deviation,
            })
        } else {
            let l = iso965::internal_limits(thread, *class).ok_or_else(not_metric)?;
            Ok(Limits {
                major: (Some(l.major_min), None),
                pitch: (l.pitch_min, l.pitch_max),
                minor: (Some(l.minor_min), Some(l.minor_max)),
                deviation,
            })
        }
    }

    /// The middle of the pitch zone.
    pub fn pitch_mean(&self) -> f64 {
        (self.pitch.0 + self.pitch.1) / 2.0
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "major_min": self.major.0,
            "major_max": self.major.1,
            "pitch_min": self.pitch.0,
            "pitch_max": self.pitch.1,
            "minor_min": self.minor.0,
            "minor_max": self.minor.1,
            "fundamental_deviation": self.deviation,
        })
    }
}

/// Which tapered pipe thread a designation is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Taper {
    /// NPT: the hand-tight engagement L1 in mm.
    Npt { l1: f64 },
    /// R (external) or Rc (internal) of ISO 7-1: the gauge length and the useful length in mm.
    Iso7 {
        internal: bool,
        gauge: f64,
        useful: f64,
    },
}

/// The thread of the tables a designation names, and its taper if it is a tapered pipe thread.
/// Besides what `Thread::find` knows, `1/2 NPT` is `NPT 1/2`, and `R 1/2` and `Rc 1/2` (also
/// `R1/2`, `BSPT 1/2`) are the tapered threads of ISO 7-1 on the sizes of `G 1/2`.
pub fn resolve(designation: &str) -> Option<(Thread, Option<Taper>)> {
    let d = designation.trim();
    let lower = d.to_lowercase();
    let size_key = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    // ISO 7-1: Rc (internal), R and BSPT (external)
    for (prefix, internal) in [("rc", true), ("bspt", false), ("r", false)] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            let size = size_key(rest);
            if size.is_empty() || !size.starts_with(|c: char| c.is_ascii_digit()) {
                continue;
            }
            let (_, gauge, useful) = ISO7.iter().find(|(n, _, _)| *n == size)?;
            let mut t = Thread::find(&format!("G{size}"))?;
            t.designation = format!("{} {size}", if internal { "Rc" } else { "R" });
            return Some((
                t,
                Some(Taper::Iso7 {
                    internal,
                    gauge: *gauge,
                    useful: *useful,
                }),
            ));
        }
    }
    let t = Thread::find(d).or_else(|| {
        lower
            .strip_suffix("npt")
            .and_then(|size| Thread::find(&format!("NPT {}", size_key(size))))
    })?;
    if t.family == Family::Npt {
        let size = size_key(t.designation.trim_start_matches("NPT"));
        let (_, l1) = NPT_L1.iter().find(|(n, _)| *n == size)?;
        return Some((t, Some(Taper::Npt { l1: l1 * INCH })));
    }
    Some((t, None))
}

/// The thread as it is modelled: the ridge of the bolt at the start of the thread (for a nut, the
/// groove in its wall has this shape), what the shaft is turned to or the hole opened to there,
/// and how the radii change along the thread.
#[derive(Debug, Clone, PartialEq)]
pub struct Form {
    /// What a drawing writes: `M10-6g`, `NPT 1/2`, `Rc 1/2`.
    pub callout: String,
    pub pitch: f64,
    /// The bolt's ridge at the start of the thread.
    pub profile: Profile,
    /// A shaft: the radius its crest is turned to at the start (none: the face is the crest).
    pub crest: Option<f64>,
    /// A hole: the radius it is opened to at the start (none: the hole as it is).
    pub bore: Option<f64>,
    /// The change of every radius per unit of length from the start along the thread: grows on a
    /// pipe (from its small end), shrinks in a fitting (from its opening), 0 for a parallel thread.
    pub taper: f64,
    /// The length of the thread when none is given (a tapered thread's standard length).
    pub default_length: Option<f64>,
    pub class: Option<ToleranceClass>,
    pub limits: Option<Limits>,
    /// The diameters at the start: major, pitch, minor.
    pub diameters: [f64; 3],
}

impl Form {
    /// The form of the thread named `designation` with the tolerance `class` (blank: the basic
    /// profile), on a shaft or in a hole (`internal`).
    pub fn of(designation: &str, class: &str, internal: bool) -> Result<Form, String> {
        let Some((thread, taper)) = resolve(designation) else {
            return Err(format!(
                "`{designation}` is not a thread in the tables (see thread.list)"
            ));
        };
        let class = class.trim();
        if let Some(taper) = taper {
            if !class.is_empty() {
                return Err(format!(
                    "{} is a tapered pipe thread: it has no tolerance class of ISO 965-1",
                    thread.designation
                ));
            }
            return Self::tapered(&thread, taper, internal);
        }
        let basic = thread.profile();
        let d2 = thread.pitch_diameter();
        let mut form = Form {
            callout: thread.designation.clone(),
            pitch: thread.pitch,
            profile: basic,
            crest: None,
            bore: None,
            taper: 0.0,
            default_length: None,
            class: None,
            limits: None,
            diameters: [thread.major, d2, 2.0 * basic.r_in],
        };
        if class.is_empty() {
            return Ok(form);
        }
        let c = parse_class(class)?;
        if c.position.is_external() == internal {
            return Err(format!(
                "{class} is the class of a {}, and this thread is {}: write {}",
                if internal { "bolt" } else { "nut" },
                if internal { "in a hole" } else { "on a shaft" },
                if internal { "6H" } else { "6g" }
            ));
        }
        let limits = Limits::of(&thread, &c)?;
        // move the profile (radially) until its pitch diameter is the middle of the zone
        let shift = (limits.pitch_mean() - d2) / 2.0;
        form.profile = Profile {
            r_in: basic.r_in + shift,
            r_out: basic.r_out + shift,
            ..basic
        };
        if internal {
            let (lo, hi) = (limits.minor.0.unwrap_or(0.0), limits.minor.1.unwrap_or(0.0));
            form.bore = Some((lo + hi) / 4.0);
            form.diameters = [
                2.0 * form.profile.r_out,
                limits.pitch_mean(),
                (lo + hi) / 2.0,
            ];
        } else {
            let (lo, hi) = (limits.major.0.unwrap_or(0.0), limits.major.1.unwrap_or(0.0));
            form.crest = Some((lo + hi) / 4.0);
            form.diameters = [
                (lo + hi) / 2.0,
                limits.pitch_mean(),
                2.0 * form.profile.r_in,
            ];
        }
        form.callout = format!("{}-{}", thread.designation, c.name());
        form.class = Some(c);
        form.limits = Some(limits);
        Ok(form)
    }

    fn tapered(thread: &Thread, taper: Taper, internal: bool) -> Result<Form, String> {
        let p = thread.pitch;
        let (profile, length) = match taper {
            Taper::Npt { l1 } => {
                // ASME B1.20.1, in inches
                let (d_in, p_in) = (thread.major / INCH, p / INCH);
                let e0 = (d_in - (0.05 * d_in + 1.1) * p_in) * INCH;
                let l2 = (0.8 * d_in + 6.8) * p_in * INCH;
                let e = if internal { e0 + l1 / 16.0 } else { e0 };
                let h = 0.8 * p;
                // the flats at crest and root: 0.033 P high on 60 degree flanks
                let flat = 2.0 * 0.033 * p * 30f64.to_radians().tan();
                (
                    Profile {
                        r_in: (e - h) / 2.0,
                        r_out: (e + h) / 2.0,
                        w_in: p - flat,
                        w_out: flat,
                    },
                    l2,
                )
            }
            Taper::Iso7 {
                internal: rc,
                gauge,
                useful,
            } => {
                if rc != internal {
                    let size = thread.designation.split_once(' ').map_or("", |(_, s)| s);
                    return Err(if internal {
                        format!(
                            "{} is the thread of a pipe; a hole takes Rc {size}",
                            thread.designation
                        )
                    } else {
                        format!(
                            "{} is the thread of a fitting; a pipe takes R {size}",
                            thread.designation
                        )
                    });
                }
                let g = thread.profile();
                // a pipe starts at its small end, the gauge length before the gauge plane; a
                // fitting at its opening, on the gauge plane
                let back = if internal { 0.0 } else { gauge * PIPE_TAPER };
                (
                    Profile {
                        r_in: g.r_in - back,
                        r_out: g.r_out - back,
                        ..g
                    },
                    useful,
                )
            }
        };
        let flank_mid = (profile.r_in + profile.r_out) / 2.0;
        Ok(Form {
            callout: thread.designation.clone(),
            pitch: p,
            profile,
            crest: (!internal).then_some(profile.r_out),
            bore: internal.then_some(profile.r_in),
            taper: if internal { -PIPE_TAPER } else { PIPE_TAPER },
            default_length: Some(length),
            class: None,
            limits: None,
            diameters: [2.0 * profile.r_out, 2.0 * flank_mid, 2.0 * profile.r_in],
        })
    }

    /// How much the ridge narrows for each mm it rises from the root (2 tan of the half angle).
    pub fn flank_slope(&self) -> f64 {
        let p = &self.profile;
        (p.w_in - p.w_out) / (p.r_out - p.r_in)
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "callout": self.callout,
            "tolerance_class": self.class.map(|c| c.name()),
            "limits": self.limits.map(|l| l.to_json()),
            "tapered": self.taper != 0.0,
            "taper_per_length": self.taper,
            "start_diameters": {
                "major": self.diameters[0],
                "pitch": self.diameters[1],
                "minor": self.diameters[2],
            },
            "default_length": self.default_length,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_are_read_as_written_and_nonsense_is_refused() {
        let c = parse_class("6g").unwrap();
        assert_eq!(
            (c.position.is_external(), c.grade_pitch, c.grade_crest),
            (true, 6, 6)
        );
        let c = parse_class(" 5H 6H ").unwrap();
        assert_eq!(
            (c.position.is_external(), c.grade_pitch, c.grade_crest),
            (false, 5, 6)
        );
        assert_eq!(c.name(), "5H6H");
        for bad in ["", "g", "6", "6x", "5g6h", "2g", "10H", "5g", "6gg"] {
            assert!(parse_class(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn tapered_pipe_threads_are_found_by_their_usual_names() {
        let (t, taper) = resolve("1/2 NPT").unwrap();
        assert_eq!(t.designation, "NPT 1/2");
        assert!(matches!(taper, Some(Taper::Npt { .. })));
        let (t, taper) = resolve("Rc1/2").unwrap();
        assert_eq!(t.designation, "Rc 1/2");
        assert!(matches!(taper, Some(Taper::Iso7 { internal: true, .. })));
        assert_eq!(resolve("BSPT 1 1/2").unwrap().0.designation, "R 1 1/2");
        assert!(resolve("M10").unwrap().1.is_none());
        assert!(resolve("R 7/8").is_none());
    }
}
