//! Helical springs of round wire: compression, extension and torsion, as pure arithmetic.
//!
//! The formulas are the textbook ones that EN 13906-1 (compression), EN 13906-2 (extension) and
//! EN 13906-3 (torsion) are built on; no table of a standard is copied. Units: millimetres,
//! newtons, megapascals (N/mm^2), so a rate comes out in N/mm (or N mm per radian) and a stress in
//! MPa. Wire diameter `d`, mean coil diameter `D`, spring index `C = D / d`, active coils `n`.
//!
//! Not built: the deflection-dependent buckling curve of EN 13906-1 (only the absolute stability
//! limit, see [`Compression::buckling`]), fatigue (Goodman) diagrams, non-round wire, conical and
//! barrel springs, tolerances of DIN EN 15800, and disc springs (DIN 2093).

use std::f64::consts::PI;

/// A spring steel with its shear modulus G and Young's modulus E in MPa. The numbers are common
/// handbook values for the wire families named in `standard`; handbooks differ by a percent or
/// two, and none was compared with the text of the standard (see docs/GEAR-SPRING-FORMULAS.md).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Material {
    pub name: &'static str,
    /// The standard or specification the wire family belongs to.
    pub standard: &'static str,
    pub shear_modulus_mpa: f64,
    pub youngs_modulus_mpa: f64,
    /// Where the numbers come from.
    pub source: &'static str,
}

/// Common spring steels. All values are unverified against the standards themselves.
pub const MATERIALS: [Material; 7] = [
    Material {
        name: "patent-drawn (cold-drawn unalloyed) wire",
        standard: "EN 10270-1 grades SL, SM, DM, SH, DH",
        shear_modulus_mpa: 81_500.0,
        youngs_modulus_mpa: 206_000.0,
        source: "G and E as used in EN 13906-1 worked examples and German handbooks, from memory",
    },
    Material {
        name: "oil-hardened and tempered wire",
        standard: "EN 10270-2 grades FDC, TDC, VDC",
        shear_modulus_mpa: 79_500.0,
        youngs_modulus_mpa: 206_000.0,
        source: "German handbooks, from memory",
    },
    Material {
        name: "stainless steel wire 1.4310",
        standard: "EN 10270-3",
        shear_modulus_mpa: 71_500.0,
        youngs_modulus_mpa: 185_000.0,
        source: "German handbooks, from memory",
    },
    Material {
        name: "music wire",
        standard: "ASTM A228",
        shear_modulus_mpa: 79_300.0,
        youngs_modulus_mpa: 207_000.0,
        source: "textbook table (11.5 Mpsi and 30 Mpsi converted), from memory",
    },
    Material {
        name: "oil-tempered wire",
        standard: "ASTM A229",
        shear_modulus_mpa: 77_200.0,
        youngs_modulus_mpa: 196_500.0,
        source: "textbook table (11.2 Mpsi and 28.5 Mpsi converted), from memory",
    },
    Material {
        name: "hard-drawn wire",
        standard: "ASTM A227",
        shear_modulus_mpa: 79_300.0,
        youngs_modulus_mpa: 198_000.0,
        source: "textbook table (11.5 Mpsi and 28.8 Mpsi converted), from memory",
    },
    Material {
        name: "stainless steel wire type 302",
        standard: "ASTM A313",
        shear_modulus_mpa: 69_000.0,
        youngs_modulus_mpa: 193_000.0,
        source: "textbook table (10 Mpsi and 28 Mpsi converted), from memory",
    },
];

/// The material whose name or standard contains `text` (case-insensitive), if any.
pub fn material(text: &str) -> Option<&'static Material> {
    let t = text.to_lowercase();
    MATERIALS
        .iter()
        .find(|m| m.name.to_lowercase().contains(&t) || m.standard.to_lowercase().contains(&t))
}

fn pos(name: &str, v: f64) -> Result<f64, String> {
    if v.is_finite() && v > 0.0 {
        Ok(v)
    } else {
        Err(format!("{name} must be a positive number, got {v}"))
    }
}

