//! Chain and belt drives as pure arithmetic: roller-chain sprocket tooth form (ISO 606 annex
//! formulas), chain length, belt pulley pitch geometry, open-belt length and centre distance.
//!
//! Units: millimetres, degrees at the interface. The sprocket limits are the closed formulas that
//! ISO 606 gives for the tooth form between a minimum and a maximum form; they were typed from
//! memory of those formulas and a patent-text confirmation of the seating angle, not compared with
//! the standard (see docs/GEAR-SPRING-FORMULAS.md). The roller diameter and pitch of a chain are
//! inputs: this module holds no chain table.
//!
//! Not built: tooth width and chamfers, the sprocket for double and triple chains, belt tooth
//! profiles (the tooth shape of synchronous belts is proprietary or in paid tables), V-groove
//! dimensions (they come from tables of ISO 4183).

use std::f64::consts::PI;

fn pos(name: &str, v: f64) -> Result<f64, String> {
    if v.is_finite() && v > 0.0 {
        Ok(v)
    } else {
        Err(format!("{name} must be a positive number, got {v}"))
    }
}

/// The tooth form of a roller-chain sprocket for a chain of pitch `p` and roller diameter `d1`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sprocket {
    pitch: f64,
    roller: f64,
    teeth: u32,
}

impl Sprocket {
    pub fn new(pitch: f64, roller_diameter: f64, teeth: u32) -> Result<Sprocket, String> {
        pos("pitch", pitch)?;
        pos("roller diameter", roller_diameter)?;
        if roller_diameter >= pitch {
            return Err("the roller diameter must be smaller than the pitch".into());
        }
        if teeth < 6 {
            return Err(format!("a sprocket needs at least 6 teeth, got {teeth}"));
        }
        Ok(Sprocket {
            pitch,
            roller: roller_diameter,
            teeth,
        })
    }
    fn z(&self) -> f64 {
        f64::from(self.teeth)
    }
    /// Pitch diameter d = p / sin(180 deg / z).
    pub fn pitch_diameter(&self) -> f64 {
        self.pitch / (PI / self.z()).sin()
    }
    /// Root diameter d_f = d - d_1 (the rollers sit on it).
    pub fn root_diameter(&self) -> f64 {
        self.pitch_diameter() - self.roller
    }
    /// Largest tip diameter, d_a max = d + 1.25 p - d_1.
    pub fn tip_diameter_max(&self) -> f64 {
        self.pitch_diameter() + 1.25 * self.pitch - self.roller
    }
    /// Smallest tip diameter, d_a min = d + p (1 - 1.6 / z) - d_1.
    pub fn tip_diameter_min(&self) -> f64 {
        self.pitch_diameter() + self.pitch * (1.0 - 1.6 / self.z()) - self.roller
    }
    /// Roller seating radius, largest: r_i max = 0.505 d_1 + 0.069 d_1^(1/3).
    pub fn seat_radius_max(&self) -> f64 {
        0.505 * self.roller + 0.069 * self.roller.cbrt()
    }
    /// Roller seating radius, smallest: r_i min = 0.505 d_1.
    pub fn seat_radius_min(&self) -> f64 {
        0.505 * self.roller
    }
    /// Seating angle, largest, in degrees: 140 - 90 / z.
    pub fn seating_angle_max_deg(&self) -> f64 {
        140.0 - 90.0 / self.z()
    }
    /// Seating angle, smallest, in degrees: 120 - 90 / z.
    pub fn seating_angle_min_deg(&self) -> f64 {
        120.0 - 90.0 / self.z()
    }
    /// Flank radius, largest: r_e max = 0.008 d_1 (z^2 + 180) (the flank of the minimum tooth
    /// form). The two flank formulas were named the other way round before 9 Nov 2026; this one is
    /// the larger for every number of teeth (z^2 - 15 z + 150 has no real root).
    pub fn flank_radius_max(&self) -> f64 {
        0.008 * self.roller * (self.z() * self.z() + 180.0)
    }
    /// Flank radius, smallest: r_e min = 0.12 d_1 (z + 2) (the flank of the maximum tooth form).
    pub fn flank_radius_min(&self) -> f64 {
        0.12 * self.roller * (self.z() + 2.0)
    }
    /// Angle between two teeth, 360 / z, degrees.
    pub fn tooth_angle_deg(&self) -> f64 {
        360.0 / self.z()
    }
    /// Diameter over (or between) the rollers that measures the root: d_f for an even number of
    /// teeth, d cos(90 deg / z) - d_1 for an odd number.
    pub fn measure_over_rollers_gap(&self) -> f64 {
        if self.teeth.is_multiple_of(2) {
            self.root_diameter()
        } else {
            self.pitch_diameter() * (PI / 2.0 / self.z()).cos() - self.roller
        }
    }
    /// The seating arc of one tooth space as points: the arc of radius `r_seat` about the roller
    /// centre at pitch radius, from one end of the seating angle to the other, for a space centred
    /// on the +x axis. `n` segments.
    pub fn seat_arc(
        &self,
        r_seat: f64,
        seating_angle_deg: f64,
        n: usize,
    ) -> Result<Vec<(f64, f64)>, String> {
        pos("seat radius", r_seat)?;
        if n == 0 {
            return Err("the number of segments must be at least 1".into());
        }
        if !seating_angle_deg.is_finite() || seating_angle_deg <= 0.0 || seating_angle_deg >= 180.0
        {
            return Err(format!(
                "seating angle must be between 0 and 180 degrees, got {seating_angle_deg}"
            ));
        }
        let cx = self.pitch_diameter() / 2.0;
        // The arc is centred on the roller centre, pointing to the axis; it spans the seating angle
        // about the line joining the roller centre and the sprocket centre.
        let half = seating_angle_deg.to_radians() / 2.0;
        Ok((0..=n)
            .map(|i| {
                let a = PI - half + 2.0 * half * i as f64 / n as f64;
                (cx + r_seat * a.cos(), r_seat * a.sin())
            })
            .collect())
    }
}

