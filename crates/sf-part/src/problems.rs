//! What kind of problem a feature has, as a code from the message catalogue of
//! `docs/STUDY-MODELLING-ERRORS.md` (section 5), and the plain words for it.
//!
//! The kernel and the features say what went wrong as text (`KernelError(String)`,
//! `FeatureError(String)`), and many tests and agents read those texts; they are kept as they
//! are. This module reads them once, here, so the window does not have to guess from the words
//! in many places: [`error_code`] gives the catalogue code of a feature's error, [`error_words`]
//! the words a person reads (why, then what to do next), and [`notes_of`] picks the notes of the
//! rebuild log that belong to a feature (a reference that was guessed or partly lost).

use serde_json::{Value, json};

/// A feature that does not build, for no reason more specific than its own words.
pub const FEATURE_FAILED: &str = "feature.failed";
/// A fillet whose radius does not fit the faces next to the edge.
pub const FILLET_TOO_LARGE: &str = "fillet.too_large";
/// A chamfer whose distance does not fit.
pub const CHAMFER_TOO_LARGE: &str = "chamfer.too_large";
/// A shell whose wall is too thick for the body.
pub const SHELL_TOO_THICK: &str = "shell.too_thick";
/// A draft whose faces cannot be tilted.
pub const DRAFT_FAILED: &str = "draft.failed";
/// A tapered extrude whose sides would meet.
pub const EXTRUDE_TAPER: &str = "extrude.taper";
/// A profile that is not closed (the words say where it is open).
pub const PROFILE_OPEN: &str = "profile.open";
/// The regions a feature used are gone from its sketch.
pub const PROFILE_LOST: &str = "profile.lost";
/// Nothing is left of the body.
pub const BOOLEAN_EMPTY: &str = "boolean.empty";
/// The kernel could not combine the bodies.
pub const BOOLEAN_FAILED: &str = "boolean.failed";
/// A revolve whose profile crosses its axis.
pub const REVOLVE_CROSSES_AXIS: &str = "revolve.crosses_axis";
/// The result was not a solid.
pub const RESULT_INVALID: &str = "result.invalid";
/// Edges, faces or an axis a feature was built on are gone.
pub const REFS_LOST: &str = "refs.lost";
/// A reference was not found again, so another one was used (the feature builds).
pub const REFS_FALLBACK: &str = "refs.fallback";
/// Part of a selection was not found again and was left out (the feature builds).
pub const REFS_PARTIAL: &str = "refs.partial";
/// A feature that built before stopped building because of a change to another one.
pub const BROKE_LATER: &str = "rebuild.broke_later";
/// A command crashed (a bug); the document is as it was.
pub const INTERNAL_CRASH: &str = "internal.crash";

/// Every code a feature's error or note can have (for the window's producers and the tests).
pub const FEATURE_CODES: [&str; 17] = [
    FEATURE_FAILED,
    FILLET_TOO_LARGE,
    CHAMFER_TOO_LARGE,
    SHELL_TOO_THICK,
    DRAFT_FAILED,
    EXTRUDE_TAPER,
    PROFILE_OPEN,
    PROFILE_LOST,
    BOOLEAN_EMPTY,
    BOOLEAN_FAILED,
    REVOLVE_CROSSES_AXIS,
    RESULT_INVALID,
    REFS_LOST,
    REFS_FALLBACK,
    REFS_PARTIAL,
    BROKE_LATER,
    INTERNAL_CRASH,
];

/// A note of the rebuild about one feature: it built, but something about it should be checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub code: &'static str,
    /// The words a person reads.
    pub text: String,
}

impl Note {
    pub fn to_json(&self) -> Value {
        json!({"code": self.code, "message": self.text})
    }
}