/// Spring index C = D / d.
pub fn spring_index(wire: f64, mean_diameter: f64) -> Result<f64, String> {
    pos("wire diameter", wire)?;
    pos("mean coil diameter", mean_diameter)?;
    if mean_diameter <= wire {
        return Err("the mean coil diameter must be larger than the wire diameter".into());
    }
    Ok(mean_diameter / wire)
}

/// Wahl factor k_w = (4 C - 1) / (4 C - 4) + 0.615 / C (shear stress with curvature and direct
/// shear). 1.1448 at C = 10.
pub fn wahl_factor(index: f64) -> Result<f64, String> {
    if !index.is_finite() || index <= 1.0 {
        return Err(format!("spring index must be above 1, got {index}"));
    }
    Ok((4.0 * index - 1.0) / (4.0 * index - 4.0) + 0.615 / index)
}

/// Bergstraesser factor k = (C + 0.5) / (C - 0.75), the correction used in DIN 2089 and
/// EN 13906-1 (about 3 percent below the Wahl factor at C = 4, equal within 1 percent at C = 10).
pub fn bergstraesser_factor(index: f64) -> Result<f64, String> {
    if !index.is_finite() || index <= 0.75 {
        return Err(format!("spring index must be above 0.75, got {index}"));
    }
    Ok((index + 0.5) / (index - 0.75))
}

/// Inner-fibre stress factor of a torsion spring, K_i = (4 C^2 - C - 1) / (4 C (C - 1)) (Wahl).
pub fn torsion_stress_factor(index: f64) -> Result<f64, String> {
    if !index.is_finite() || index <= 1.0 {
        return Err(format!("spring index must be above 1, got {index}"));
    }
    Ok((4.0 * index * index - index - 1.0) / (4.0 * index * (index - 1.0)))
}

/// Spring rate of the helical body in N/mm: R = G d^4 / (8 D^3 n). Used for compression and
/// extension springs alike.
pub fn axial_rate(
    g_mpa: f64,
    wire: f64,
    mean_diameter: f64,
    active_coils: f64,
) -> Result<f64, String> {
    pos("shear modulus", g_mpa)?;
    spring_index(wire, mean_diameter)?;
    pos("active coils", active_coils)?;
    Ok(g_mpa * wire.powi(4) / (8.0 * mean_diameter.powi(3) * active_coils))
}

/// Shear stress without correction, tau = 8 F D / (pi d^3), in MPa.
pub fn nominal_shear_stress(force: f64, wire: f64, mean_diameter: f64) -> Result<f64, String> {
    pos("wire diameter", wire)?;
    pos("mean coil diameter", mean_diameter)?;
    if !force.is_finite() {
        return Err(format!("force must be a number, got {force}"));
    }
    Ok(8.0 * force * mean_diameter / (PI * wire.powi(3)))
}

/// The ends of a compression spring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ends {
    /// Closed and ground: solid length n_t d.
    ClosedGround,
    /// Closed, not ground: solid length (n_t + 1.5) d.
    ClosedNotGround,
}

/// How the ends are held, for the buckling limit (the factor alpha of the Haringx/Wahl result).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Guidance {
    /// Both ends on flat, parallel plates that cannot tilt: alpha = 0.5.
    FixedFixed,
    /// One end fixed, the other free to pivot: alpha = 0.707.
    FixedPivot,
    /// Both ends free to pivot: alpha = 1.
    PivotPivot,
    /// One end fixed, the other free: alpha = 2.
    FixedFree,
}

impl Guidance {
    fn alpha(self) -> f64 {
        match self {
            Guidance::FixedFixed => 0.5,
            Guidance::FixedPivot => 0.707,
            Guidance::PivotPivot => 1.0,
            Guidance::FixedFree => 2.0,
        }
    }
}

/// Result of the buckling check.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Buckling {
    /// Slenderness L_0 / D.
    pub slenderness: f64,
    /// The limit of absolute stability for the chosen guidance: pi / alpha * sqrt(2 (E - G) / (2 G + E)).
    pub limit: f64,
    /// True when the slenderness is below the limit: the spring does not buckle at any deflection.
    pub stable: bool,
}

/// A helical compression spring of round wire (EN 13906-1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Compression {
    wire: f64,
    mean_diameter: f64,
    active_coils: f64,
    total_coils: f64,
    g_mpa: f64,
    ends: Ends,
}