/// Chain length in pitches for a drive of two sprockets with `z1`, `z2` teeth at a centre distance
/// of `centre_pitches` pitches: L_p = 2 C + (z1 + z2) / 2 + ((z2 - z1) / (2 pi))^2 / C. The result
/// is not rounded; a real chain has an even number of links.
pub fn chain_length_pitches(z1: u32, z2: u32, centre_pitches: f64) -> Result<f64, String> {
    pos("centre distance in pitches", centre_pitches)?;
    if z1 < 6 || z2 < 6 {
        return Err("each sprocket needs at least 6 teeth".into());
    }
    let (a, b) = (f64::from(z1), f64::from(z2));
    let k = (b - a) / (2.0 * PI);
    Ok(2.0 * centre_pitches + (a + b) / 2.0 + k * k / centre_pitches)
}

/// The next even number of links at or above a length in pitches (chains are closed with an even
/// number of links to avoid an offset link).
pub fn even_links(length_pitches: f64) -> Result<u32, String> {
    pos("chain length", length_pitches)?;
    let n = (length_pitches - 1e-9).ceil() as u32;
    Ok(n + n % 2)
}

/// Pitch diameter of a synchronous (toothed) belt pulley with `teeth` teeth for a belt of pitch
/// `pitch`: d = p z / pi. The pitch line lies in the tension cord.
pub fn timing_pitch_diameter(pitch: f64, teeth: u32) -> Result<f64, String> {
    pos("belt pitch", pitch)?;
    if teeth < 6 {
        return Err(format!("a pulley needs at least 6 teeth, got {teeth}"));
    }
    Ok(pitch * f64::from(teeth) / PI)
}

