# Gear, spring and drive formulas

The modules `gears`, `springs` and `drives` in `crates/sf-standards` are **formula generators**: pure
arithmetic with no tables copied from standards and no data from any catalogue. They know nothing about
the kernel, the GUI or the parts catalogue; the catalogue wires them to parametric parts (see "Wired
to the catalogue" below). Lengths are in
millimetres, forces in newtons, stresses in MPa, angles in degrees at the interface. Every function
validates its inputs and returns a clear `Err(String)` for a bad value. Standards are named by number
only; nothing of their text is reproduced.

## Gears (`gears.rs`)

Basic rack (ISO 53, profile A): pressure angle 20 degrees, addendum 1.0 m, dedendum 1.25 m (clearance
0.25 m), root fillet radius 0.38 m (the largest fillet that clears the mating tip is
c / (1 - sin alpha) = 0.3799 m; 0.38 is its rounded value).

| Quantity | Formula |
|---|---|
| Pitch / base / tip / root diameter | d = m z; d_b = d cos alpha; d_a = d + 2 m (h_a + x); d_f = d - 2 m (h_f - x) |
| Tooth thickness on the pitch circle | s = m (pi/2 + 2 x tan alpha) |
| Tooth thickness at radius r | s_y = d_y (s/d + inv alpha - inv alpha_y), cos alpha_y = r_b / r |
| Involute function | inv alpha = tan alpha - alpha; point: x = r_b (cos t + t sin t), y = r_b (sin t - t cos t) |
| Undercut limit (ISO 21771 geometry) | z' = 2 (h_a - x) / sin^2 alpha = 17.097 at 20 degrees (textbook "17"); x_min = h_a - z sin^2 alpha / 2 |
| Working pressure angle of a pair | inv alpha_w = inv alpha + 2 tan alpha (x1 + x2)/(z1 + z2) + j / (m (z1 + z2) cos alpha) |
| Centre distance | a = m (z1 + z2)/2 * cos alpha / cos alpha_w (z of a ring gear is negative, so it is m (z2 - z1)/2 for a pair with a ring gear) |
| Transverse contact ratio | external: (sqrt(ra1^2 - rb1^2) + sqrt(ra2^2 - rb2^2) - a sin alpha_w) / (pi m cos alpha); internal: the second root is subtracted and a sin alpha_w added |
| Helical gear | m_t = m_n / cos beta; tan alpha_t = tan alpha_n / cos beta; d = m_t z; sin beta_b = sin beta cos alpha_n; z_v = z / cos^3 beta; lead = pi d / tan beta; axial pitch pi m_n / sin beta; overlap ratio b sin beta / (pi m_n) |
| Straight bevel gears (ISO 23509 geometry) | tan delta_1 = sin Sigma / (z2/z1 + cos Sigma); R_e = d_1 / (2 sin delta_1); theta_a = atan(h_a/R_e); theta_f = atan(h_f/R_e); z_v = z / cos delta |
| Worm gear (type ZA) | lead = pi m z_1; tan gamma = z_1 m / d_1; a = (d_1 + d_2)/2 + x m; efficiency tan gamma / tan(gamma + rho) |
| Rack | pitch pi m, thickness pi m / 2, flank length (h_a + h_f) m / cos alpha |

Module series (ISO 54, first and second choice) are constants in `gears.rs`, with `module_series`
and `nearest_module` helpers. `m = 25.4 / P` converts a diametral pitch.

Not built: the trochoidal root fillet (the root is a radial line to the root circle), tip relief,
tolerances, strength calculation (ISO 6336), spiral bevel and hypoid gears, crossed helical gears.

## Springs (`springs.rs`)

Round wire, mean diameter D, wire d, index C = D/d, active coils n.

| Quantity | Formula |
|---|---|
| Rate (compression and extension) | R = G d^4 / (8 D^3 n) |
| Wahl factor | k_w = (4C - 1)/(4C - 4) + 0.615/C |
| Bergstraesser factor | k = (C + 0.5)/(C - 0.75) |
| Shear stress | tau = k 8 F D / (pi d^3) |
| Solid length | n_t d (ground ends) or (n_t + 1.5) d |
| Minimum gap sum | S_a = n (0.0015 D^2/d + 0.1 d) |
| Buckling (absolute stability) | L_0/D < pi/alpha * sqrt(2 (E - G)/(2 G + E)), alpha = 0.5, 0.707, 1, 2 for the four end guidances |
| Extension spring | F = F_0 + R s; body length (n + 1) d |
| Torsion spring | R = E d^4 / (64 D n) per radian; bending stress K_i 32 M / (pi d^3), K_i = (4C^2 - C - 1)/(4C (C - 1)); leg correction n + (l_1 + l_2)/(3 pi D) |

The formulas follow the structure of EN 13906-1 (compression), -2 (extension) and -3 (torsion). The
deflection-dependent buckling curve of EN 13906-1, fatigue diagrams, non-round wire and disc springs
are not built. A table of shear and Young's moduli for common spring steels (EN 10270-1/-2/-3 and
ASTM A227/A228/A229/A313 families) is included.