impl Compression {
    /// `total_coils` is n_t, the active coils plus the end coils (n_t = n + 2 is usual for closed
    /// and ground ends).
    pub fn new(
        wire: f64,
        mean_diameter: f64,
        active_coils: f64,
        total_coils: f64,
        g_mpa: f64,
        ends: Ends,
    ) -> Result<Compression, String> {
        spring_index(wire, mean_diameter)?;
        pos("active coils", active_coils)?;
        pos("shear modulus", g_mpa)?;
        if !total_coils.is_finite() || total_coils < active_coils {
            return Err(format!(
                "total coils ({total_coils}) cannot be fewer than active coils ({active_coils})"
            ));
        }
        Ok(Compression {
            wire,
            mean_diameter,
            active_coils,
            total_coils,
            g_mpa,
            ends,
        })
    }

    pub fn index(&self) -> f64 {
        self.mean_diameter / self.wire
    }
    /// EN 13906-1 states its formulas for 4 <= D/d <= 12.
    pub fn index_in_range(&self) -> bool {
        (4.0..=12.0).contains(&self.index())
    }
    /// Outside diameter D + d.
    pub fn outer_diameter(&self) -> f64 {
        self.mean_diameter + self.wire
    }
    /// Inside diameter D - d.
    pub fn inner_diameter(&self) -> f64 {
        self.mean_diameter - self.wire
    }
    /// Rate R = G d^4 / (8 D^3 n), N/mm.
    pub fn rate(&self) -> f64 {
        self.g_mpa * self.wire.powi(4) / (8.0 * self.mean_diameter.powi(3) * self.active_coils)
    }
    /// Solid length L_c: n_t d for closed and ground ends, (n_t + 1.5) d for closed and not ground.
    pub fn solid_length(&self) -> f64 {
        match self.ends {
            Ends::ClosedGround => self.total_coils * self.wire,
            Ends::ClosedNotGround => (self.total_coils + 1.5) * self.wire,
        }
    }
    /// Sum of the minimum gaps between active coils at the largest working load,
    /// S_a = n (0.0015 D^2 / d + 0.1 d) (cold-coiled springs, EN 13906-1; constants from memory).
    pub fn min_gap_sum(&self) -> f64 {
        self.active_coils * (0.0015 * self.mean_diameter.powi(2) / self.wire + 0.1 * self.wire)
    }
    /// Free length for a working stroke `stroke` from the free length to the largest working
    /// length: L_0 = L_c + S_a + stroke.
    pub fn free_length_for_stroke(&self, stroke: f64) -> Result<f64, String> {
        pos("stroke", stroke)?;
        Ok(self.solid_length() + self.min_gap_sum() + stroke)
    }
    /// Load at deflection `s`: F = R s.
    pub fn force(&self, deflection: f64) -> Result<f64, String> {
        if !deflection.is_finite() || deflection < 0.0 {
            return Err(format!(
                "deflection must be zero or positive, got {deflection}"
            ));
        }
        Ok(self.rate() * deflection)
    }
    /// Deflection under load `force`: s = F / R.
    pub fn deflection(&self, force: f64) -> Result<f64, String> {
        if !force.is_finite() || force < 0.0 {
            return Err(format!("force must be zero or positive, got {force}"));
        }
        Ok(force / self.rate())
    }
    /// Stored energy at deflection s: W = R s^2 / 2 (N mm).
    pub fn energy(&self, deflection: f64) -> Result<f64, String> {
        Ok(self.force(deflection)? * deflection / 2.0)
    }
    /// Corrected shear stress with the Wahl factor, tau = k_w 8 F D / (pi d^3), MPa.
    pub fn stress_wahl(&self, force: f64) -> Result<f64, String> {
        Ok(
            wahl_factor(self.index())?
                * nominal_shear_stress(force, self.wire, self.mean_diameter)?,
        )
    }
    /// Corrected shear stress with the Bergstraesser factor (DIN 2089 / EN 13906-1 style).
    pub fn stress_bergstraesser(&self, force: f64) -> Result<f64, String> {
        Ok(bergstraesser_factor(self.index())?
            * nominal_shear_stress(force, self.wire, self.mean_diameter)?)
    }
    /// Buckling check for a spring of free length `free_length`: the slenderness L_0 / D against
    /// the absolute stability limit pi / alpha * sqrt(2 (E - G) / (2 G + E)) (Haringx, Wahl; about
    /// 5.2 for steel with both ends fixed, 2.6 with both pivoting). Below the limit no deflection
    /// buckles the spring. Above it, buckling depends on the deflection ratio s / L_0, which the
    /// deflection-dependent curve of EN 13906-1 gives and this function does not.
    pub fn buckling(
        &self,
        free_length: f64,
        youngs_mpa: f64,
        guidance: Guidance,
    ) -> Result<Buckling, String> {
        pos("free length", free_length)?;
        pos("Young's modulus", youngs_mpa)?;
        if youngs_mpa <= self.g_mpa {
            return Err("Young's modulus must be larger than the shear modulus".into());
        }
        let limit = PI / guidance.alpha()
            * (2.0 * (youngs_mpa - self.g_mpa) / (2.0 * self.g_mpa + youngs_mpa)).sqrt();
        let slenderness = free_length / self.mean_diameter;
        Ok(Buckling {
            slenderness,
            limit,
            stable: slenderness < limit,
        })
    }
}

