//! Gears: involute geometry from the ISO 53 basic rack, as pure arithmetic.
//!
//! Everything here is a formula (no tables of the standards are copied): the sizes of a spur,
//! helical or internal gear, profile shift and the undercut limit, tooth thickness at any radius,
//! the involute curve as points, a gear pair (centre distance with backlash, contact ratio), the
//! rack, straight bevel gears (pitch cone geometry) and worm gears (lead, lead angle, centre
//! distance). Lengths are in millimetres and angles in degrees at the interface (radians inside).
//!
//! Standards named in the comments: ISO 53 (basic rack of cylindrical gears for general and heavy
//! engineering), ISO 54 (modules), ISO 21771 (geometry of involute cylindrical gears, sign rule for
//! internal gears: the number of teeth is negative in the formulas), ISO 23509 (bevel gears) and DIN
//! 3975 (worm gears, type ZA). The preferred module series were typed from memory of ISO 54 and have
//! not been compared with the standard text (see docs/GEAR-SPRING-FORMULAS.md).
//!
//! Not built: the trochoidal root fillet (the root is a plain radial line), tip relief, tolerances,
//! strength (ISO 6336), spiral bevel and hypoid gears, crossed helical gears, non-circular gears.

use std::f64::consts::PI;

/// ISO 53 basic rack, profile A: pressure angle in degrees.
pub const PRESSURE_ANGLE_DEG: f64 = 20.0;
/// ISO 53 basic rack: addendum as a multiple of the module (h_aP = 1.0 m).
pub const ADDENDUM: f64 = 1.0;
/// ISO 53 basic rack: dedendum as a multiple of the module (h_fP = 1.25 m, so clearance c = 0.25 m).
pub const DEDENDUM: f64 = 1.25;
/// ISO 53 basic rack, profile A: root fillet radius as a multiple of the module (rho_fP = 0.38 m).
/// The largest radius that fits is c / (1 - sin alpha) = 0.25 / (1 - sin 20) = 0.3799; 0.38 is
/// its rounded value.
pub const ROOT_FILLET: f64 = 0.38;

/// ISO 54 first choice (preferred) modules in millimetres (typed from memory, not compared).
pub const MODULES_FIRST: [f64; 28] = [
    0.1, 0.12, 0.15, 0.2, 0.25, 0.3, 0.4, 0.5, 0.6, 0.8, 1.0, 1.25, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0,
    6.0, 8.0, 10.0, 12.0, 16.0, 20.0, 25.0, 32.0, 40.0, 50.0,
];
/// ISO 54 second choice modules in millimetres (6.5 is bracketed in the standard; typed from memory).
pub const MODULES_SECOND: [f64; 21] = [
    0.35, 0.7, 0.9, 1.125, 1.375, 1.75, 2.25, 2.75, 3.5, 4.5, 5.5, 6.5, 7.0, 9.0, 11.0, 14.0, 18.0,
    22.0, 28.0, 36.0, 45.0,
];

/// Which module series a value belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Series {
    First,
    Second,
}

/// The series (ISO 54) a module belongs to, if any. Compared with a tolerance of 1e-9.
pub fn module_series(module: f64) -> Option<Series> {
    let has = |list: &[f64]| list.iter().any(|m| (m - module).abs() < 1e-9);
    if has(&MODULES_FIRST) {
        Some(Series::First)
    } else if has(&MODULES_SECOND) {
        Some(Series::Second)
    } else {
        None
    }
}

/// The nearest module of both ISO 54 series to a wanted value (ties go to the smaller module).
pub fn nearest_module(wanted: f64) -> Result<f64, String> {
    finite_pos("module", wanted)?;
    let mut all: Vec<f64> = MODULES_FIRST
        .iter()
        .chain(&MODULES_SECOND)
        .copied()
        .collect();
    all.sort_by(f64::total_cmp);
    let mut best = all[0];
    for m in all {
        if (m - wanted).abs() < (best - wanted).abs() {
            best = m;
        }
    }
    Ok(best)
}

/// Module from the diametral pitch P in teeth per inch: m = 25.4 / P.
pub fn module_from_diametral_pitch(p: f64) -> Result<f64, String> {
    finite_pos("diametral pitch", p)?;
    Ok(25.4 / p)
}

fn finite_pos(name: &str, v: f64) -> Result<f64, String> {
    if v.is_finite() && v > 0.0 {
        Ok(v)
    } else {
        Err(format!("{name} must be a positive number, got {v}"))
    }
}

/// The involute function: inv(alpha) = tan(alpha) - alpha, alpha in radians.
pub fn inv(alpha: f64) -> f64 {
    alpha.tan() - alpha
}

/// The angle (radians) whose involute function is `v`, found by bisection on (0, pi/2).
pub fn inv_inverse(v: f64) -> Result<f64, String> {
    if !v.is_finite() || v < 0.0 {
        return Err(format!("involute value must be zero or positive, got {v}"));
    }
    let (mut lo, mut hi) = (0.0_f64, PI / 2.0 - 1e-12);
    if v > inv(hi) {
        return Err(format!("involute value {v} is too large"));
    }
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if inv(mid) < v {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Ok(0.5 * (lo + hi))
}

/// A point of the involute of a base circle of radius `rb`, at roll angle `t` (radians):
/// x = rb (cos t + t sin t), y = rb (sin t - t cos t). The curve starts at (rb, 0).
pub fn involute_point(rb: f64, t: f64) -> (f64, f64) {
    (rb * (t.cos() + t * t.sin()), rb * (t.sin() - t * t.cos()))
}

/// The involute as `n + 1` points from the base circle out to radius `r_end` (equal steps of the
/// roll angle; the roll angle at radius r is sqrt((r / rb)^2 - 1)).
pub fn involute_polyline(rb: f64, r_end: f64, n: usize) -> Result<Vec<(f64, f64)>, String> {
    finite_pos("base radius", rb)?;
    if !r_end.is_finite() || r_end < rb {
        return Err(format!("end radius {r_end} is inside the base radius {rb}"));
    }
    if n == 0 {
        return Err("the number of segments must be at least 1".into());
    }
    let t_end = ((r_end / rb).powi(2) - 1.0).max(0.0).sqrt();
    Ok((0..=n)
        .map(|i| involute_point(rb, t_end * i as f64 / n as f64))
        .collect())
}

/// The ISO 53 basic rack (also the rack as a gear of infinite diameter).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rack {
    module: f64,
    pressure_angle_deg: f64,
    addendum: f64,
    dedendum: f64,
}

impl Rack {
    /// The standard rack: 20 degrees, addendum 1.0 m, dedendum 1.25 m.
    pub fn iso53(module: f64) -> Result<Rack, String> {
        Rack::custom(module, PRESSURE_ANGLE_DEG, ADDENDUM, DEDENDUM)
    }

    /// A rack with other proportions (`addendum` and `dedendum` are multiples of the module).
    pub fn custom(
        module: f64,
        pressure_angle_deg: f64,
        addendum: f64,
        dedendum: f64,
    ) -> Result<Rack, String> {
        finite_pos("module", module)?;
        check_angle(pressure_angle_deg)?;
        finite_pos("addendum coefficient", addendum)?;
        finite_pos("dedendum coefficient", dedendum)?;
        Ok(Rack {
            module,
            pressure_angle_deg,
            addendum,
            dedendum,
        })
    }