## Chain and belt drives (`drives.rs`)

Roller-chain sprocket tooth form from the closed formulas of the ISO 606 annex (pitch p, roller
diameter d_1 as inputs): d = p / sin(180/z); d_f = d - d_1; d_a max = d + 1.25 p - d_1; d_a min =
d + p (1 - 1.6/z) - d_1; seat radius r_i min/max = 0.505 d_1 (+ 0.069 d_1^(1/3)); seating angle
120 - 90/z to 140 - 90/z degrees; flank radius r_e min = 0.12 d_1 (z + 2), max = 0.008 d_1 (z^2 + 180) (until 9 Nov 2026 the two
names were swapped in `drives.rs`; the unit test now checks min < max).
Also: chain length in pitches, synchronous pulley pitch diameter p z / pi, pulley outside diameter
with a given pitch line differential, open-belt length and centre distance, wrap angle, belt speed.
No belt tooth profile and no V-groove table is included.

## Status of the values: what is unverified

Every formula was derived or recalled from textbooks and cross-checked by hand-worked values in the unit
tests (independent calculations, not the same code path). Nothing has been compared with the text of
a standard, because the standards are paid documents. A person with the standards must check, before a
release:

* the ISO 54 module series (including whether 6.5 belongs to the second choice) and the ISO 53 root
  fillet radius of profile A;
* the ISO 606 constants (seat radius, seating angle, flank radius, tip diameter limits);
* the minimum-gap constants of EN 13906-1 and the choice of the Bergstraesser factor;
* the shear and Young's moduli of the spring steel table (handbook values from memory, differing by a
  percent or two between sources).

## Wired to the catalogue

`crates/sf-catalog` (modules `generators`, `make_gears`, `make_springs`, `gear_pair`) makes these
kinds as ordinary parts from parameters (`catalog.make` with `params`; the kinds and their
parameters are in `crates/sf-standards/data/generators.toml`):

* **Spur gear**: the involute flanks are splines through points at equal steps of the roll angle,
  as many as keep the chord within 0.001 m of the true curve (at most 64 a flank); the tip and the
  root are arcs, and the root is a radial line from the base circle (or the start of the involute)
  to the root circle, not the trochoid. One tooth is drawn and patterned round. Profile shift,
  bore, a 45 degree bore chamfer, a hub on one side and a DIN 6885-1 keyway (width from the keys
  table; depth drawn as h/2 + 0.1, not the standard's t2).
* **Helical gear**: a **loft** through turned sections of the transverse outline (the kernel has
  no twisted extrude), one section per 4 degrees of twist (at least 3), turned by b tan beta / r.
  The flanks between sections are lofted, not true helicoids; the volume keeps the transverse area
  (tested to 0.2 %). The answer of `catalog.make` says so in `method`.
* **Internal gear** (ring): the rim less the space inside the teeth; **rack**: trapezoid teeth on a bar.
* **Compression spring**: Coil features (end coils at a pitch of 1.05 d, active coils at the pitch the
  free length leaves; each coil starts a quarter of a wire inside the last so they are one solid);
  ground ends are cut flat at 0 and the free length. **Extension spring**: a close wound body with
  a full loop at each end. **Torsion spring**: a close wound body with straight legs along the
  tangents.
* **Roller chain sprocket**: seats of radius r_i on the pitch circle p / sin(180/z), flanks of
  radius r_e tangent to the seats, the tip circle in the middle of the ISO 606 range (or as given,
  refused outside it); bore, hub and keyway as for a gear. The values used are the middle of each
  ISO 606 range.
* `catalog.gear_pair`: centre distance (with shift and backlash), working pressure angle, contact
  ratio (with the overlap ratio of a helical pair), ratio and turning sense, for spur, helical,
  internal and rack pairs; with an assembly it places the second gear at the centre distance, flush
  with the first, with a gear constraint of the ratio.

Not made yet (refused with `not_made_yet`): bevel gears, worms and worm wheels, pulleys for belts,
and the trochoidal root. A part made from parameters is made once: changing the module or the
number of teeth afterwards means making it again (the sketch holds fixed numbers; the parameters
are kept in the part for reading).

