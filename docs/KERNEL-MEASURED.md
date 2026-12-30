# The kernel and the rebuild, measured

Measured 22 December 2026 (plan items 1.6 and 4.1) on OpenCASCADE 7.9.3, AMD Ryzen 7 9850X3D (8 cores, 16 threads). This is a
record of what is, including what is bad. The first measurement of Part 1 found 12 wrong results; they were put right the same
day (plan 1b.6 and 1b.7), and the numbers below are the measurement after that.

## Part 1: answers known by formula

312 cases. Each has a volume worked out by hand (in the code, next to the case). "Right" means: the volume is within the tolerance
(relative 1e-6; 1e-4 for coils and twisted bars, 1e-3 for one smooth loft through sampled circles), the result is a valid solid,
and any test points lie on the right side. A request that cannot be done is right when it is refused. Time limit 30 s a case.

| Group | Cases | Right | Wrong | Refused | Crashed | Too slow |
|---|---:|---:|---:|---:|---:|---:|
| constant fillet | 61 | 54 | 0 | 7 | 0 | 0 |
| chamfer, equal | 32 | 26 | 0 | 6 | 0 | 0 |
| chamfer, two distances | 18 | 16 | 0 | 2 | 0 | 0 |
| chamfer, distance and angle | 16 | 14 | 0 | 2 | 0 | 0 |
| shell | 37 | 36 | 0 | 1 | 0 | 0 |
| face offset | 25 | 25 | 0 | 0 | 0 | 0 |
| draft | 30 | 30 | 0 | 0 | 0 | 0 |
| boolean with tangent contact | 50 | 50 | 0 | 0 | 0 | 0 |
| sweep | 21 | 21 | 0 | 0 | 0 | 0 |
| loft | 22 | 22 | 0 | 0 | 0 | 0 |
| **all** | **312** | **294** | **0** | **18** | **0** | **0** |

Before the fix: 280 right, 12 wrong, 20 refused. The 0.001 degree draft counts as right because a refusal that says why is
accepted for it.

The whole run takes a few seconds once built.

Repeat:

    cargo test -p sf-kernel --test measured measure_all -- --ignored --nocapture

Each group runs in a process of its own, so a crash or a hang costs one case. The normal `cargo test -p sf-kernel --test measured`
runs a quick subset that must be right.

### What was wrong and is now refused or built

| Case | Was | Now |
|---|---|---|
| shell with no face open (box, ball) | the cavity itself | the wall round a closed hollow, inward, outward or both ways |
| shell, wall too thick (open box 16, open cylinder 10.5, open L 5.5) | the full block unchanged, or a hollow turned inside out | refused: "a wall of … is too thick for this body" |
| fillet, all twelve edges r = 10.5 on a 20 high block | negative volume, no solid | refused, with the room beside the edges (about 10) |
| chamfer, cylinder rim d = 10.5 on radius 10 | no solid | refused, with the room (about 10) |
| sweep, disc radius 5 round a bend of radius 3 | passes through itself | refused: the profile's reach and the bend's radius |
| loft between two sections in one plane | volume 0 | refused: the sections enclose no volume |
| draft of one wall by 0.001 degrees | unchanged, reported as built | refused: it changes nothing (0.01 degrees and up work) |

**How it is checked** (`crates/sf-kernel/src/sanity.rs`). After a fillet, chamfer or draft: every solid still there, a positive
volume, valid, and not the same geometry as before. After a sweep or solid loft: a solid with a volume. After a shell: a wall
with a volume (less than the body when it grew inwards), and no new face nearer to the old surface than the wall asked for (up to
96 faces are sampled; not where an open face is curved). Before a sweep: at every bend of the path the profile must not reach
past the bend's centre (a twist is followed; a guide curve is not). A shell with no face open is the body less its offset.

**Not looked for:** a path that comes back and crosses its own sweep further along, a mitred corner tighter than the profile,
a guided sweep folding, and a blend or boolean that is wrong but has a volume and changed the body.

### Refused though an answer exists (18)

* **17 are exactly at a limit**, where a face shrinks to nothing: a fillet or chamfer as large as the face beside it (r = 20 on a
  20 face), two of them meeting in the middle (r = 15 on a 30 face), twelve edges at half the height, a top edge of a plate at its
  thickness, a chamfer on a tangent chain equal to the corner radius. A hair below the limit works in every case tried (19.999,
  14.999, 9.999).
* **1 is a shell of a rounded body** (corner radius 8 with wall 8, also a limit).

### Conventions the kernel follows (counted as right)