    pub fn module(&self) -> f64 {
        self.module
    }
    /// Pitch p = pi m.
    pub fn pitch(&self) -> f64 {
        PI * self.module
    }
    /// Tooth thickness on the pitch line, pi m / 2.
    pub fn tooth_thickness(&self) -> f64 {
        0.5 * PI * self.module
    }
    pub fn addendum(&self) -> f64 {
        self.addendum * self.module
    }
    pub fn dedendum(&self) -> f64 {
        self.dedendum * self.module
    }
    /// Whole depth (addendum + dedendum).
    pub fn whole_depth(&self) -> f64 {
        self.addendum() + self.dedendum()
    }
    /// Clearance c = dedendum - addendum.
    pub fn clearance(&self) -> f64 {
        self.dedendum() - self.addendum()
    }
    /// Length of one straight flank, whole depth / cos(alpha).
    pub fn flank_length(&self) -> f64 {
        self.whole_depth() / self.pressure_angle_deg.to_radians().cos()
    }
    /// Root fillet radius of ISO 53 profile A, 0.38 m.
    pub fn root_fillet_radius(&self) -> f64 {
        ROOT_FILLET * self.module
    }
    /// The largest root fillet that clears the mating tip: c / (1 - sin alpha).
    pub fn max_root_fillet_radius(&self) -> f64 {
        self.clearance() / (1.0 - self.pressure_angle_deg.to_radians().sin())
    }
    /// The outline of `teeth` teeth (sharp corners) along the x axis, y = 0 on the pitch line, the
    /// first tooth centred on x = 0, left to right: root, flank, tip, flank, root ...
    pub fn profile(&self, teeth: usize) -> Result<Vec<(f64, f64)>, String> {
        if teeth == 0 {
            return Err("a rack needs at least one tooth".into());
        }
        let t = self.pressure_angle_deg.to_radians().tan();
        let (ha, hf) = (self.addendum(), self.dedendum());
        let half = self.tooth_thickness() / 2.0;
        let mut pts = Vec::with_capacity(4 * teeth);
        for i in 0..teeth {
            let c = self.pitch() * i as f64;
            pts.push((c - half - hf * t, -hf));
            pts.push((c - half + ha * t, ha));
            pts.push((c + half - ha * t, ha));
            pts.push((c + half + hf * t, -hf));
        }
        Ok(pts)
    }
    /// Distance from the pinion axis to the rack pitch line for a pinion with profile shift:
    /// d / 2 + x m.
    pub fn pinion_axis_distance(&self, pinion: &Gear) -> f64 {
        pinion.pitch_diameter() / 2.0 + pinion.shift * self.module
    }
    /// Travel of the rack for one turn of a pinion with `teeth` teeth: pi m z.
    pub fn travel_per_turn(&self, teeth: u32) -> f64 {
        self.pitch() * f64::from(teeth)
    }
}

fn check_angle(deg: f64) -> Result<(), String> {
    if deg.is_finite() && deg > 0.0 && deg <= 45.0 {
        Ok(())
    } else {
        Err(format!(
            "pressure angle must be above 0 and at most 45 degrees, got {deg}"
        ))
    }
}

/// An involute cylindrical gear in its transverse section (a spur gear, or the transverse section
/// of a helical gear), external or internal. Fields are private so that a value is always valid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gear {
    module: f64,
    teeth: u32,
    pressure_angle_deg: f64,
    shift: f64,
    addendum: f64,
    dedendum: f64,
    internal: bool,
}

impl Gear {
    /// An external spur gear on the ISO 53 rack (20 degrees, 1.0 m, 1.25 m) with profile shift `x`
    /// (a multiple of the module; 0 for a standard gear).
    pub fn spur(module: f64, teeth: u32, shift: f64) -> Result<Gear, String> {
        Gear::custom(
            module,
            teeth,
            PRESSURE_ANGLE_DEG,
            shift,
            ADDENDUM,
            DEDENDUM,
            false,
        )
    }

    /// An internal (ring) gear on the ISO 53 rack. `shift` is the shift of the tooth in the sign
    /// rule of ISO 21771: positive makes the ring teeth thicker (and shortens the centre distance).
    pub fn internal(module: f64, teeth: u32, shift: f64) -> Result<Gear, String> {
        Gear::custom(
            module,
            teeth,
            PRESSURE_ANGLE_DEG,
            shift,
            ADDENDUM,
            DEDENDUM,
            true,
        )
    }

    /// Any proportions. `addendum` and `dedendum` are multiples of the module. Refuses a gear whose
    /// tip circle is not outside its base circle (external) or inside the pitch circle (internal),
    /// or whose root circle has no positive diameter.
    pub fn custom(
        module: f64,
        teeth: u32,
        pressure_angle_deg: f64,
        shift: f64,
        addendum: f64,
        dedendum: f64,
        internal: bool,
    ) -> Result<Gear, String> {
        finite_pos("module", module)?;
        if teeth < 3 {
            return Err(format!("a gear needs at least 3 teeth, got {teeth}"));
        }
        check_angle(pressure_angle_deg)?;
        if !shift.is_finite() || shift.abs() > 3.0 {
            return Err(format!(
                "profile shift must be between -3 and 3 (times the module), got {shift}"
            ));
        }
        finite_pos("addendum coefficient", addendum)?;
        finite_pos("dedendum coefficient", dedendum)?;
        let g = Gear {
            module,
            teeth,
            pressure_angle_deg,
            shift,
            addendum,
            dedendum,
            internal,
        };
        if g.tip_diameter() <= g.base_diameter() {
            return Err(format!(
                "the tip circle (diameter {:.4}) is not outside the base circle (diameter {:.4}); \
                 the shift is too {}",
                g.tip_diameter(),
                g.base_diameter(),
                if internal { "small" } else { "negative" }
            ));
        }
        if internal && g.tip_diameter() >= g.root_diameter() {
            return Err("the tip circle of the ring gear is not inside its root circle".into());
        }
        if g.root_diameter() <= 0.0 {
            return Err("the root circle would have no positive diameter".into());
        }
        Ok(g)
    }

    pub fn module(&self) -> f64 {
        self.module
    }
    pub fn teeth(&self) -> u32 {
        self.teeth
    }
    pub fn shift(&self) -> f64 {
        self.shift
    }
    pub fn is_internal(&self) -> bool {
        self.internal
    }
    pub fn pressure_angle_deg(&self) -> f64 {
        self.pressure_angle_deg
    }
    fn alpha(&self) -> f64 {
        self.pressure_angle_deg.to_radians()
    }
    /// +1 for an external gear, -1 for an internal one (the sign of z in ISO 21771).
    fn sign(&self) -> f64 {
        if self.internal { -1.0 } else { 1.0 }
    }
    /// The number of teeth with the sign rule of ISO 21771 (negative for a ring gear).
    pub fn signed_teeth(&self) -> f64 {
        self.sign() * f64::from(self.teeth)
    }

    /// Pitch diameter d = m z (reference circle).
    pub fn pitch_diameter(&self) -> f64 {
        self.module * f64::from(self.teeth)
    }
    /// Base diameter d_b = d cos(alpha).
    pub fn base_diameter(&self) -> f64 {
        self.pitch_diameter() * self.alpha().cos()
    }
    /// Tip diameter d_a = d + 2 m (h_a + x) for an external gear; d - 2 m (h_a + x) for a ring gear.
    pub fn tip_diameter(&self) -> f64 {
        self.pitch_diameter() + self.sign() * 2.0 * self.module * (self.addendum + self.shift)
    }
    /// Root diameter d_f = d - 2 m (h_f - x) for an external gear; d + 2 m (h_f - x) for a ring gear.
    pub fn root_diameter(&self) -> f64 {
        self.pitch_diameter() - self.sign() * 2.0 * self.module * (self.dedendum - self.shift)
    }
    /// Whole depth of the tooth, (h_a + h_f) m (unchanged by the shift).
    pub fn whole_depth(&self) -> f64 {
        (self.addendum + self.dedendum) * self.module
    }
    /// Circular pitch p = pi m.
    pub fn circular_pitch(&self) -> f64 {
        PI * self.module
    }
    /// Base pitch p_b = pi m cos(alpha).
    pub fn base_pitch(&self) -> f64 {
        PI * self.module * self.alpha().cos()
    }
    /// Root fillet radius of the generating rack (ISO 53 profile A, 0.38 m).
    pub fn root_fillet_radius(&self) -> f64 {
        ROOT_FILLET * self.module
    }
    /// Tooth thickness on the pitch circle (arc), s = m (pi / 2 + 2 x tan alpha).
    pub fn pitch_thickness(&self) -> f64 {
        self.module * (0.5 * PI + 2.0 * self.shift * self.alpha().tan())
    }