/// Outside diameter of a synchronous pulley, d_o = d - 2 delta, with the pitch line differential
/// `delta` of the belt type (0.254 mm for a 2 mm pitch belt of one family is a typical size, but
/// the value belongs to the belt standard and is an input here).
pub fn timing_outside_diameter(
    pitch: f64,
    teeth: u32,
    pitch_line_differential: f64,
) -> Result<f64, String> {
    let d = timing_pitch_diameter(pitch, teeth)?;
    if !pitch_line_differential.is_finite() || pitch_line_differential < 0.0 {
        return Err("the pitch line differential must be zero or positive".into());
    }
    let o = d - 2.0 * pitch_line_differential;
    if o <= 0.0 {
        return Err("the pitch line differential is larger than the pulley".into());
    }
    Ok(o)
}

/// Number of teeth of a synchronous belt of pitch length `length`: L / p (a whole number for a real
/// belt; this returns the real quotient).
pub fn belt_teeth(length: f64, pitch: f64) -> Result<f64, String> {
    pos("belt length", length)?;
    pos("belt pitch", pitch)?;
    Ok(length / pitch)
}

/// Outside diameter of a V-belt pulley, d_o = d_p + 2 b, where `b` is the height of the groove
/// edge above the pitch (datum) diameter from the groove table of the belt section (input).
pub fn v_pulley_outside_diameter(pitch_diameter: f64, edge_height: f64) -> Result<f64, String> {
    pos("pitch diameter", pitch_diameter)?;
    if !edge_height.is_finite() || edge_height < 0.0 {
        return Err("the edge height must be zero or positive".into());
    }
    Ok(pitch_diameter + 2.0 * edge_height)
}

fn belt_angle(d1: f64, d2: f64, centre: f64) -> Result<f64, String> {
    pos("small pulley pitch diameter", d1)?;
    pos("large pulley pitch diameter", d2)?;
    pos("centre distance", centre)?;
    if d2 < d1 {
        return Err("the second pulley must be the larger one".into());
    }
    let s = (d2 - d1) / (2.0 * centre);
    if s >= 1.0 {
        return Err("the centre distance is too small for these pulleys".into());
    }
    Ok(s.asin())
}

/// Pitch length of an open belt: L = 2 C cos(theta) + (pi / 2) (d1 + d2) + theta (d2 - d1), with
/// sin(theta) = (d2 - d1) / (2 C). `d1` is the smaller pulley.
pub fn open_belt_length(d1: f64, d2: f64, centre: f64) -> Result<f64, String> {
    let t = belt_angle(d1, d2, centre)?;
    Ok(2.0 * centre * t.cos() + PI / 2.0 * (d1 + d2) + t * (d2 - d1))
}