/// The catalogue code of a feature's error text.
pub fn error_code(text: &str) -> &'static str {
    let l = text.to_lowercase();
    if l.contains("fillet failed") && l.contains("too large") {
        FILLET_TOO_LARGE
    } else if l.contains("chamfer failed") && l.contains("too large") {
        CHAMFER_TOO_LARGE
    } else if l.contains("shell failed") && l.contains("too thick") {
        SHELL_TOO_THICK
    } else if l.contains("tapered extrude failed") {
        EXTRUDE_TAPER
    } else if l.contains("draft failed") {
        DRAFT_FAILED
    } else if l.contains("has no closed profile") {
        PROFILE_OPEN
    } else if l.contains("the profiles it used no longer exist") {
        PROFILE_LOST
    } else if l.contains("cross the axis") {
        REVOLVE_CROSSES_AXIS
    } else if l.contains("removed all material") || l.contains("nothing is left") {
        BOOLEAN_EMPTY
    } else if l.contains(" operation failed") {
        BOOLEAN_FAILED
    } else if l.contains("produced an invalid solid") {
        RESULT_INVALID
    } else if l.contains("no longer exist")
        || l.contains("could not be found on the model any more")
        || l.contains("index out of range")
    {
        REFS_LOST
    } else {
        FEATURE_FAILED
    }
}

/// The text after the feature's own name in front ("Fillet: fillet failed - ..." gives
/// "fillet failed - ...").
fn after_name(text: &str) -> &str {
    match text.split_once(": ") {
        Some((head, rest)) if !head.contains(' ') || head.len() <= 24 => rest,
        _ => text,
    }
}

/// The numbers of a text, in order ("radius 15.000" gives 15).
fn numbers(text: &str) -> Vec<f64> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in text.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_digit() || (c == '.' && !cur.is_empty()) || (c == '-' && cur.is_empty()) {
            cur.push(c);
        } else {
            if let Ok(x) = cur.trim_end_matches('.').parse::<f64>() {
                out.push(x);
            }
            cur.clear();
        }
    }
    out
}

fn mm(x: f64) -> String {
    format!("{} mm", sf_profile::short_number(x))
}