/// A helical extension spring of round wire (EN 13906-2), with initial tension.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Extension {
    wire: f64,
    mean_diameter: f64,
    active_coils: f64,
    g_mpa: f64,
    initial_tension: f64,
}

impl Extension {
    pub fn new(
        wire: f64,
        mean_diameter: f64,
        active_coils: f64,
        g_mpa: f64,
        initial_tension: f64,
    ) -> Result<Extension, String> {
        spring_index(wire, mean_diameter)?;
        pos("active coils", active_coils)?;
        pos("shear modulus", g_mpa)?;
        if !initial_tension.is_finite() || initial_tension < 0.0 {
            return Err(format!(
                "initial tension must be zero or positive, got {initial_tension}"
            ));
        }
        Ok(Extension {
            wire,
            mean_diameter,
            active_coils,
            g_mpa,
            initial_tension,
        })
    }
    pub fn index(&self) -> f64 {
        self.mean_diameter / self.wire
    }
    /// Rate R = G d^4 / (8 D^3 n), N/mm (the same as for compression).
    pub fn rate(&self) -> f64 {
        self.g_mpa * self.wire.powi(4) / (8.0 * self.mean_diameter.powi(3) * self.active_coils)
    }
    /// Body length of a spring with touching coils, L_K = (n + 1) d.
    pub fn body_length(&self) -> f64 {
        (self.active_coils + 1.0) * self.wire
    }
    /// Load at extension `s` beyond the point where the coils start to part: F = F_0 + R s (zero
    /// extension below F_0 means the coils still touch; this returns F_0 for s = 0).
    pub fn force(&self, extension: f64) -> Result<f64, String> {
        if !extension.is_finite() || extension < 0.0 {
            return Err(format!(
                "extension must be zero or positive, got {extension}"
            ));
        }
        Ok(self.initial_tension + self.rate() * extension)
    }
    /// Extension under a load above the initial tension: s = (F - F_0) / R.
    pub fn extension(&self, force: f64) -> Result<f64, String> {
        if !force.is_finite() || force < self.initial_tension {
            return Err(format!(
                "force must be at least the initial tension {}",
                self.initial_tension
            ));
        }
        Ok((force - self.initial_tension) / self.rate())
    }
    /// Shear stress in the body at load F with the Wahl factor.
    pub fn stress_wahl(&self, force: f64) -> Result<f64, String> {
        Ok(
            wahl_factor(self.index())?
                * nominal_shear_stress(force, self.wire, self.mean_diameter)?,
        )
    }
}

/// A helical torsion spring of round wire (EN 13906-3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Torsion {
    wire: f64,
    mean_diameter: f64,
    active_coils: f64,
    e_mpa: f64,
}

