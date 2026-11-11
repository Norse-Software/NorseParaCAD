//! Limits and fits (ISO 286-1) for the sizes up to 500 mm: the tolerance grades IT4 to IT12 and the
//! fundamental deviations of the letters most used on drawings.
//!
//! Shafts (lower-case letter): `d e f g h` (upper deviation, negative), `js` (symmetric), `k m n p`
//! (lower deviation, positive). Holes (capital letter): `D E F G H` (lower deviation, the mirror of
//! the shaft letter), `JS` (symmetric), `K M N P` (upper deviation, with the delta rule for the fine
//! grades). Sizes are in millimetres and the answers too; the tables are in micrometres, typed
//! from the standard (compare them with it before a release; see docs/KNOWN-LIMITS.md).
//!
//! Not built: the letters a to c, r to zc and cd, ef, fg, and the grades IT01 to IT3 and IT13 to
//! IT18; the holes K, M and N above IT8 and P above IT7 are refused rather than guessed.

/// Upper edges of the size ranges in millimetres (a size on an edge belongs to the lower range).
const EDGES: [f64; 13] = [
    3.0, 6.0, 10.0, 18.0, 30.0, 50.0, 80.0, 120.0, 180.0, 250.0, 315.0, 400.0, 500.0,
];

/// IT4 to IT12 in micrometres, one row per size range.
const IT: [[i32; 9]; 13] = [
    [3, 4, 6, 10, 14, 25, 40, 60, 100],
    [4, 5, 8, 12, 18, 30, 48, 75, 120],
    [4, 6, 9, 15, 22, 36, 58, 90, 150],
    [5, 8, 11, 18, 27, 43, 70, 110, 180],
    [6, 9, 13, 21, 33, 52, 84, 130, 210],
    [7, 11, 16, 25, 39, 62, 100, 160, 250],
    [8, 13, 19, 30, 46, 74, 120, 190, 300],
    [10, 15, 22, 35, 54, 87, 140, 220, 350],
    [12, 18, 25, 40, 63, 100, 160, 250, 400],
    [14, 20, 29, 46, 72, 115, 185, 290, 460],
    [16, 23, 32, 52, 81, 130, 210, 320, 520],
    [18, 25, 36, 57, 89, 140, 230, 360, 570],
    [20, 27, 40, 63, 97, 155, 250, 400, 630],
];

/// Upper deviations es of the shaft letters d, e, f, g (micrometres, negative).
const D: [i32; 13] = [
    -20, -30, -40, -50, -65, -80, -100, -120, -145, -170, -190, -210, -230,
];
const E: [i32; 13] = [
    -14, -20, -25, -32, -40, -50, -60, -72, -85, -100, -110, -125, -135,
];
const F: [i32; 13] = [
    -6, -10, -13, -16, -20, -25, -30, -36, -43, -50, -56, -62, -68,
];
const G: [i32; 13] = [-2, -4, -5, -6, -7, -9, -10, -12, -14, -15, -17, -18, -20];
/// Lower deviations ei of k (grades 4 to 7), m, n and p (micrometres, positive).
const K: [i32; 13] = [0, 1, 1, 1, 2, 2, 2, 3, 3, 4, 4, 4, 5];
const M: [i32; 13] = [2, 4, 6, 7, 8, 9, 11, 13, 15, 17, 20, 21, 23];
const N: [i32; 13] = [4, 8, 10, 12, 15, 17, 20, 23, 27, 31, 34, 37, 40];
const P: [i32; 13] = [6, 12, 15, 18, 22, 26, 32, 37, 43, 50, 56, 62, 68];

/// A parsed class such as `H7` or `g6`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Class {
    /// `H`, `g`, `JS`, `js` ...
    pub letters: String,
    /// The IT grade, 4 to 12.
    pub grade: usize,
}

impl Class {
    /// A hole has a capital letter, a shaft a small one.
    pub fn is_hole(&self) -> bool {
        self.letters.chars().all(|c| c.is_ascii_uppercase())
    }
}

/// Read `H7`, `g6`, `JS9`, `js5`. Nothing else is a class (`H7/g6` is a fit of two: see `fit_deviations`).
pub fn parse(text: &str) -> Result<Class, String> {
    let t = text.trim();
    let split = t.find(|c: char| c.is_ascii_digit()).ok_or_else(|| {
        format!("`{t}` is not a tolerance class: write a letter and a grade, such as H7 or g6.")
    })?;
    let (letters, digits) = t.split_at(split);
    let known = ["D", "E", "F", "G", "H", "JS", "K", "M", "N", "P"];
    let upper = letters.to_ascii_uppercase();
    let one_case = letters.chars().all(|c| c.is_ascii_uppercase())
        || letters.chars().all(|c| c.is_ascii_lowercase());
    if !known.contains(&upper.as_str()) || !one_case {
        return Err(format!(
            "`{letters}` is not a letter this table has: D E F G H JS K M N P for a hole, d e f g h js k m n p for a shaft."
        ));
    }
    let grade: usize = digits
        .parse()
        .map_err(|_| format!("`{digits}` is not an IT grade."))?;
    if !(4..=12).contains(&grade) {
        return Err(format!(
            "IT{grade} is not in this table: it has IT4 to IT12."
        ));
    }
    Ok(Class {
        letters: letters.to_owned(),
        grade,
    })
}