    /// The largest number of teeth that still undercuts at this shift, as the real number
    /// z' = 2 (h_a - x) / sin^2(alpha) (17.097 at 20 degrees and x = 0). Fewer teeth than this
    /// undercut the root. The textbook "z_min = 17" is this value rounded down.
    pub fn min_teeth_theoretical(&self) -> f64 {
        min_teeth(self.alpha().to_degrees(), self.addendum, self.shift)
    }
    /// Whether the generating rack cuts into the root of this (external) gear:
    /// z < 2 (h_a - x) / sin^2(alpha).
    pub fn undercuts(&self) -> bool {
        !self.internal && f64::from(self.teeth) < self.min_teeth_theoretical()
    }
    /// The smallest shift that avoids undercut for this number of teeth:
    /// x_min = h_a - z sin^2(alpha) / 2 (negative when the gear has teeth to spare).
    pub fn min_shift(&self) -> f64 {
        self.addendum - f64::from(self.teeth) * self.alpha().sin().powi(2) / 2.0
    }

    /// Half the angular thickness (radians) of a tooth at radius `r`, measured from the tooth
    /// centre line: s / (2 r_p) - sigma (inv a_y - inv alpha), sigma = +1 external, -1 internal.
    fn half_angle(&self, r: f64) -> Result<f64, String> {
        let rb = self.base_diameter() / 2.0;
        if !r.is_finite() || r < rb * (1.0 - 1e-12) {
            return Err(format!(
                "radius {r} is inside the base radius {rb}: no involute there"
            ));
        }
        let ay = (rb / r).min(1.0).acos();
        let rp = self.pitch_diameter() / 2.0;
        Ok(self.pitch_thickness() / (2.0 * rp) - self.sign() * (inv(ay) - inv(self.alpha())))
    }

    /// Tooth thickness (arc length) on the circle of radius `r`:
    /// s_y = d_y (s / d + inv alpha - inv alpha_y), with cos alpha_y = r_b / r. For a ring gear the
    /// sign of the involute terms is reversed. A negative result means the tooth is already pointed
    /// at a smaller radius.
    pub fn thickness_at_radius(&self, r: f64) -> Result<f64, String> {
        Ok(2.0 * r * self.half_angle(r)?)
    }
    /// Tooth thickness on the tip circle.
    pub fn tip_thickness(&self) -> f64 {
        // The tip circle is checked outside the base circle in `custom`, so this cannot fail.
        self.thickness_at_radius(self.tip_diameter() / 2.0)
            .unwrap_or(f64::NAN)
    }
    /// Whether the tip is sharper than 0.2 m (a common rule of thumb for a hardened tooth is
    /// 0.25 m; 0.2 m is used here as the limit that only warns about very pointed teeth).
    pub fn is_pointed(&self) -> bool {
        self.tip_thickness() < 0.2 * self.module
    }

    /// A point of the flank at radius `r`, with the tooth centre line on the +x axis. `side` is
    /// +1 for the flank on the +y side and -1 for the other.
    pub fn flank_point(&self, r: f64, side: i8) -> Result<(f64, f64), String> {
        let phi = self.half_angle(r)? * if side < 0 { -1.0 } else { 1.0 };
        Ok((r * phi.cos(), r * phi.sin()))
    }

    /// The radius where the involute of the flank starts: the base circle, or the root circle when
    /// that is larger (as it is for a ring gear and for a gear with few teeth the other way round).
    pub fn flank_start_radius(&self) -> f64 {
        let rb = self.base_diameter() / 2.0;
        let rf = self.root_diameter() / 2.0;
        let ra = self.tip_diameter() / 2.0;
        rb.max(rf.min(ra))
    }

    /// The +y flank as `n + 1` points from its start radius to the other end (tip for an external
    /// gear, root for a ring gear), one point per equal step of the radius.
    pub fn flank_polyline(&self, n: usize) -> Result<Vec<(f64, f64)>, String> {
        if n == 0 {
            return Err("the number of segments must be at least 1".into());
        }
        let r0 = self.flank_start_radius();
        let r1 = (self.tip_diameter() / 2.0).max(self.root_diameter() / 2.0);
        (0..=n)
            .map(|i| self.flank_point(r0 + (r1 - r0) * i as f64 / n as f64, 1))
            .collect()
    }

    /// One tooth as a closed polygon around the tooth centre line on +x: the -y flank outward, then
    /// the +y flank back. Where the root circle is inside the base circle the polygon continues
    /// along a radial line down to the root circle (there is no trochoidal fillet). The tip is
    /// closed by a straight chord.
    pub fn tooth_outline(&self, n_per_flank: usize) -> Result<Vec<(f64, f64)>, String> {
        let up = self.flank_polyline(n_per_flank)?;
        let mut pts: Vec<(f64, f64)> = up.iter().map(|&(x, y)| (x, -y)).collect();
        let rf = self.root_diameter() / 2.0;
        let rb = self.base_diameter() / 2.0;
        let (first_x, first_y) = up[0];
        if !self.internal && rf < rb - 1e-12 {
            let k = rf / rb;
            pts.insert(0, (first_x * k, -first_y * k));
        }
        pts.extend(up.iter().rev().copied());
        if !self.internal && rf < rb - 1e-12 {
            let k = rf / rb;
            pts.push((first_x * k, first_y * k));
        }
        Ok(pts)
    }
}

/// z' = 2 (h_a - x) / sin^2(alpha): the number of teeth below which the rack undercuts the root.
pub fn min_teeth(pressure_angle_deg: f64, addendum: f64, shift: f64) -> f64 {
    2.0 * (addendum - shift) / pressure_angle_deg.to_radians().sin().powi(2)
}

/// The working pressure angle (radians) of a pair, from
/// inv a_w = inv a + 2 tan a (x1 + x2) / (z1 + z2) + j / (m (z1 + z2) cos a),
/// with the ISO 21771 sign rule (z negative for a ring gear, so z1 + z2 is negative for an internal
/// pair) and `backlash` the backlash j along the line of action in the transverse section (zero for
/// a pair without backlash). Both gears must have the same module and pressure angle.
pub fn working_pressure_angle(g1: &Gear, g2: &Gear, backlash: f64) -> Result<f64, String> {
    same_rack(g1, g2)?;
    if g1.internal && g2.internal {
        return Err("two ring gears cannot mesh".into());
    }
    if !backlash.is_finite() || backlash < 0.0 {
        return Err(format!("backlash must be zero or positive, got {backlash}"));
    }
    let a = g1.alpha();
    let zs = g1.signed_teeth() + g2.signed_teeth();
    if zs == 0.0 {
        return Err(
            "a ring gear and pinion with equal tooth numbers have no centre distance".into(),
        );
    }
    let v =
        inv(a) + 2.0 * a.tan() * (g1.shift + g2.shift) / zs + backlash / (g1.module * zs * a.cos());
    if g1.internal != g2.internal && zs > 0.0 {
        return Err("the ring gear must have more teeth than the pinion".into());
    }
    inv_inverse(v)
}

fn same_rack(g1: &Gear, g2: &Gear) -> Result<(), String> {
    if (g1.module - g2.module).abs() > 1e-9
        || (g1.pressure_angle_deg - g2.pressure_angle_deg).abs() > 1e-9
    {
        return Err("the two gears must have the same module and pressure angle".into());
    }
    Ok(())
}

/// The standard (reference) centre distance a_0 = m (z1 + z2) / 2, or m (z2 - z1) / 2 for a ring
/// gear (ISO 21771): the pitch circles touch.
pub fn reference_centre_distance(g1: &Gear, g2: &Gear) -> Result<f64, String> {
    same_rack(g1, g2)?;
    Ok((g1.module * (g1.signed_teeth() + g2.signed_teeth()) / 2.0).abs())
}

/// The centre distance of a pair with the wanted backlash: a = a_0 cos(alpha) / cos(alpha_w),
/// alpha_w from [`working_pressure_angle`]. `backlash` is along the line of action, transverse.
pub fn centre_distance(g1: &Gear, g2: &Gear, backlash: f64) -> Result<f64, String> {
    let aw = working_pressure_angle(g1, g2, backlash)?;
    Ok(reference_centre_distance(g1, g2)? * g1.alpha().cos() / aw.cos())
}