/// Upper-case the first letter.
fn sentence(text: &str) -> String {
    let mut c = text.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// The words a person reads for a feature's error: why it does not build (with the numbers
/// in millimetres) and what to do next, in plain English. A text that has no code of its own
/// keeps its words (it is already specific: "Extrude: distance must be positive").
pub fn error_words(text: &str) -> String {
    let rest = after_name(text);
    let n = numbers(rest);
    match error_code(text) {
        FILLET_TOO_LARGE => match n.as_slice() {
            [a, b, ..] if rest.contains("radii") => format!(
                "The radii ({} and {}) are probably larger than the faces next to the edge \
                 allow. Try smaller radii.",
                mm(*a),
                mm(*b)
            ),
            [r, ..] => format!(
                "The radius ({}) is probably larger than the faces next to the edge allow. Try \
                 a smaller radius.",
                mm(*r)
            ),
            [] => "The radius is probably larger than the faces next to the edge allow. Try a \
                   smaller radius."
                .to_owned(),
        },
        CHAMFER_TOO_LARGE => match n.as_slice() {
            [a, b, ..] if rest.contains("distances") => format!(
                "The distances ({} and {}) are probably larger than the faces next to the edge \
                 allow. Try smaller distances.",
                mm(*a),
                mm(*b)
            ),
            [d, ..] => format!(
                "The distance ({}) is probably larger than the faces next to the edge allow. \
                 Try a smaller distance.",
                mm(*d)
            ),
            [] => "The distance is probably larger than the faces next to the edge allow. Try \
                   a smaller distance."
                .to_owned(),
        },
        SHELL_TOO_THICK => "The wall is probably too thick for the smallest part of the body. \
                            Try a thinner wall, or leave out the small faces."
            .to_owned(),
        EXTRUDE_TAPER => "The taper is too steep for this profile: its sides would meet. Try a \
                          smaller taper or a shorter extrude."
            .to_owned(),
        DRAFT_FAILED if rest.contains("changes nothing") => "The draft would change nothing: \
                 the angle is too small, or the face already has it. Try a larger angle."
            .to_owned(),
        DRAFT_FAILED => "A face cannot be tilted that far about the neutral plane. Try a smaller \
                         angle or fewer faces."
            .to_owned(),
        PROFILE_OPEN => {
            // "sketch 'Sketch1' has no closed profile: 2 ends do not meet, 0.4 mm apart at ..."
            let (head, gap) = rest.split_once(": ").unwrap_or((rest, ""));
            let sketch = head
                .split('\'')
                .nth(1)
                .map_or_else(|| "The sketch".to_owned(), str::to_owned);
            if gap.is_empty() {
                format!(
                    "{sketch} has no closed outline. Join the ends with Coincident or draw the \
                     missing line."
                )
            } else {
                format!(
                    "{sketch} has no closed outline: {gap}. Join them with Coincident or draw \
                     the missing line."
                )
            }
        }
        PROFILE_LOST => {
            "The regions it used are gone from its sketch. Pick the profile again.".to_owned()
        }
        BOOLEAN_EMPTY => "Nothing is left of the body: the tool covers all of it. Make the cut \
                          smaller or flip its direction."
            .to_owned(),
        BOOLEAN_FAILED => "The geometry kernel could not combine the bodies where they touch \
                           along a face or an edge. Move the profile slightly, or make a new body."
            .to_owned(),
        REVOLVE_CROSSES_AXIS => "The profile crosses the axis, so the turned shape would cut \
                                 through itself. Move the profile to one side of the axis."
            .to_owned(),
        RESULT_INVALID => "The result was not a proper solid, so it was not kept. Try a slightly \
                           different size."
            .to_owned(),
        REFS_LOST => {
            let why = sentence(
                rest.split(" - ")
                    .next()
                    .unwrap_or(rest)
                    .trim_end_matches('.'),
            );
            let them = if rest.contains(" it again") || rest.contains(" exists") {
                "it"
            } else {
                "them"
            };
            format!("{why} (the model before it changed). Pick {them} again.")
        }
        _ => text.to_owned(),
    }
}

/// The error of a feature as the answer of a command gives it: the code, the words and the
/// text as the kernel said it.
pub fn error_json(feature: i64, text: &str) -> Value {
    json!({
        "feature": feature,
        "message": text,
        "code": error_code(text),
        "words": error_words(text),
    })
}

/// The notes of a rebuild's log that are about one of `features` (id and name): a reference
/// that was not found again and was replaced by another (`refs.fallback`), or a selection of
/// which some could not be found (`refs.partial`). Lines that are about no feature, or about
/// something else, are left out.
pub fn notes_of(log: &[String], features: &[(i64, &str)]) -> Vec<(i64, Note)> {
    let mut out = Vec::new();
    for line in log {
        let Some((name, rest)) = line.split_once(": ") else {
            continue;
        };
        let Some(&(id, _)) = features.iter().find(|(_, n)| *n == name) else {
            continue;
        };
        let note = if rest.contains("fell back to another one") {
            // "could not find its original face, so it fell back to another one - check the plane"
            let what = rest
                .strip_prefix("could not find its original ")
                .or_else(|| rest.strip_prefix("could not find the original "))
                .and_then(|r| r.split(", so").next())
                .unwrap_or("reference");
            Note {
                code: REFS_FALLBACK,
                text: format!(
                    "It could not find its original {what} and used another one. Check the \
                     result, or pick the {what} again."
                ),
            }
        } else if rest.contains("could not be found") {
            // "2 edge(s) could not be found"
            let what = rest.split(" could not be found").next().unwrap_or(rest);
            Note {
                code: REFS_PARTIAL,
                text: format!(
                    "{} could not be found and were left out. Check the result, or pick them \
                     again.",
                    sentence(what)
                ),
            }
        } else {
            continue;
        };
        if !out
            .iter()
            .any(|(i, n): &(i64, Note)| *i == id && *n == note)
        {
            out.push((id, note));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kernel_texts_get_their_codes_and_plain_words() {
        let t = "Fillet: fillet failed - radius 15.000 is probably too large";
        assert_eq!(error_code(t), FILLET_TOO_LARGE);
        assert_eq!(
            error_words(t),
            "The radius (15 mm) is probably larger than the faces next to the edge allow. Try a \
             smaller radius."
        );
        let t = "Chamfer: chamfer failed - distance 25.000 is probably too large";
        assert_eq!(error_code(t), CHAMFER_TOO_LARGE);
        assert!(error_words(t).contains("(25 mm)"));
        let t = "Chamfer1: chamfer failed - the distances 2.000 and 30.000 are probably too large";
        assert!(error_words(t).contains("(2 mm and 30 mm)"));
        assert_eq!(
            error_code(
                "Shell: shell failed - the wall is probably too thick for the smallest feature on the body"
            ),
            SHELL_TOO_THICK
        );
        let t = "Extrude: sketch 'Sketch1' has no closed profile: 2 ends do not meet, 0.4 mm apart at (0.4, 20)";
        assert_eq!(error_code(t), PROFILE_OPEN);
        assert_eq!(
            error_words(t),
            "Sketch1 has no closed outline: 2 ends do not meet, 0.4 mm apart at (0.4, 20). Join \
             them with Coincident or draw the missing line."
        );
        let t = "Fillet1: its edges no longer exist";
        assert_eq!(error_code(t), REFS_LOST);
        assert_eq!(
            error_words(t),
            "Its edges no longer exist (the model before it changed). Pick them again."
        );
        // a text that is specific already keeps its words
        let t = "Extrude: distance must be positive";
        assert_eq!(error_code(t), FEATURE_FAILED);
        assert_eq!(error_words(t), t);
    }

    #[test]
    fn the_words_have_no_ids_no_glyphs_and_no_invalid() {
        for t in [
            "Fillet: fillet failed - radius 15.000 is probably too large",
            "Chamfer: chamfer failed - distance 25.000 is probably too large",
            "Shell: shell failed - the wall is probably too thick",
            "Draft: draft failed - the angle is too large for this body",
            "Extrude: tapered extrude failed - the taper is too steep for this profile",
            "Extrude: sketch 'S' has no closed profile",
            "Extrude: the profiles it used no longer exist - reselect them",
            "Cut: Cut removed all material",
            "Join: Join operation failed",
            "Fillet produced an invalid solid",
            "Revolve: x (does the profile cross the axis?)",
            "Fillet1: its edges no longer exist",
        ] {
            let w = error_words(t);
            assert!(!w.to_lowercase().contains("invalid"), "{w}");
            assert!(!w.contains('[') && !w.contains('\u{26a0}'), "{w}");
            assert!(w.ends_with('.'), "{w}");
            assert_ne!(error_code(t), FEATURE_FAILED, "{t}");
        }
    }

    #[test]
    fn log_notes_belong_to_their_feature() {
        let log = vec![
            "Plane1: could not find its original face, so it fell back to another one - check the plane".to_owned(),
            "Fillet1: 2 edge(s) could not be found".to_owned(),
            "which feature made each face is not known from here on".to_owned(),
            "Other: 1 face(s) could not be found".to_owned(),
        ];
        let notes = notes_of(&log, &[(3, "Plane1"), (5, "Fillet1")]);
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0].0, 3);
        assert_eq!(notes[0].1.code, REFS_FALLBACK);
        assert!(notes[0].1.text.contains("original face"));
        assert_eq!(notes[1].0, 5);
        assert_eq!(notes[1].1.code, REFS_PARTIAL);
        assert!(notes[1].1.text.starts_with("2 edge(s) could not be found"));
    }

    #[test]
    fn numbers_are_read_from_the_text() {
        assert_eq!(numbers("radius 15.000 is"), vec![15.0]);
        assert_eq!(numbers("the radii 2.5 and 30. are"), vec![2.5, 30.0]);
    }
}