fn range(nominal: f64) -> Result<usize, String> {
    if !nominal.is_finite() || nominal <= 0.0 || nominal > 500.0 {
        return Err(format!(
            "A size of {nominal} mm is outside the table: it covers sizes above 0 and up to 500 mm."
        ));
    }
    Ok(EDGES
        .iter()
        .position(|e| nominal <= *e + 1e-9)
        .unwrap_or(12))
}

/// The tolerance (width of the zone) of a grade for a size, in micrometres.
pub fn tolerance_um(nominal: f64, grade: usize) -> Result<i32, String> {
    if !(4..=12).contains(&grade) {
        return Err(format!("IT{grade} is not in this table."));
    }
    Ok(IT[range(nominal)?][grade - 4])
}

/// The upper and lower deviation of a class for a size, in millimetres: `(upper, lower)`.
pub fn deviations(nominal: f64, class: &Class) -> Result<(f64, f64), String> {
    let r = range(nominal)?;
    let it = IT[r][class.grade - 4];
    let delta = || {
        // the step up from the next finer grade, for the holes K, M, N and P
        if class.grade > 4 {
            it - IT[r][class.grade - 5]
        } else {
            0
        }
    };
    let letter = class.letters.to_ascii_uppercase();
    let (upper, lower): (f64, f64) = if class.is_hole() {
        match letter.as_str() {
            "H" => (f64::from(it), 0.0),
            "JS" => symmetric(it, class.grade),
            "D" | "E" | "F" | "G" => {
                let ei = -shaft_upper(&letter, r);
                (f64::from(ei + it), f64::from(ei))
            }
            "K" | "M" | "N" => {
                if class.grade > 8 {
                    return Err(format!("{} above IT8 is not in this table.", class.letters));
                }
                let ei_shaft = match letter.as_str() {
                    "K" => K[r],
                    "M" => M[r],
                    _ => N[r],
                };
                let es = -ei_shaft + delta();
                (f64::from(es), f64::from(es - it))
            }
            _ => {
                // P
                let es = if class.grade <= 7 {
                    -P[r] + delta()
                } else {
                    return Err("P above IT7 is not in this table.".into());
                };
                (f64::from(es), f64::from(es - it))
            }
        }
    } else {
        match letter.as_str() {
            "H" => (0.0, -f64::from(it)),
            "JS" => symmetric(it, class.grade),
            "D" | "E" | "F" | "G" => {
                let es = shaft_upper(&letter, r);
                (f64::from(es), f64::from(es - it))
            }
            "K" => {
                let ei = if (4..=7).contains(&class.grade) {
                    K[r]
                } else {
                    0
                };
                (f64::from(ei + it), f64::from(ei))
            }
            "M" => (f64::from(M[r] + it), f64::from(M[r])),
            "N" => (f64::from(N[r] + it), f64::from(N[r])),
            _ => (f64::from(P[r] + it), f64::from(P[r])),
        }
    };
    Ok((upper / 1000.0, lower / 1000.0))
}

/// The two deviations of js and JS: plus and minus half the tolerance. In the grades 7 to 11 an
/// odd tolerance is replaced by the even number below it, so the deviation is a whole micrometre
/// (the standard's own rule); in the other grades a half micrometre stays.
fn symmetric(it: i32, grade: usize) -> (f64, f64) {
    let even = if (7..=11).contains(&grade) && it % 2 != 0 {
        it - 1
    } else {
        it
    };
    (f64::from(even) / 2.0, -f64::from(even) / 2.0)
}

fn shaft_upper(letter: &str, r: usize) -> i32 {
    match letter {
        "D" => D[r],
        "E" => E[r],
        "F" => F[r],
        _ => G[r],
    }
}

/// The classes of a fit written for one dimension: `H7` (one class) or `H7/g6` (the hole class
/// first, the shaft class after the slash). Each comes back with its text and its deviations in
/// millimetres, `(class, upper, lower)`. The two-class form needs a capital letter before the
/// slash and a small one after it, and both classes must be in the table.
pub fn fit_deviations(nominal: f64, text: &str) -> Result<Vec<(String, f64, f64)>, String> {
    let one = |c: &str| -> Result<(String, f64, f64), String> {
        let (u, l) = deviations_of(nominal, c)?;
        Ok((c.trim().to_owned(), u, l))
    };
    match text.split_once('/') {
        None => Ok(vec![one(text)?]),
        Some((hole, shaft)) => {
            let (h, s) = (parse(hole)?, parse(shaft)?);
            if !h.is_hole() || s.is_hole() {
                return Err(format!(
                    "A fit `{}` is the hole class (capital letter) first and the shaft class (small letter) after the slash, such as H7/g6.",
                    text.trim()
                ));
            }
            Ok(vec![one(hole)?, one(shaft)?])
        }
    }
}