impl Torsion {
    pub fn new(
        wire: f64,
        mean_diameter: f64,
        active_coils: f64,
        e_mpa: f64,
    ) -> Result<Torsion, String> {
        spring_index(wire, mean_diameter)?;
        pos("active coils", active_coils)?;
        pos("Young's modulus", e_mpa)?;
        Ok(Torsion {
            wire,
            mean_diameter,
            active_coils,
            e_mpa,
        })
    }
    pub fn index(&self) -> f64 {
        self.mean_diameter / self.wire
    }
    /// Rate per radian, R = E d^4 / (64 D n), N mm/rad.
    pub fn rate_per_radian(&self) -> f64 {
        self.e_mpa * self.wire.powi(4) / (64.0 * self.mean_diameter * self.active_coils)
    }
    /// Rate per degree, N mm/deg.
    pub fn rate_per_degree(&self) -> f64 {
        self.rate_per_radian() * PI / 180.0
    }
    /// Moment at a turn of `degrees`: M = R theta.
    pub fn moment(&self, degrees: f64) -> Result<f64, String> {
        if !degrees.is_finite() || degrees < 0.0 {
            return Err(format!("angle must be zero or positive, got {degrees}"));
        }
        Ok(self.rate_per_degree() * degrees)
    }
    /// Turn in degrees under moment `m` (N mm).
    pub fn angle_deg(&self, moment: f64) -> Result<f64, String> {
        if !moment.is_finite() || moment < 0.0 {
            return Err(format!("moment must be zero or positive, got {moment}"));
        }
        Ok(moment / self.rate_per_degree())
    }
    /// Bending stress at the inner fibre, sigma = K_i 32 M / (pi d^3), MPa.
    pub fn stress(&self, moment: f64) -> Result<f64, String> {
        if !moment.is_finite() {
            return Err(format!("moment must be a number, got {moment}"));
        }
        Ok(torsion_stress_factor(self.index())? * 32.0 * moment / (PI * self.wire.powi(3)))
    }
}