/// Transverse contact ratio of a pair at centre distance `a`:
/// external: (sqrt(ra1^2 - rb1^2) + sqrt(ra2^2 - rb2^2) - a sin(alpha_w)) / p_b,
/// internal (g2 is the ring gear): (sqrt(ra1^2 - rb1^2) - sqrt(ra2^2 - rb2^2) + a sin(alpha_w)) / p_b,
/// with cos(alpha_w) = (rb1 + rb2) / a (external) or (rb2 - rb1) / a (internal).
pub fn contact_ratio(g1: &Gear, g2: &Gear, a: f64) -> Result<f64, String> {
    same_rack(g1, g2)?;
    finite_pos("centre distance", a)?;
    let rb1 = g1.base_diameter() / 2.0;
    let rb2 = g2.base_diameter() / 2.0;
    let (ra1, ra2) = (g1.tip_diameter() / 2.0, g2.tip_diameter() / 2.0);
    let t1 = (ra1 * ra1 - rb1 * rb1).sqrt();
    let t2 = (ra2 * ra2 - rb2 * rb2).sqrt();
    let ratio = if g2.internal {
        (rb2 - rb1) / a
    } else {
        (rb1 + rb2) / a
    };
    if ratio <= 0.0 || ratio > 1.0 + 1e-12 {
        return Err("centre distance too small: the base circles overlap".into());
    }
    let sin_w = (1.0 - ratio.min(1.0).powi(2)).sqrt();
    let line = if g2.internal {
        t1 - t2 + a * sin_w
    } else {
        t1 + t2 - a * sin_w
    };
    Ok(line / g1.base_pitch())
}

/// A helical gear described in its normal section (module m_n, pressure angle alpha_n on the
/// cutting rack, shift x_n in multiples of m_n). A pair has the same angle and opposite hands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Helical {
    normal_module: f64,
    teeth: u32,
    helix_angle_deg: f64,
    normal_pressure_angle_deg: f64,
    shift: f64,
}

impl Helical {
    pub fn new(
        normal_module: f64,
        teeth: u32,
        helix_angle_deg: f64,
        normal_pressure_angle_deg: f64,
        shift: f64,
    ) -> Result<Helical, String> {
        finite_pos("normal module", normal_module)?;
        if !helix_angle_deg.is_finite() || helix_angle_deg <= 0.0 || helix_angle_deg >= 45.0 {
            return Err(format!(
                "helix angle must be above 0 and below 45 degrees, got {helix_angle_deg}"
            ));
        }
        check_angle(normal_pressure_angle_deg)?;
        let h = Helical {
            normal_module,
            teeth,
            helix_angle_deg,
            normal_pressure_angle_deg,
            shift,
        };
        h.transverse()?; // validates the rest
        Ok(h)
    }

    fn beta(&self) -> f64 {
        self.helix_angle_deg.to_radians()
    }
    pub fn normal_module(&self) -> f64 {
        self.normal_module
    }
    /// Transverse module m_t = m_n / cos(beta).
    pub fn transverse_module(&self) -> f64 {
        self.normal_module / self.beta().cos()
    }
    /// Transverse pressure angle: tan(alpha_t) = tan(alpha_n) / cos(beta), in degrees.
    pub fn transverse_pressure_angle_deg(&self) -> f64 {
        (self.normal_pressure_angle_deg.to_radians().tan() / self.beta().cos())
            .atan()
            .to_degrees()
    }
    /// Pitch diameter d = m_t z = m_n z / cos(beta).
    pub fn pitch_diameter(&self) -> f64 {
        self.transverse_module() * f64::from(self.teeth)
    }
    /// Base helix angle: sin(beta_b) = sin(beta) cos(alpha_n), in degrees.
    pub fn base_helix_angle_deg(&self) -> f64 {
        (self.beta().sin() * self.normal_pressure_angle_deg.to_radians().cos())
            .asin()
            .to_degrees()
    }
    /// The gear in its transverse section: module m_t, angle alpha_t, shift x_n cos(beta) (the same
    /// distance as x_n m_n), addendum and dedendum coefficients times cos(beta).
    pub fn transverse(&self) -> Result<Gear, String> {
        let cb = self.beta().cos();
        Gear::custom(
            self.transverse_module(),
            self.teeth,
            self.transverse_pressure_angle_deg(),
            self.shift * cb,
            ADDENDUM * cb,
            DEDENDUM * cb,
            false,
        )
    }
    /// Number of teeth of the virtual spur gear, z_v = z / cos^3(beta) (the usual approximation).
    pub fn virtual_teeth(&self) -> f64 {
        f64::from(self.teeth) / self.beta().cos().powi(3)
    }
    /// Lead (axial advance for one turn), pi d / tan(beta).
    pub fn lead(&self) -> f64 {
        PI * self.pitch_diameter() / self.beta().tan()
    }
    /// Axial pitch p_x = pi m_n / sin(beta).
    pub fn axial_pitch(&self) -> f64 {
        PI * self.normal_module / self.beta().sin()
    }
    /// Overlap ratio for face width `b`: b / p_x = b sin(beta) / (pi m_n). The total contact ratio is
    /// the sum of this and the transverse contact ratio.
    pub fn overlap_ratio(&self, face_width: f64) -> Result<f64, String> {
        finite_pos("face width", face_width)?;
        Ok(face_width / self.axial_pitch())
    }
    /// Axial force per tangential force, tan(beta) (the thrust a helical mesh puts on its shaft).
    pub fn thrust_ratio(&self) -> f64 {
        self.beta().tan()
    }
}

/// Centre distance of two helical gears with opposite hands and the same angle, with normal
/// backlash `normal_backlash` (measured normal to the flanks): the line-of-action backlash in the
/// transverse section is j_n / cos(beta_b).
pub fn helical_centre_distance(
    h1: &Helical,
    h2: &Helical,
    normal_backlash: f64,
) -> Result<f64, String> {
    if (h1.helix_angle_deg - h2.helix_angle_deg).abs() > 1e-9
        || (h1.normal_module - h2.normal_module).abs() > 1e-9
    {
        return Err("a helical pair needs the same normal module and helix angle".into());
    }
    if !normal_backlash.is_finite() || normal_backlash < 0.0 {
        return Err(format!(
            "backlash must be zero or positive, got {normal_backlash}"
        ));
    }
    let bb = h1.base_helix_angle_deg().to_radians();
    centre_distance(
        &h1.transverse()?,
        &h2.transverse()?,
        normal_backlash / bb.cos(),
    )
}

/// A pair of straight bevel gears with crossing axes at angle `shaft_angle_deg` (90 for the usual
/// case), described by the outer (heel) module, ISO 23509 pitch cone geometry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bevel {
    module: f64,
    z1: u32,
    z2: u32,
    shaft_angle_deg: f64,
    face_width: f64,
}