/// Parse a class and work out its deviations in one go.
pub fn deviations_of(nominal: f64, class: &str) -> Result<(f64, f64), String> {
    deviations(nominal, &parse(class)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn um(nominal: f64, class: &str) -> (f64, f64) {
        let (u, l) = deviations_of(nominal, class).unwrap();
        (
            (u * 1000.0 * 2.0).round() / 2.0,
            (l * 1000.0 * 2.0).round() / 2.0,
        )
    }

    #[test]
    fn common_fits_match_the_standard() {
        // 18 to 30 mm range, values known from the tables
        assert_eq!(um(25.0, "H7"), (21.0, 0.0));
        assert_eq!(um(25.0, "g6"), (-7.0, -20.0));
        assert_eq!(um(25.0, "f7"), (-20.0, -41.0));
        assert_eq!(um(25.0, "e8"), (-40.0, -73.0));
        assert_eq!(um(25.0, "d9"), (-65.0, -117.0));
        assert_eq!(um(25.0, "k6"), (15.0, 2.0));
        assert_eq!(um(25.0, "m6"), (21.0, 8.0));
        assert_eq!(um(25.0, "n6"), (28.0, 15.0));
        assert_eq!(um(25.0, "p6"), (35.0, 22.0));
        assert_eq!(um(25.0, "h6"), (0.0, -13.0));
        // holes with the delta rule
        assert_eq!(um(25.0, "K7"), (6.0, -15.0));
        assert_eq!(um(25.0, "M7"), (0.0, -21.0));
        assert_eq!(um(25.0, "N7"), (-7.0, -28.0));
        assert_eq!(um(25.0, "P7"), (-14.0, -35.0));
        assert_eq!(um(25.0, "K8"), (10.0, -23.0));
        // the mirror letters of a hole
        assert_eq!(um(25.0, "G7"), (28.0, 7.0));
        assert_eq!(um(25.0, "F8"), (53.0, 20.0));
        // other ranges
        assert_eq!(um(10.0, "k6"), (10.0, 1.0));
        assert_eq!(um(10.0, "p6"), (24.0, 15.0));
        assert_eq!(um(50.0, "h6"), (0.0, -16.0));
        assert_eq!(um(30.0, "H7"), (21.0, 0.0));
        assert_eq!(um(30.1, "H7"), (25.0, 0.0));
        assert_eq!(um(2.0, "H7"), (10.0, 0.0));
        assert_eq!(um(500.0, "H7"), (63.0, 0.0));
    }

    #[test]
    fn a_size_on_the_edge_of_a_range_belongs_to_the_lower_one() {
        assert_eq!(tolerance_um(3.0, 7).unwrap(), 10);
        assert_eq!(tolerance_um(3.0001, 7).unwrap(), 12);
        assert_eq!(tolerance_um(18.0, 6).unwrap(), 11);
        assert_eq!(tolerance_um(18.01, 6).unwrap(), 13);
    }

    #[test]
    fn symmetric_classes_split_the_tolerance_in_two() {
        assert_eq!(um(25.0, "js7"), (10.0, -10.0));
        assert_eq!(um(25.0, "JS8"), (16.0, -16.0));
        assert_eq!(um(25.0, "js6"), (6.5, -6.5));
    }

    #[test]
    fn a_fit_of_two_classes_gives_the_hole_and_the_shaft() {
        // 25 mm H7/g6: hole +21/0, shaft -7/-20 (the two single values of the test above)
        let f = fit_deviations(25.0, "H7/g6").unwrap();
        assert_eq!(f.len(), 2);
        assert_eq!(f[0].0, "H7");
        assert!((f[0].1 - 0.021).abs() < 1e-9 && f[0].2.abs() < 1e-9);
        assert_eq!(f[1].0, "g6");
        assert!((f[1].1 + 0.007).abs() < 1e-9 && (f[1].2 + 0.020).abs() < 1e-9);
        // one class is one entry
        assert_eq!(fit_deviations(25.0, "g6").unwrap().len(), 1);
        // shaft first, two holes, an unknown class and a size out of the table are refused
        assert!(fit_deviations(25.0, "g6/H7").is_err());
        assert!(fit_deviations(25.0, "H7/G6").is_err());
        assert!(fit_deviations(25.0, "H7/x6").is_err());
        assert!(fit_deviations(600.0, "H7/g6").is_err());
    }

    #[test]
    fn what_the_table_cannot_do_is_refused() {
        assert!(parse("H13").is_err());
        assert!(parse("X7").is_err());
        assert!(parse("Hg7").is_err());
        assert!(parse("H").is_err());
        assert!(deviations_of(0.0, "H7").is_err());
        assert!(deviations_of(500.1, "H7").is_err());
        assert!(deviations_of(25.0, "K9").is_err());
        assert!(deviations_of(25.0, "P8").is_err());
    }
}