/// Active coils of a torsion spring with straight legs of lengths `leg1` and `leg2` (they add to
/// the body): n = n_body + (l_1 + l_2) / (3 pi D).
pub fn torsion_active_coils(
    body_coils: f64,
    leg1: f64,
    leg2: f64,
    mean_diameter: f64,
) -> Result<f64, String> {
    pos("body coils", body_coils)?;
    pos("mean coil diameter", mean_diameter)?;
    if !leg1.is_finite() || !leg2.is_finite() || leg1 < 0.0 || leg2 < 0.0 {
        return Err("leg lengths must be zero or positive".into());
    }
    Ok(body_coils + (leg1 + leg2) / (3.0 * PI * mean_diameter))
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
    fn rate_by_hand() {
        // d = 2, D = 16, n = 8, G = 79 300: 79300 * 16 / (8 * 4096 * 8) = 1 268 800 / 262 144.
        let s = Compression::new(2.0, 16.0, 8.0, 10.0, 79_300.0, Ends::ClosedGround).unwrap();
        near(s.rate(), 4.840088, 1e-5);
        near(s.rate(), 1_268_800.0 / 262_144.0, 1e-12);
        // survey check value: d = 2, D = 20, n = 10, G = 81 500 -> 2.0375 N/mm
        let t = Compression::new(2.0, 20.0, 10.0, 12.0, 81_500.0, Ends::ClosedGround).unwrap();
        near(t.rate(), 2.0375, 1e-12);
        near(
            axial_rate(81_500.0, 2.0, 20.0, 10.0).unwrap(),
            2.0375,
            1e-12,
        );
    }

    #[test]
    fn rate_scales_like_the_physics() {
        // Doubling the wire diameter multiplies the rate by 16 (at the same D), doubling n halves it,
        // doubling D divides it by 8.
        let r = axial_rate(79_300.0, 2.0, 16.0, 8.0).unwrap();
        near(
            axial_rate(79_300.0, 4.0, 16.0, 8.0).unwrap() / r,
            16.0,
            1e-9,
        );
        near(
            axial_rate(79_300.0, 2.0, 16.0, 16.0).unwrap() / r,
            0.5,
            1e-12,
        );
        near(
            axial_rate(79_300.0, 2.0, 32.0, 8.0).unwrap() / r,
            0.125,
            1e-12,
        );
    }

    #[test]
    fn factors_by_hand() {
        // Wahl at C = 10: 39 / 36 + 0.0615 = 1.14483. At C = 8: 31/28 + 0.076875 = 1.18402.
        near(wahl_factor(10.0).unwrap(), 1.144833, 1e-6);
        near(wahl_factor(8.0).unwrap(), 1.184018, 1e-6);
        // Bergstraesser at C = 8: 8.5 / 7.25 = 1.172414
        near(bergstraesser_factor(8.0).unwrap(), 1.172414, 1e-6);
        // Torsion inner fibre at C = 10: 389 / 360 = 1.080556
        near(torsion_stress_factor(10.0).unwrap(), 1.080556, 1e-6);
        // Both shear corrections agree within 1.5 percent at C = 8 and the factors fall with C.
        assert!(
            (wahl_factor(8.0).unwrap() / bergstraesser_factor(8.0).unwrap() - 1.0).abs() < 0.015
        );
        assert!(wahl_factor(4.0).unwrap() > wahl_factor(12.0).unwrap());
        assert!(wahl_factor(1.0).is_err());
        assert!(bergstraesser_factor(0.5).is_err());
    }

    #[test]
    fn stress_by_hand() {
        let s = Compression::new(2.0, 16.0, 8.0, 10.0, 79_300.0, Ends::ClosedGround).unwrap();
        // F = 50 N: nominal tau = 8 * 50 * 16 / (pi * 8) = 254.648 MPa; times 1.184018 = 301.508.
        near(
            nominal_shear_stress(50.0, 2.0, 16.0).unwrap(),
            254.6479,
            1e-3,
        );
        near(s.stress_wahl(50.0).unwrap(), 301.5077, 2e-3);
        near(
            s.stress_bergstraesser(50.0).unwrap(),
            254.6479 * 1.172414,
            2e-3,
        );
        near(s.stress_wahl(0.0).unwrap(), 0.0, 1e-12);
    }

    #[test]
    fn lengths_and_loads() {
        let s = Compression::new(2.0, 16.0, 8.0, 10.0, 79_300.0, Ends::ClosedGround).unwrap();
        near(s.solid_length(), 20.0, 1e-12);
        let u = Compression::new(2.0, 16.0, 8.0, 10.0, 79_300.0, Ends::ClosedNotGround).unwrap();
        near(u.solid_length(), 23.0, 1e-12);
        near(s.outer_diameter(), 18.0, 1e-12);
        near(s.inner_diameter(), 14.0, 1e-12);
        near(s.index(), 8.0, 1e-12);
        assert!(s.index_in_range());
        // S_a = 8 (0.0015 * 256 / 2 + 0.2) = 8 * 0.392 = 3.136
        near(s.min_gap_sum(), 3.136, 1e-12);
        near(
            s.free_length_for_stroke(15.0).unwrap(),
            20.0 + 3.136 + 15.0,
            1e-12,
        );
        near(s.force(10.0).unwrap(), 48.40088, 1e-4);
        near(s.deflection(s.force(7.0).unwrap()).unwrap(), 7.0, 1e-12);
        near(s.energy(10.0).unwrap(), 0.5 * 48.40088 * 10.0, 1e-3);
        assert!(s.force(-1.0).is_err());
        assert!(
            !Compression::new(1.0, 16.0, 8.0, 10.0, 79_300.0, Ends::ClosedGround)
                .unwrap()
                .index_in_range()
        );
    }

    #[test]
    fn buckling_limit() {
        let s = Compression::new(2.0, 16.0, 8.0, 10.0, 79_300.0, Ends::ClosedGround).unwrap();
        // E = 207 000, G = 79 300: sqrt(2 * 127700 / 365600) = 0.83585; times pi = 2.6258;
        // fixed-fixed (alpha 0.5) 5.2516, pivot-pivot 2.6258, fixed-free 1.3129.
        let b = s.buckling(60.0, 207_000.0, Guidance::FixedFixed).unwrap();
        near(b.limit, 5.2516, 1e-3);
        near(b.slenderness, 3.75, 1e-12);
        assert!(b.stable);
        let p = s.buckling(60.0, 207_000.0, Guidance::PivotPivot).unwrap();
        near(p.limit, 2.6258, 1e-3);
        assert!(!p.stable);
        near(
            s.buckling(60.0, 207_000.0, Guidance::FixedFree)
                .unwrap()
                .limit,
            1.3129,
            1e-3,
        );
        near(
            s.buckling(60.0, 207_000.0, Guidance::FixedPivot)
                .unwrap()
                .limit,
            3.7140,
            2e-3,
        );
        assert!(s.buckling(60.0, 70_000.0, Guidance::FixedFixed).is_err());
        assert!(s.buckling(0.0, 207_000.0, Guidance::FixedFixed).is_err());
    }

    #[test]
    fn extension_spring() {
        let e = Extension::new(2.0, 16.0, 8.0, 79_300.0, 12.0).unwrap();
        near(e.rate(), 4.840088, 1e-5);
        near(e.body_length(), 18.0, 1e-12);
        near(e.force(0.0).unwrap(), 12.0, 1e-12);
        near(e.force(5.0).unwrap(), 12.0 + 24.20044, 1e-4);
        near(e.extension(e.force(3.0).unwrap()).unwrap(), 3.0, 1e-12);
        assert!(e.extension(5.0).is_err());
        near(e.stress_wahl(50.0).unwrap(), 301.5077, 2e-3);
        assert!(Extension::new(2.0, 16.0, 8.0, 79_300.0, -1.0).is_err());
    }

    #[test]
    fn torsion_spring() {
        // E = 206 000, d = 2, D = 16, n = 10: 206000 * 16 / (64 * 16 * 10) = 321.875 N mm/rad.
        let t = Torsion::new(2.0, 16.0, 10.0, 206_000.0).unwrap();
        near(t.rate_per_radian(), 321.875, 1e-9);
        near(t.rate_per_degree(), 321.875 * PI / 180.0, 1e-9);
        near(t.rate_per_degree(), 5.617779, 1e-5);
        near(t.moment(90.0).unwrap(), 505.6001, 1e-3);
        near(t.angle_deg(t.moment(33.0).unwrap()).unwrap(), 33.0, 1e-9);
        // stress at M = 1000 N mm: C = 8, K_i = (256 - 9) / (32 * 7) = 1.102679; 32 M / (pi d^3) = 1273.2395
        near(t.stress(1000.0).unwrap(), 1.102679 * 1273.2395, 5e-3);
        // legs add coils: 10 + (30 + 30) / (3 pi 16) = 10.397887
        near(
            torsion_active_coils(10.0, 30.0, 30.0, 16.0).unwrap(),
            10.397887,
            1e-6,
        );
        assert!(torsion_active_coils(10.0, -1.0, 0.0, 16.0).is_err());
    }

    #[test]
    fn materials_table() {
        assert!(!MATERIALS.is_empty());
        for m in MATERIALS {
            assert!(
                m.shear_modulus_mpa > 60_000.0 && m.shear_modulus_mpa < 90_000.0,
                "{}",
                m.name
            );
            // E / G between 2.4 and 2.8 for steels
            let q = m.youngs_modulus_mpa / m.shear_modulus_mpa;
            assert!(q > 2.3 && q < 2.9, "{}: {q}", m.name);
            assert!(!m.source.is_empty() && !m.standard.is_empty());
        }
        near(material("A228").unwrap().shear_modulus_mpa, 79_300.0, 1e-9);
        near(
            material("en 10270-1").unwrap().shear_modulus_mpa,
            81_500.0,
            1e-9,
        );
        assert!(material("unobtainium").is_none());
    }

    #[test]
    fn inputs_are_validated() {
        assert!(Compression::new(0.0, 16.0, 8.0, 10.0, 79_300.0, Ends::ClosedGround).is_err());
        assert!(Compression::new(2.0, 2.0, 8.0, 10.0, 79_300.0, Ends::ClosedGround).is_err());
        assert!(Compression::new(2.0, 16.0, 0.0, 10.0, 79_300.0, Ends::ClosedGround).is_err());
        assert!(Compression::new(2.0, 16.0, 8.0, 7.0, 79_300.0, Ends::ClosedGround).is_err());
        assert!(Compression::new(2.0, 16.0, 8.0, 10.0, f64::NAN, Ends::ClosedGround).is_err());
        assert!(axial_rate(79_300.0, 2.0, 16.0, -1.0).is_err());
        assert!(Torsion::new(2.0, 16.0, 10.0, 0.0).is_err());
        assert!(spring_index(2.0, f64::INFINITY).is_err());
    }
}