impl Bevel {
    pub fn new(
        outer_module: f64,
        z1: u32,
        z2: u32,
        shaft_angle_deg: f64,
        face_width: f64,
    ) -> Result<Bevel, String> {
        finite_pos("module", outer_module)?;
        if z1 < 3 || z2 < 3 {
            return Err("each bevel gear needs at least 3 teeth".into());
        }
        if !shaft_angle_deg.is_finite() || shaft_angle_deg <= 0.0 || shaft_angle_deg >= 180.0 {
            return Err(format!(
                "shaft angle must be between 0 and 180 degrees, got {shaft_angle_deg}"
            ));
        }
        finite_pos("face width", face_width)?;
        let b = Bevel {
            module: outer_module,
            z1,
            z2,
            shaft_angle_deg,
            face_width,
        };
        if face_width >= b.outer_cone_distance() {
            return Err("face width must be smaller than the outer cone distance".into());
        }
        Ok(b)
    }
    fn sigma(&self) -> f64 {
        self.shaft_angle_deg.to_radians()
    }
    /// Pitch cone angle of gear 1: tan(delta_1) = sin(Sigma) / (z2 / z1 + cos(Sigma)); degrees.
    pub fn pitch_angle1_deg(&self) -> f64 {
        let ratio = f64::from(self.z2) / f64::from(self.z1);
        self.sigma()
            .sin()
            .atan2(ratio + self.sigma().cos())
            .to_degrees()
    }
    /// Pitch cone angle of gear 2: Sigma - delta_1; degrees.
    pub fn pitch_angle2_deg(&self) -> f64 {
        self.shaft_angle_deg - self.pitch_angle1_deg()
    }
    /// Outer pitch diameter d = m z of gear 1 or 2 (index 1 or 2).
    pub fn pitch_diameter(&self, gear: u8) -> f64 {
        self.module * f64::from(self.teeth_of(gear))
    }
    fn teeth_of(&self, gear: u8) -> u32 {
        if gear == 1 { self.z1 } else { self.z2 }
    }
    fn delta(&self, gear: u8) -> f64 {
        if gear == 1 {
            self.pitch_angle1_deg().to_radians()
        } else {
            self.pitch_angle2_deg().to_radians()
        }
    }
    /// Outer cone distance R_e = d_1 / (2 sin delta_1) (the same from gear 2).
    pub fn outer_cone_distance(&self) -> f64 {
        self.pitch_diameter(1) / (2.0 * self.delta(1).sin())
    }
    /// Mean cone distance R_m = R_e - b / 2.
    pub fn mean_cone_distance(&self) -> f64 {
        self.outer_cone_distance() - self.face_width / 2.0
    }
    /// Mean module m_m = m R_m / R_e.
    pub fn mean_module(&self) -> f64 {
        self.module * self.mean_cone_distance() / self.outer_cone_distance()
    }
    /// The common rule of thumb b <= R_e / 3.
    pub fn face_width_within_third(&self) -> bool {
        self.face_width <= self.outer_cone_distance() / 3.0 + 1e-12
    }
    /// Outer tip diameter d_ae = d + 2 h_a cos(delta), h_a = m (standard depth, no shift).
    pub fn outer_tip_diameter(&self, gear: u8) -> f64 {
        self.pitch_diameter(gear) + 2.0 * ADDENDUM * self.module * self.delta(gear).cos()
    }
    /// Addendum angle theta_a = atan(h_a / R_e), degrees (tip cone follows the pitch cone by this).
    pub fn addendum_angle_deg(&self) -> f64 {
        (ADDENDUM * self.module / self.outer_cone_distance())
            .atan()
            .to_degrees()
    }
    /// Dedendum angle theta_f = atan(h_f / R_e), degrees.
    pub fn dedendum_angle_deg(&self) -> f64 {
        (DEDENDUM * self.module / self.outer_cone_distance())
            .atan()
            .to_degrees()
    }
    /// Face (tip cone) angle delta_a = delta + theta_a, degrees.
    pub fn face_angle_deg(&self, gear: u8) -> f64 {
        self.delta(gear).to_degrees() + self.addendum_angle_deg()
    }
    /// Root cone angle delta_f = delta - theta_f, degrees.
    pub fn root_angle_deg(&self, gear: u8) -> f64 {
        self.delta(gear).to_degrees() - self.dedendum_angle_deg()
    }
    /// Number of teeth of the virtual (Tredgold) spur gear, z_v = z / cos(delta).
    pub fn virtual_teeth(&self, gear: u8) -> f64 {
        f64::from(self.teeth_of(gear)) / self.delta(gear).cos()
    }
    /// Distance from the cone apex to the outer tip circle plane along the axis:
    /// d / (2 tan delta) - h_a sin(delta).
    pub fn apex_to_crown(&self, gear: u8) -> f64 {
        self.pitch_diameter(gear) / (2.0 * self.delta(gear).tan())
            - ADDENDUM * self.module * self.delta(gear).sin()
    }
}

/// A worm and worm wheel (axes at 90 degrees, DIN 3975 type ZA: straight flanks in the axial
/// section like a rack). The module is the axial module of the worm, which equals the transverse
/// module of the wheel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Worm {
    module: f64,
    starts: u32,
    worm_pitch_diameter: f64,
    wheel_teeth: u32,
    wheel_shift: f64,
}

impl Worm {
    pub fn new(
        axial_module: f64,
        starts: u32,
        worm_pitch_diameter: f64,
        wheel_teeth: u32,
        wheel_shift: f64,
    ) -> Result<Worm, String> {
        finite_pos("module", axial_module)?;
        if starts == 0 || starts > 8 {
            return Err(format!("the worm needs 1 to 8 starts, got {starts}"));
        }
        finite_pos("worm pitch diameter", worm_pitch_diameter)?;
        if wheel_teeth < 3 {
            return Err(format!(
                "the wheel needs at least 3 teeth, got {wheel_teeth}"
            ));
        }
        if !wheel_shift.is_finite() || wheel_shift.abs() > 1.5 {
            return Err(format!(
                "wheel shift must be between -1.5 and 1.5, got {wheel_shift}"
            ));
        }
        Ok(Worm {
            module: axial_module,
            starts,
            worm_pitch_diameter,
            wheel_teeth,
            wheel_shift,
        })
    }
    /// Diameter quotient q = d_1 / m.
    pub fn diameter_quotient(&self) -> f64 {
        self.worm_pitch_diameter / self.module
    }
    /// Axial pitch p_x = pi m.
    pub fn axial_pitch(&self) -> f64 {
        PI * self.module
    }
    /// Lead L = pi m z_1.
    pub fn lead(&self) -> f64 {
        PI * self.module * f64::from(self.starts)
    }
    /// Lead angle: tan(gamma) = L / (pi d_1) = z_1 m / d_1, degrees.
    pub fn lead_angle_deg(&self) -> f64 {
        (f64::from(self.starts) / self.diameter_quotient())
            .atan()
            .to_degrees()
    }
    /// Normal module m_n = m cos(gamma).
    pub fn normal_module(&self) -> f64 {
        self.module * self.lead_angle_deg().to_radians().cos()
    }
    pub fn wheel_pitch_diameter(&self) -> f64 {
        self.module * f64::from(self.wheel_teeth)
    }
    /// Centre distance a = (d_1 + d_2) / 2 + x m.
    pub fn centre_distance(&self) -> f64 {
        (self.worm_pitch_diameter + self.wheel_pitch_diameter()) / 2.0
            + self.wheel_shift * self.module
    }
    /// Speed ratio i = z_2 / z_1.
    pub fn ratio(&self) -> f64 {
        f64::from(self.wheel_teeth) / f64::from(self.starts)
    }
    /// Worm tip diameter d_a1 = d_1 + 2 h_a m.
    pub fn worm_tip_diameter(&self) -> f64 {
        self.worm_pitch_diameter + 2.0 * ADDENDUM * self.module
    }
    /// Worm root diameter d_f1 = d_1 - 2 h_f m.
    pub fn worm_root_diameter(&self) -> f64 {
        self.worm_pitch_diameter - 2.0 * DEDENDUM * self.module
    }
    /// Wheel throat (tip) diameter d_a2 = d_2 + 2 (h_a + x) m.
    pub fn wheel_throat_diameter(&self) -> f64 {
        self.wheel_pitch_diameter() + 2.0 * (ADDENDUM + self.wheel_shift) * self.module
    }
    /// Wheel root diameter d_f2 = d_2 - 2 (h_f - x) m.
    pub fn wheel_root_diameter(&self) -> f64 {
        self.wheel_pitch_diameter() - 2.0 * (DEDENDUM - self.wheel_shift) * self.module
    }
    /// Efficiency of the worm driving the wheel with friction coefficient `mu` (bearings and
    /// churning not counted): tan(gamma) / tan(gamma + rho), tan(rho) = mu.
    pub fn efficiency(&self, mu: f64) -> Result<f64, String> {
        if !mu.is_finite() || mu < 0.0 {
            return Err(format!(
                "friction coefficient must be zero or positive, got {mu}"
            ));
        }
        let g = self.lead_angle_deg().to_radians();
        Ok(g.tan() / (g + mu.atan()).tan())
    }
    /// Self-locking when the lead angle is smaller than the friction angle: tan(gamma) < mu.
    pub fn is_self_locking(&self, mu: f64) -> Result<bool, String> {
        if !mu.is_finite() || mu < 0.0 {
            return Err(format!(
                "friction coefficient must be zero or positive, got {mu}"
            ));
        }
        Ok(self.lead_angle_deg().to_radians().tan() < mu)
    }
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
    fn standard_spur_m2_z20() {
        // Hand: d = 2*20 = 40, da = 40 + 2*2 = 44, df = 40 - 2*2.5 = 35, db = 40 cos 20 = 37.5877.
        let g = Gear::spur(2.0, 20, 0.0).unwrap();
        near(g.pitch_diameter(), 40.0, 1e-12);
        near(g.tip_diameter(), 44.0, 1e-12);
        near(g.root_diameter(), 35.0, 1e-12);
        near(g.base_diameter(), 37.58770483, 1e-7);
        near(g.whole_depth(), 4.5, 1e-12);
        near(g.circular_pitch(), 2.0 * PI, 1e-12);
        near(g.base_pitch(), 5.904, 5e-4);
        near(g.pitch_thickness(), PI, 1e-12);
    }