/// Centre distance for an open belt of pitch length `length`, solved by bisection on
/// [`open_belt_length`] (the length grows with the centre distance).
pub fn open_belt_centre_distance(d1: f64, d2: f64, length: f64) -> Result<f64, String> {
    pos("belt length", length)?;
    pos("small pulley pitch diameter", d1)?;
    pos("large pulley pitch diameter", d2)?;
    if d2 < d1 {
        return Err("the second pulley must be the larger one".into());
    }
    let lo0 = (d2 - d1) / 2.0 * (1.0 + 1e-12);
    let shortest = open_belt_length(d1, d2, lo0)?;
    if length <= shortest {
        return Err(format!(
            "the belt is too short for these pulleys (shortest possible {shortest:.3})"
        ));
    }
    let (mut lo, mut hi) = (lo0, length);
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if open_belt_length(d1, d2, mid)? < length {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Ok(0.5 * (lo + hi))
}

/// Wrap angle on the smaller pulley of an open belt, pi - 2 theta, in degrees.
pub fn open_belt_wrap_deg(d1: f64, d2: f64, centre: f64) -> Result<f64, String> {
    let t = belt_angle(d1, d2, centre)?;
    Ok((PI - 2.0 * t).to_degrees())
}

/// Belt speed in m/s for a pulley of pitch diameter `d` mm turning at `rpm`: v = pi d n / 60 000.
pub fn belt_speed(d: f64, rpm: f64) -> Result<f64, String> {
    pos("pitch diameter", d)?;
    if !rpm.is_finite() || rpm < 0.0 {
        return Err("the speed must be zero or positive".into());
    }
    Ok(PI * d * rpm / 60_000.0)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn near(a: f64, b: f64, tol: f64) {
        assert!(
            (a - b).abs() <= tol,
            "{a} differs from {b} by more than {tol}"
        );
    }

    #[test]
    fn sprocket_z32_p12_7() {
        // 08B-type roller: p = 12.7, d1 = 8.51 would be a table value; the formulas are exercised
        // with d1 = 7.92 (a 0.5 inch chain roller).
        let s = Sprocket::new(12.7, 7.92, 32).unwrap();
        // pitch radius 64.7846 (survey check value, also p / (2 sin(5.625 deg)) by hand)
        near(s.pitch_diameter() / 2.0, 64.784587, 1e-5);
        near(s.pitch_diameter(), 129.569175, 1e-5);
        near(s.root_diameter(), 121.649175, 1e-5);
        near(s.tip_diameter_max(), 137.524175, 1e-5);
        near(s.tip_diameter_min(), 133.714175, 1e-5);
        near(s.seat_radius_min(), 3.9996, 1e-9);
        near(s.seat_radius_max(), 4.137138, 1e-5);
        near(s.seating_angle_max_deg(), 137.1875, 1e-9);
        near(s.seating_angle_min_deg(), 117.1875, 1e-9);
        // 0.12 d1 (z + 2) and 0.008 d1 (z^2 + 180): the smaller is the minimum
        near(s.flank_radius_min(), 32.3136, 1e-9);
        near(s.flank_radius_max(), 76.28544, 1e-9);
        assert!(s.flank_radius_min() < s.flank_radius_max());
        near(s.tooth_angle_deg(), 11.25, 1e-12);
        near(s.measure_over_rollers_gap(), s.root_diameter(), 1e-12);
        assert!(s.tip_diameter_min() < s.tip_diameter_max());
        assert!(s.seat_radius_min() < s.seat_radius_max());
        assert!(s.flank_radius_min() > 0.0);
    }

    #[test]
    fn sprocket_limits_hold_for_all_tooth_counts() {
        for z in 6..=120 {
            let s = Sprocket::new(15.875, 10.16, z).unwrap();
            assert!(s.tip_diameter_min() < s.tip_diameter_max(), "z = {z}");
            assert!(s.tip_diameter_max() > s.pitch_diameter(), "z = {z}");
            assert!(s.seating_angle_min_deg() < s.seating_angle_max_deg());
            assert!(s.root_diameter() > 0.0);
        }
        // A chordal check: adjacent roller centres on the pitch circle are exactly one pitch apart.
        let s = Sprocket::new(12.7, 7.92, 17).unwrap();
        let r = s.pitch_diameter() / 2.0;
        let a = s.tooth_angle_deg().to_radians();
        near(2.0 * r * (a / 2.0).sin(), 12.7, 1e-12);
    }

    #[test]
    fn odd_teeth_measure() {
        let s = Sprocket::new(12.7, 7.92, 17).unwrap();
        // d = 12.7 / sin(10.588 deg) = 69.1273...; times cos(5.294 deg) minus 7.92
        let d = 12.7 / (PI / 17.0).sin();
        near(
            s.measure_over_rollers_gap(),
            d * (PI / 34.0).cos() - 7.92,
            1e-12,
        );
        assert!(s.measure_over_rollers_gap() < s.pitch_diameter() - 7.92 + 1e-9);
        assert!(s.measure_over_rollers_gap() > 0.0);
    }

    #[test]
    fn seat_arc_points() {
        let s = Sprocket::new(12.7, 7.92, 32).unwrap();
        let pts = s.seat_arc(s.seat_radius_min(), 120.0, 4).unwrap();
        assert_eq!(pts.len(), 5);
        let c = s.pitch_diameter() / 2.0;
        for &(x, y) in &pts {
            near((x - c).hypot(y), s.seat_radius_min(), 1e-12);
        }
        // the middle of the arc is the point nearest the sprocket centre
        near(pts[2].0, c - s.seat_radius_min(), 1e-12);
        near(pts[2].1, 0.0, 1e-12);
        // the ends are symmetric about the axis
        near(pts[0].1, -pts[4].1, 1e-12);
        assert!(s.seat_arc(-1.0, 120.0, 4).is_err());
        assert!(s.seat_arc(4.0, 200.0, 4).is_err());
        assert!(s.seat_arc(4.0, 120.0, 0).is_err());
    }

    #[test]
    fn chain_length() {
        // z1 = 19, z2 = 57, C = 40 pitches: 80 + 38 + (38 / 2 pi)^2 / 40 = 118 + 0.916 = 118.9144
        let l = chain_length_pitches(19, 57, 40.0).unwrap();
        near(l, 118.91442, 1e-4);
        assert_eq!(even_links(l).unwrap(), 120);
        assert_eq!(even_links(120.0).unwrap(), 120);
        assert_eq!(even_links(120.1).unwrap(), 122);
        // equal sprockets: 2 C + z
        near(chain_length_pitches(20, 20, 30.0).unwrap(), 80.0, 1e-12);
        assert!(chain_length_pitches(3, 20, 30.0).is_err());
        assert!(chain_length_pitches(20, 20, 0.0).is_err());
    }

    #[test]
    fn timing_pulley() {
        // 20 teeth at 5 mm pitch: d = 100 / pi = 31.8310
        near(timing_pitch_diameter(5.0, 20).unwrap(), 31.830989, 1e-6);
        near(
            timing_outside_diameter(5.0, 20, 0.5).unwrap(),
            30.830989,
            1e-6,
        );
        near(belt_teeth(750.0, 5.0).unwrap(), 150.0, 1e-12);
        assert!(timing_pitch_diameter(5.0, 3).is_err());
        assert!(timing_outside_diameter(5.0, 20, 20.0).is_err());
        assert!(timing_outside_diameter(5.0, 20, -1.0).is_err());
        near(v_pulley_outside_diameter(100.0, 2.8).unwrap(), 105.6, 1e-12);
        assert!(v_pulley_outside_diameter(100.0, -1.0).is_err());
    }

    #[test]
    fn open_belt() {
        // d1 = 50, d2 = 100, C = 200: theta = asin(0.125) = 0.125328;
        // L = 400 cos(theta) + 75 pi + 50 theta = 396.8627 + 235.6194 + 6.2664 = 638.7485 (python).
        let l = open_belt_length(50.0, 100.0, 200.0).unwrap();
        near(l, 638.74854, 1e-4);
        near(
            open_belt_centre_distance(50.0, 100.0, l).unwrap(),
            200.0,
            1e-6,
        );
        // equal pulleys: L = 2 C + pi d
        near(
            open_belt_length(80.0, 80.0, 300.0).unwrap(),
            600.0 + PI * 80.0,
            1e-9,
        );
        // wrap angle: 180 - 2 asin(0.125) in degrees = 165.6385
        near(
            open_belt_wrap_deg(50.0, 100.0, 200.0).unwrap(),
            165.6385,
            1e-3,
        );
        assert!(open_belt_centre_distance(50.0, 100.0, 100.0).is_err());
        assert!(open_belt_length(100.0, 50.0, 200.0).is_err());
        assert!(open_belt_length(50.0, 100.0, 20.0).is_err());
    }

    #[test]
    fn belt_speed_by_hand() {
        // 100 mm at 1500 rpm: pi * 100 * 1500 / 60000 = 7.853982 m/s
        near(belt_speed(100.0, 1500.0).unwrap(), 7.853982, 1e-6);
        assert!(belt_speed(100.0, -1.0).is_err());
    }

    #[test]
    fn sprocket_inputs_are_validated() {
        assert!(Sprocket::new(0.0, 7.92, 20).is_err());
        assert!(Sprocket::new(12.7, 13.0, 20).is_err());
        assert!(Sprocket::new(12.7, 7.92, 5).is_err());
        assert!(Sprocket::new(f64::NAN, 7.92, 20).is_err());
    }
}