* A chamfer of three edges in a corner ends in a flat triangle (d³/12 more is removed than with mitred planes).
* A shell's outward wall has sharp corners; an inward wall round an inside corner is rounded.
* A plain box is right for every fillet, chamfer, draft and face offset away from the limits above, including three edges in a
  corner, all twelve edges and tangent chains (the 0.001 degree draft is refused).

Not covered: variable radius, free-form (spline) faces, imported bodies, loft rails and sweep guides other than twist, and
touching cases with free-form surfaces. Volume (with a few point tests) is what is checked, not surface quality or area.

## Part 2: how long a rebuild takes

`sf-part` builds every feature again on every change. Times are for `sf_part::rebuild` in a release build: the geometry only, not
tessellation or drawing. **The machine was heavily loaded while measuring (load average 25 to 90 on 16 threads; other builds and tests
were running), so read the medians as upper figures and the spread as wide.**

Repeat:

    cargo test --release -p sf-part --test rebuild_time measure_rebuild -- --ignored --nocapture

`measure_rebuild` runs both measurements (the large one takes many minutes); add `--exact` for the small ones alone.

### The example parts, whole rebuild (ms)

Three measurement runs of 5, 15 and 15 rebuilds each. "Least" is the best single time seen, the middle column the range of the
three medians.

| Part | Features | Least | Median | Most |
|---|---:|---:|---:|---:|
| dragon/body | 13 | 103.95 | 109.69 to 131.37 | 306 |
| sheet_box/Sheet Box | 5 | 68.89 | 84.87 to 152.86 | 222 |
| dragon/wing | 14 | 53.57 | 54.17 to 107.09 | 157 |
| dragon/head | 9 | 42.66 | 42.86 to 51.98 | 63 |
| flange/Flange | 7 | 20.40 | 20.57 to 36.80 | 40 |
| hinge/Arm | 3 | 6.28 | 9.17 to 9.70 | 16 |
| angle_bracket/Angle Bracket | 4 | 5.45 | 5.76 to 8.75 | 71 |
| dragon/leg_lower | 4 | 4.93 | 4.97 to 7.90 | 10 |
| dragon/leg_upper | 4 | 4.88 | 4.97 to 7.60 | 18 |
| bracket/Bracket | 2 | 4.28 | 4.44 to 10.39 | 18 |
| hinge/Base | 2 | 2.98 | 4.20 to 5.12 | 6 |

The other 12 example parts take under 1 ms. "Stair Railing" is made by code, which the test does not allow to run (two
errors), so it is not measured.

### Time per feature

Each figure is the difference between building up to the feature and up to the one before (the rollback bar), so it carries the
noise of two measurements: differences of a few ms either way mean nothing.

* **Small** (Angle Bracket, 4 features, 7 ms; 17 ms in the busiest run): sketches under 0.1 ms, the extrude about 1 ms, the hole
  5 to 6 ms (16 ms in the busiest run).
* **Middle** (dragon wing, 14 features, 53 ms at best): sketches under 0.5 ms; the first two extrudes under 1.5 ms, the five that
  add to a grown body 7 to 14 ms each (least times).
* **Large** (generated, 122 features, 246 faces, 540 edges; 24 cells each with a boss, a rounded top, a hole, a chamfer and a
  pocket). In the first cell: boss 3.8 ms, fillet 1.9, hole 5.1, chamfer 3.0, pocket 7.9.

| Features built | Least, ms | Median, ms | Most, ms | Average per feature since the row above (least) |
|---:|---:|---:|---:|---:|
| 2 | 0.7 | 0.7 | 1.2 | |
| 32 | 212 | 291 | 460 | 7 ms |
| 62 | 774 | 972 | 1469 | 19 ms |
| 92 | 1698 | 2240 | 3247 | 31 ms |
| 122 | 3527 | 4183 | 5174 | 61 ms |

(Seven rebuilds each; a second set of seven, taken later, gave 3584 least and 4634 median for all 122.)

**What this says.** A feature costs more the more the body already has, so the whole time grows about with the square of the number
of features: four times the features of the 32 mark cost seventeen times the time. Changing the last feature of the large part costs
the whole 3.5 to 4 s today, of which the changed feature itself is a few percent at most. That is the gain a stored result per
feature (plan 4.2) can reach for late edits.

**Not obtained:** a reliable time for single features late in the large part. The differences there were swamped by load (some came
out negative), so no split by feature type is given for the large part as a whole. Measure again on a quiet machine before
deciding anything that depends on it.