    #[test]
    fn involute_function_values() {
        // inv(20 deg) = tan 20 - 20 deg in radians = 0.36397023 - 0.34906585 = 0.01490438.
        near(inv(20f64.to_radians()), 0.014904384, 1e-9);
        near(inv(14.5f64.to_radians()), 0.0055448, 1e-6);
        near(inv(0.0), 0.0, 1e-15);
        for a in [0.1, 0.3, 0.5, 0.9, 1.2] {
            near(inv_inverse(inv(a)).unwrap(), a, 1e-12);
        }
        assert!(inv_inverse(-0.1).is_err());
        assert!(inv_inverse(f64::NAN).is_err());
    }

    #[test]
    fn undercut_limit() {
        // 2 / sin^2 20 = 17.097 (hand: sin 20 = 0.34202, squared 0.116978).
        let g = Gear::spur(2.0, 20, 0.0).unwrap();
        near(g.min_teeth_theoretical(), 17.0973, 1e-4);
        assert_eq!(g.min_teeth_theoretical().floor() as u32, 17);
        assert!(!g.undercuts());
        assert!(Gear::spur(2.0, 17, 0.0).unwrap().undercuts());
        assert!(!Gear::spur(2.0, 18, 0.0).unwrap().undercuts());
        // x_min for 17 teeth = 1 - 17 * 0.116978 / 2 = 0.005689; for 10 teeth 0.41511.
        near(
            Gear::spur(2.0, 17, 0.0).unwrap().min_shift(),
            0.0056889,
            1e-6,
        );
        near(Gear::spur(2.0, 10, 0.0).unwrap().min_shift(), 0.4151, 1e-4);
        assert!(!Gear::spur(2.0, 10, 0.42).unwrap().undercuts());
        assert!(Gear::spur(2.0, 10, 0.40).unwrap().undercuts());
        // A shift lowers the limit: at x = 0.5 the limit is 8.55 teeth.
        near(min_teeth(20.0, 1.0, 0.5), 8.5486, 1e-3);
    }

    #[test]
    fn profile_shift_changes_diameters_not_depth() {
        let g = Gear::spur(3.0, 12, 0.4).unwrap();
        near(g.pitch_diameter(), 36.0, 1e-12);
        near(g.tip_diameter(), 36.0 + 2.0 * 3.0 * 1.4, 1e-12);
        near(g.root_diameter(), 36.0 - 2.0 * 3.0 * 0.85, 1e-12);
        near(g.whole_depth(), 3.0 * 2.25, 1e-12);
        near(
            g.pitch_thickness(),
            3.0 * (PI / 2.0 + 0.8 * 20f64.to_radians().tan()),
            1e-12,
        );
    }

    #[test]
    fn thickness_at_radius_oracles() {
        let g = Gear::spur(2.0, 20, 0.0).unwrap();
        // On the pitch circle it is pi m / 2.
        near(g.thickness_at_radius(20.0).unwrap(), PI, 1e-9);
        // On the base circle: s_b = d_b (s/d + inv a) = 37.5877 * (pi/40 + 0.0149044) = 3.51235.
        near(
            g.thickness_at_radius(g.base_diameter() / 2.0).unwrap(),
            3.51235,
            1e-4,
        );
        // Tip circle r = 22: alpha_a = acos(18.79385 / 22) = 31.3175 deg, inv = 0.0.. (hand/python),
        // s_a = 44 (pi/40 + 0.014904 - inv alpha_a) = 1.38976.
        near(g.tip_thickness(), 1.38976, 1e-4);
        assert!(g.thickness_at_radius(18.0).is_err());
        // Thickness falls with the radius.
        assert!(g.thickness_at_radius(21.0).unwrap() > g.thickness_at_radius(22.0).unwrap());
    }

    #[test]
    fn pointed_teeth_are_flagged() {
        let g = Gear::spur(2.0, 12, 1.0).unwrap();
        assert!(g.is_pointed());
        assert!(!Gear::spur(2.0, 20, 0.0).unwrap().is_pointed());
        // A negative shift gives a fat, short-lived tip.
        assert!(
            Gear::spur(2.0, 40, -0.3).unwrap().tip_thickness()
                > Gear::spur(2.0, 40, 0.0).unwrap().tip_thickness()
        );
    }

    #[test]
    fn flank_points_lie_on_the_radius_and_the_involute() {
        let g = Gear::spur(2.0, 20, 0.0).unwrap();
        let rb = g.base_diameter() / 2.0;
        let pl = g.flank_polyline(8).unwrap();
        assert_eq!(pl.len(), 9);
        near(pl[0].0.hypot(pl[0].1), rb, 1e-9);
        near(pl[8].0.hypot(pl[8].1), 22.0, 1e-9);
        // The pitch point sits at angle +s/(2 r) = pi/40 on the +y side.
        let p = g.flank_point(20.0, 1).unwrap();
        near(p.1.atan2(p.0), PI / 40.0, 1e-12);
        let q = g.flank_point(20.0, -1).unwrap();
        near(q.1.atan2(q.0), -PI / 40.0, 1e-12);
        // Involute property: the tangent length equals the arc rolled off. For every flank point
        // sqrt(r^2 - rb^2) = rb * t, where t is the roll angle = inv-angle measured from the start.
        for &(x, y) in &pl {
            let r = x.hypot(y);
            let ay = (rb / r).acos();
            let phi = y.atan2(x);
            let start = g.flank_point(rb, 1).unwrap();
            let phi0 = start.1.atan2(start.0);
            near(phi0 - phi, inv(ay), 1e-12);
        }
    }

    #[test]
    fn involute_polyline_geometry() {
        let pts = involute_polyline(10.0, 12.0, 10).unwrap();
        assert_eq!(pts.len(), 11);
        near(pts[0].0, 10.0, 1e-12);
        near(pts[0].1, 0.0, 1e-12);
        near(pts[10].0.hypot(pts[10].1), 12.0, 1e-9);
        // Roll angle at r = 12 is sqrt(1.44 - 1) = 0.66332; hand values of x and y.
        let t = 0.44f64.sqrt();
        near(pts[10].0, 10.0 * (t.cos() + t * t.sin()), 1e-12);
        assert!(involute_polyline(10.0, 9.0, 4).is_err());
        assert!(involute_polyline(10.0, 12.0, 0).is_err());
        assert!(involute_polyline(0.0, 12.0, 4).is_err());
    }

    #[test]
    fn tooth_outline_is_symmetric_and_closed_form() {
        let g = Gear::spur(2.0, 20, 0.0).unwrap();
        // df = 35 < db = 37.59: the outline continues along radial lines to the root circle.
        let o = g.tooth_outline(6).unwrap();
        assert_eq!(o.len(), 2 * 7 + 2);
        for i in 0..o.len() / 2 {
            let (a, b) = (o[i], o[o.len() - 1 - i]);
            near(a.0, b.0, 1e-12);
            near(a.1, -b.1, 1e-12);
        }
        near(o[0].0.hypot(o[0].1), 17.5, 1e-9);
        // 100 teeth: the root circle is above the base circle, so no radial extension.
        let big = Gear::spur(2.0, 100, 0.0).unwrap();
        assert_eq!(big.tooth_outline(4).unwrap().len(), 10);
    }

    #[test]
    fn pair_centre_distance_and_ratio() {
        let g1 = Gear::spur(2.0, 20, 0.0).unwrap();
        let g2 = Gear::spur(2.0, 40, 0.0).unwrap();
        near(reference_centre_distance(&g1, &g2).unwrap(), 60.0, 1e-12);
        near(centre_distance(&g1, &g2, 0.0).unwrap(), 60.0, 1e-9);
        // Contact ratio computed by hand: (11.4364 + 18.7396 - 20.5212) / 5.9042 = 1.63519.
        near(contact_ratio(&g1, &g2, 60.0).unwrap(), 1.635186, 2e-5);
        // The centre distance is too small if the base circles overlap.
        assert!(contact_ratio(&g1, &g2, 50.0).is_err());
    }

    #[test]
    fn backlash_widens_the_centre_distance() {
        // A first-order oracle: moving the gears apart by da gives a line-of-action backlash of
        // 2 da sin(alpha), so da ~ j / (2 sin 20) = 0.1 / 0.68404 = 0.14619.
        let g1 = Gear::spur(2.0, 20, 0.0).unwrap();
        let g2 = Gear::spur(2.0, 40, 0.0).unwrap();
        let a = centre_distance(&g1, &g2, 0.1).unwrap();
        near(a - 60.0, 0.1 / (2.0 * 20f64.to_radians().sin()), 2.5e-3);
        assert!(centre_distance(&g1, &g2, -0.1).is_err());
    }

    #[test]
    fn working_circles_reproduce_the_backlash() {
        // Independent of the closed formula: at the working pitch radii, the two tooth thicknesses
        // plus the circumferential backlash must fill the working pitch. Shifted pair, m = 3,
        // z = 12 and 30, x = 0.3 and 0.2, backlash 0.1 along the line of action.
        let g1 = Gear::spur(3.0, 12, 0.3).unwrap();
        let g2 = Gear::spur(3.0, 30, 0.2).unwrap();
        let j = 0.1;
        let a = centre_distance(&g1, &g2, j).unwrap();
        near(a, 64.5183664, 1e-5); // python/bisection reference
        let aw = working_pressure_angle(&g1, &g2, j).unwrap();
        near(aw.to_degrees(), 23.4254650, 1e-5);
        let rw1 = g1.base_diameter() / 2.0 / aw.cos();
        let rw2 = g2.base_diameter() / 2.0 / aw.cos();
        near(rw1 + rw2, a, 1e-9);
        let pw = 2.0 * PI * rw1 / 12.0;
        let slack =
            pw - g1.thickness_at_radius(rw1).unwrap() - g2.thickness_at_radius(rw2).unwrap();
        // circumferential backlash j_t = j / cos(alpha_w) on the working pitch circle
        near(slack, j / aw.cos(), 1e-9);
    }

    #[test]
    fn shift_sum_moves_the_centre_distance() {
        // x1 + x2 = 0: no change, whatever the split (V-zero pair).
        let g1 = Gear::spur(2.0, 20, 0.5).unwrap();
        let g2 = Gear::spur(2.0, 40, -0.5).unwrap();
        near(centre_distance(&g1, &g2, 0.0).unwrap(), 60.0, 1e-9);
        // A positive sum widens it.
        let h1 = Gear::spur(2.0, 20, 0.5).unwrap();
        let h2 = Gear::spur(2.0, 40, 0.5).unwrap();
        assert!(centre_distance(&h1, &h2, 0.0).unwrap() > 60.0);
        // different module is refused
        assert!(centre_distance(&g1, &Gear::spur(2.5, 40, 0.0).unwrap(), 0.0).is_err());
    }

    #[test]
    fn internal_gear_and_pair() {
        let ring = Gear::internal(2.0, 60, 0.0).unwrap();
        near(ring.pitch_diameter(), 120.0, 1e-12);
        near(ring.tip_diameter(), 116.0, 1e-12);
        near(ring.root_diameter(), 125.0, 1e-12);
        let pin = Gear::spur(2.0, 20, 0.0).unwrap();
        // a = m (60 - 20) / 2 = 40
        near(centre_distance(&pin, &ring, 0.0).unwrap(), 40.0, 1e-9);
        // Contact ratio by hand: rb1 = 18.79385, ra1 = 22 -> 11.4364; rb2 = 56.38156, ra2 = 58 ->
        // sqrt(3364 - 3178.8) = 13.609; python reference with a sin(alpha_w) = 40 * 0.34202: 1.94966.
        let e = contact_ratio(&pin, &ring, 40.0).unwrap();
        near(e, 1.94966, 1e-4);
        // Ring tooth is thinner near its tip than at the root circle.
        assert!(ring.thickness_at_radius(58.0).unwrap() < ring.thickness_at_radius(62.5).unwrap());
        near(ring.thickness_at_radius(60.0).unwrap(), PI, 1e-9);
        assert!(centre_distance(&ring, &ring, 0.0).is_err());
        // equal tooth numbers (34 is the smallest ring whose tip clears its base circle) and a ring
        // with fewer teeth than the pinion have no centre distance
        let ring34 = Gear::internal(2.0, 34, 0.0).unwrap();
        assert!(centre_distance(&Gear::spur(2.0, 34, 0.0).unwrap(), &ring34, 0.0).is_err());
        assert!(centre_distance(&Gear::spur(2.0, 40, 0.0).unwrap(), &ring34, 0.0).is_err());
        assert!(Gear::internal(2.0, 20, 0.0).is_err());
    }

    #[test]
    fn helical_gear_m1_z20_15deg() {
        let h = Helical::new(1.0, 20, 15.0, 20.0, 0.0).unwrap();
        // Hand: d = 20 / cos 15 = 20.7055; alpha_t = atan(tan20 / cos15) = 20.6469 deg.
        near(h.pitch_diameter(), 20.70552, 1e-5);
        near(h.transverse_module(), 1.035276, 1e-6);
        near(h.transverse_pressure_angle_deg(), 20.646896, 1e-5);
        near(h.base_helix_angle_deg(), 14.076095, 1e-5);
        near(h.virtual_teeth(), 22.192113, 1e-5);
        near(h.lead(), 242.763638, 1e-4);
        near(h.axial_pitch(), PI / 15f64.to_radians().sin(), 1e-9);
        near(
            h.overlap_ratio(20.0).unwrap(),
            20.0 * 15f64.to_radians().sin() / PI,
            1e-12,
        );
        near(h.thrust_ratio(), 15f64.to_radians().tan(), 1e-12);
        let t = h.transverse().unwrap();
        near(t.pitch_diameter(), 20.70552, 1e-5);
        // Tip diameter in the normal section: d + 2 m_n = 22.70552.
        near(t.tip_diameter(), 20.70552 + 2.0, 1e-5);
        assert!(Helical::new(1.0, 20, 0.0, 20.0, 0.0).is_err());
        assert!(Helical::new(1.0, 20, 50.0, 20.0, 0.0).is_err());
    }

    #[test]
    fn helical_pair_centre_distance() {
        let h1 = Helical::new(2.0, 20, 20.0, 20.0, 0.0).unwrap();
        let h2 = Helical::new(2.0, 40, 20.0, 20.0, 0.0).unwrap();
        // a = m_n (z1 + z2) / (2 cos beta) = 2 * 60 / (2 * 0.9396926) = 63.85067
        near(
            helical_centre_distance(&h1, &h2, 0.0).unwrap(),
            63.85067,
            1e-4,
        );
        assert!(helical_centre_distance(&h1, &h2, 0.1).unwrap() > 63.85067);
        let other = Helical::new(2.0, 40, 25.0, 20.0, 0.0).unwrap();
        assert!(helical_centre_distance(&h1, &other, 0.0).is_err());
    }

    #[test]
    fn rack_numbers() {
        let r = Rack::iso53(2.0).unwrap();
        near(r.pitch(), 2.0 * PI, 1e-12);
        near(r.tooth_thickness(), PI, 1e-12);
        near(r.addendum(), 2.0, 1e-12);
        near(r.dedendum(), 2.5, 1e-12);
        near(r.clearance(), 0.5, 1e-12);
        near(r.whole_depth(), 4.5, 1e-12);
        near(r.flank_length(), 4.5 / 20f64.to_radians().cos(), 1e-12);
        near(r.root_fillet_radius(), 0.76, 1e-12);
        // c / (1 - sin 20) = 0.5 / 0.65798 = 0.75992 (hand), just above 0.38 m.
        near(r.max_root_fillet_radius(), 0.75992, 1e-4);
        // 0.38 m is the rounded value of the largest fillet (0.3799 m)
        near(r.root_fillet_radius(), r.max_root_fillet_radius(), 1e-3);
        let pin = Gear::spur(2.0, 20, 0.5).unwrap();
        near(r.pinion_axis_distance(&pin), 21.0, 1e-12);
        near(r.travel_per_turn(20), 40.0 * PI, 1e-9);
    }

    #[test]
    fn rack_profile_outline() {
        let r = Rack::iso53(2.0).unwrap();
        let p = r.profile(2).unwrap();
        assert_eq!(p.len(), 8);
        let t = 20f64.to_radians().tan();
        // First tooth: root corner, tip corner, tip corner, root corner.
        near(p[0].0, -PI / 2.0 - 2.5 * t, 1e-12);
        near(p[0].1, -2.5, 1e-12);
        near(p[1].0, -PI / 2.0 + 2.0 * t, 1e-12);
        near(p[1].1, 2.0, 1e-12);
        near(p[2].0, PI / 2.0 - 2.0 * t, 1e-12);
        near(p[3].0, PI / 2.0 + 2.5 * t, 1e-12);
        // second tooth one pitch to the right
        near(p[4].0 - p[0].0, 2.0 * PI, 1e-12);
        // flank slope is the pressure angle from the vertical
        let slope = (p[1].0 - p[0].0).atan2(p[1].1 - p[0].1);
        near(slope, 20f64.to_radians(), 1e-12);
        assert!(r.profile(0).is_err());
    }

    #[test]
    fn straight_bevel_pair_90() {
        let b = Bevel::new(2.0, 20, 40, 90.0, 12.0).unwrap();
        // tan d1 = 20/40 -> 26.56505 deg, d2 = 63.43495 deg; Re = 40 / (2 sin 26.565) = 44.72136.
        near(b.pitch_angle1_deg(), 26.565051, 1e-5);
        near(b.pitch_angle2_deg(), 63.434949, 1e-5);
        near(b.outer_cone_distance(), 44.721360, 1e-5);
        near(b.outer_cone_distance(), 2.0 * 10.0 * 5f64.sqrt(), 1e-9); // m/2 sqrt(z1^2 + z2^2)
        near(b.mean_cone_distance(), 38.72136, 1e-5);
        near(b.mean_module(), 2.0 * 38.72136 / 44.72136, 1e-6);
        near(b.addendum_angle_deg(), 2.560639, 1e-5);
        near(b.dedendum_angle_deg(), 3.199601, 1e-5);
        near(b.face_angle_deg(1), 26.565051 + 2.560639, 1e-5);
        near(b.root_angle_deg(2), 63.434949 - 3.199601, 1e-5);
        near(
            b.outer_tip_diameter(1),
            40.0 + 4.0 * 26.565051f64.to_radians().cos(),
            1e-6,
        );
        near(
            b.virtual_teeth(1),
            20.0 / 26.565051f64.to_radians().cos(),
            1e-6,
        );
        assert!(b.face_width_within_third());
        assert!(
            !Bevel::new(2.0, 20, 40, 90.0, 20.0)
                .unwrap()
                .face_width_within_third()
        );
        // equal gears: 45 degrees each
        let m = Bevel::new(2.0, 30, 30, 90.0, 10.0).unwrap();
        near(m.pitch_angle1_deg(), 45.0, 1e-9);
        // a non-perpendicular pair: angles add up to the shaft angle
        let n = Bevel::new(2.0, 20, 30, 70.0, 8.0).unwrap();
        near(n.pitch_angle1_deg() + n.pitch_angle2_deg(), 70.0, 1e-12);
        near(
            n.pitch_diameter(1) / (2.0 * n.pitch_angle1_deg().to_radians().sin()),
            n.pitch_diameter(2) / (2.0 * n.pitch_angle2_deg().to_radians().sin()),
            1e-9,
        );
        assert!(Bevel::new(2.0, 20, 40, 90.0, 60.0).is_err());
        assert!(Bevel::new(2.0, 20, 40, 190.0, 6.0).is_err());
    }

    #[test]
    fn worm_pair_basics() {
        // m = 2, z1 = 2, d1 = 22 (q = 11), z2 = 40.
        let w = Worm::new(2.0, 2, 22.0, 40, 0.0).unwrap();
        near(w.lead(), 4.0 * PI, 1e-12);
        near(w.axial_pitch(), 2.0 * PI, 1e-12);
        near(w.lead_angle_deg(), 10.304846, 1e-5);
        near(w.diameter_quotient(), 11.0, 1e-12);
        near(w.wheel_pitch_diameter(), 80.0, 1e-12);
        near(w.centre_distance(), 51.0, 1e-12);
        near(w.ratio(), 20.0, 1e-12);
        near(w.worm_tip_diameter(), 26.0, 1e-12);
        near(w.worm_root_diameter(), 17.0, 1e-12);
        near(w.wheel_throat_diameter(), 84.0, 1e-12);
        near(w.wheel_root_diameter(), 75.0, 1e-12);
        near(
            w.normal_module(),
            2.0 * 10.304846f64.to_radians().cos(),
            1e-6,
        );
        // Efficiency at mu = 0: 1. At mu = 0.1: tan(10.3048) / tan(10.3048 + 5.7106 deg) = 0.6335...
        near(w.efficiency(0.0).unwrap(), 1.0, 1e-12);
        let g = 10.304846f64.to_radians();
        near(
            w.efficiency(0.1).unwrap(),
            g.tan() / (g + 0.1f64.atan()).tan(),
            1e-7,
        );
        near(w.efficiency(0.1).unwrap(), 0.63343, 1e-4);
        assert!(!w.is_self_locking(0.1).unwrap());
        assert!(w.is_self_locking(0.2).unwrap());
        // The shift moves the centre distance by x m.
        near(
            Worm::new(2.0, 2, 22.0, 40, 0.25).unwrap().centre_distance(),
            51.5,
            1e-12,
        );
        assert!(Worm::new(2.0, 0, 22.0, 40, 0.0).is_err());
    }

    #[test]
    fn module_series_and_pitch() {
        assert_eq!(module_series(2.0), Some(Series::First));
        assert_eq!(module_series(2.25), Some(Series::Second));
        assert_eq!(module_series(2.3), None);
        assert!(MODULES_FIRST.windows(2).all(|w| w[0] < w[1]));
        assert!(MODULES_SECOND.windows(2).all(|w| w[0] < w[1]));
        for m in MODULES_FIRST {
            assert!(!MODULES_SECOND.contains(&m));
        }
        near(nearest_module(2.3).unwrap(), 2.25, 1e-12);
        near(nearest_module(7.9).unwrap(), 8.0, 1e-12);
        near(module_from_diametral_pitch(10.0).unwrap(), 2.54, 1e-12);
        assert!(module_from_diametral_pitch(0.0).is_err());
        assert!(nearest_module(-1.0).is_err());
    }

    #[test]
    fn inputs_are_validated() {
        assert!(Gear::spur(0.0, 20, 0.0).is_err());
        assert!(Gear::spur(f64::NAN, 20, 0.0).is_err());
        assert!(Gear::spur(2.0, 2, 0.0).is_err());
        assert!(Gear::spur(2.0, 20, 5.0).is_err());
        assert!(Gear::custom(2.0, 20, 0.0, 0.0, 1.0, 1.25, false).is_err());
        assert!(Gear::custom(2.0, 20, 50.0, 0.0, 1.0, 1.25, false).is_err());
        assert!(Gear::custom(2.0, 20, 20.0, 0.0, -1.0, 1.25, false).is_err());
        // a tip circle inside the base circle
        assert!(Gear::spur(2.0, 6, -2.5).is_err());
        assert!(Rack::iso53(-1.0).is_err());
        assert!(Rack::custom(1.0, 60.0, 1.0, 1.25).is_err());
        assert!(Bevel::new(2.0, 2, 40, 90.0, 5.0).is_err());
    }

    #[test]
    fn deterministic() {
        let a = Gear::spur(2.0, 20, 0.2).unwrap().flank_polyline(5).unwrap();
        let b = Gear::spur(2.0, 20, 0.2).unwrap().flank_polyline(5).unwrap();
        assert_eq!(a, b);
    }
}
