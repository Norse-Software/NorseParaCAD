# Norse ParaCAD interface icons: the house set

The interface icons of Norse ParaCAD in the family style of Norse Software's programs. This folder holds the
sources, the generator and the generated SVG files; `crates/sf-icons/src/house.rs` embeds and rasterises them.

| Path | What it is |
|---|---|
| `src/glyphs-24.txt` | the 24 grid masters, one block of shapes per icon |
| `src/glyphs-16.txt` | the hand-tuned 16 grid masters (every other icon's 16 grid is derived) |
| `make_icons.py` | the generator (Python standard library only) |
| `svg/<grid>/<style>/<category>/<id>.svg` | the generated files: grid 24 or 16, style mono, active, duo or accent |
| `svg/manifest.json` | id, category, hand-tuned 16 grid, accented parts, body, per icon |
| `../src/house_table.rs` | the generated table that embeds the files in the program |

The files are never edited by hand. After a change to a source:

```bash
python3 -I crates/sf-icons/house/make_icons.py          # writes the files
python3 -I crates/sf-icons/house/make_icons.py --check  # fails when a file is out of date (tools/check.sh, sf-icons tests)
```

## Origin and licence

The drawings are original work for this program, made on the grid from the rules below; nothing is traced from
another program, an icon theme or a service logo. The source format, the roles, the 16 grid derivation and the
painter of `make_icons.py` are adapted from the interface icon generator of Norse Vecpixel, Copyright (c) 2026 Norse
Software, MIT licence (the same licence as this program; see `THIRD-PARTY-NOTICES.md`). Added for this program: the
category tag, the accent marker, the `edge` role, the duo and accent styles, 16 grid forms of every style, the
manifest and the Rust table.

A few common icons (file, open, save, eye, lock, magnifier, ...) can be taken unchanged from the Norse Vecpixel set
when their group is switched; `house::DRAWN_FALLBACK_REUSE` lists the names.

## 1. Grid, stroke, corners

* 24 grid master: live area 3..21, centre 12. 16 grid master: live area 1.5..14.5, centre 8, half-pixel lattice
  (ends, corners and straight edges on x.5).
* Stroke 2 (24) and 1.5 (16), round caps and joins, never thinned when drawn smaller.
* Rectangle corners: the source `rx` x 1.2 when painted (capped at half the short side). **Sketch geometry has sharp
  corners** (no rx): a sketch rectangle is geometry; a frame, a sheet or a block is an object.
* Keylines: circle r 7.5 to 8.6 at the centre; square 16 x 12 or 16 x 16 at 4..20; frame 18 x 15 at (3, 4.5);
  isometric cube 14 wide and 15 high (see 3).

## 2. Roles and what the tones mean

Every shape has a role, which decides how it is painted. One colour (`currentColor`) plus opacity; overlaps are
separated by cut rings (a mask, gap = stroke width), never by a background colour, so an icon works on any ground.

| Role | Paint (mono) | Meaning in a CAD icon |
|---|---|---|
| `line` | stroke 100 % | what the command makes or changes; the result |
| `line2` | stroke 50 % | the context it works on (the face, the base line, the original) |
| `faint` | stroke 32 % | construction, hidden or removed geometry; never the only carrier of meaning |
| `body` | outline; 22 % fill in duo; solid in active | a solid, a part, a plate |
| `edge` | stroke 50 %; knocked out of the active form | the inner edges of an isometric solid |
| `frame` | always an outline | sheets, views, beams that hold a picture inside |
| `dot` | filled | points: end points r 2.2, centres r 1.6; filled arrowheads of drawing dimensions |
| `ghost` | fill 32 % | an area: the overlap of a boolean, a rib's web |
| `hole`, `detail` | filled / stroke; knocked out of the active form | holes and markings inside a body |
| `cut` | gap ring | separates crossing shapes (pencil over a plane, a pin in a hole) |
| `knock`, `neg` | knock-out only / an "off" stroke with a gap on both sides | |
| `grad` | clear to full | result fields (stress) |
| `a:` prefix | as the role; in the accent style at full strength in the accent | the icon's subject |

Line kinds: dotted axes and mirror lines `0 3.2`; dashed alignment and fold lines `2.5 4` or `1.5 3`; dash-dot datum
axes `5 3 0 3`.

## 3. How CAD things are drawn

* **Sketch tools** are flat 2D geometry with dots on the defining points (ends of a line, two corners of a rectangle,
  centre of a circle, ends and mid point of a spline).
* **Constraints** show the geometry at 50 % and the constrained part at full strength.
* **Features that make or locate solids** (extrude, hole, insert, print bed, explode) are drawn in **2:1 pixel
  isometric**: slopes exactly 1/2, vertical edges on whole pixels at 24 and on x.5 at 16, the silhouette as a `body`
  and the inner edges as `edge`. A circle on a face is a 2:1 ellipse. Standard cube:
  `M12 4L19 7.5V15.5L12 19L5 15.5V7.5Z` with edges `M5 7.5L12 11L19 7.5M12 11V19`.
* **Features that change edges or faces** (fillet, chamfer, shell, rib, bend) are drawn as a **section**: a 2D body
  whose changed edge is the subject, so they stay crisp at 16 px.
* **Copies** (patterns, mirror) show the original as a body or a dot and the copies at 50 % (accent: full).
* **Arrows**: open chevron heads, wings 2.5 long; drawing dimensions use small filled triangles. At most one arrow per
  icon, except explode.
* **Badges**: a cut ring r 5.2 and a dot r 3.9 at (18.2, 18.2) for "insert" and "new" variants.
* No text, no letters, no digits, no font-dependent symbols.

## 4. Styles (one source, four looks)

| Style | Use |
|---|---|
| mono | default everywhere |
| active | a toggled command or the current tool on its selected tile |
| duo | bodies filled at 22 % (the duotone look) |
| accent | the subject in the theme's highlight colour: large ribbon buttons, the start screen, help pages |

The accent placeholder in the files is `#4DA3FF`. The program never shows it: it rasterises the accent file as two
white layers (`Style::AccentBase` without the accented parts, `Style::AccentMark` with only them) and tints them with
the ink and the highlight of the theme. Accent means "the part this command is about", never "on" or "selected":
selection keeps the neutral tile.

## 5. Contrast

WCAG 2 non-text contrast asks for 3:1. Measured on the program's panels:

| Part | dark ink `#D5DEE8` on `#1B1B1B` | light ink `#2C3847` on `#F8F8F8` |
|---|---|---|
| full | 12.7 | 11.2 |
| 50 % | 4.1 | 2.7 (0.6 gives about 3.4; 0.54 is the least for 3:1) |
| 32 % | 2.5 | 1.8 |
| 22 % fill | 1.8 | 1.5 |

So the secondary strength is a value per theme (`house::Strength`: 0.5 dark, 0.6 light, every part at 1 in high
contrast); faint parts and duo fills are decoration and never carry meaning alone; accent parts are always drawn at
full strength (the generator does this).

## 6. Sizes and the 16 grid

* An icon is shown at a whole number of physical pixels; 18 physical pixels or fewer use the 16 grid master.
* The 16 master is derived (scale 2/3, points snapped to the lattice) unless the icon has an entry in
  `src/glyphs-16.txt`. **Every isometric solid is hand-tuned** (the snapped slopes of a derived cube break).
* Look at every new icon at 16, 20, 24 and 32 px on a light and a dark ground before it is accepted.

## 7. Names and folders

* Ids are kebab-case English, unique across categories; the category is a folder.
* Categories: `sketch`, `feature`, `sheet`, `assembly`, `drawing`, `sculpt`, `print`, `machining`, `analysis`,
  `catalogue`, `basics`.
* The program's own icon names (`c3d_mate`, `pt_support`, ...) map to these ids through `house::ALIASES`, so callers
  do not change at once; a name without a house icon keeps its old drawing.

## 8. The set

| Category | Icons |
|---|---|
| sketch (16) | line, rectangle, circle, arc, spline, polygon, slot, trim, offset, sketch-mirror, dimension, c-horizontal, c-perpendicular, c-parallel, c-tangent, c-coincident |
| feature (16) | sketch, extrude, revolve, sweep, loft, fillet, chamfer, shell, hole, rib, pattern-linear, pattern-circular, mirror, union, subtract, intersect |
| sheet (3) | flange, bend, unfold |
| assembly (6) | insert, mate, flush, concentric, mate-angle, explode |
| drawing (6) | base-view, section-view, detail-view, dim-angular, note, title-block |
| sculpt (4) | brush-draw, brush-smooth, brush-inflate, brush-grab |
| print (4) | print-bed, supports, brim, layers |
| machining (2) | toolpath, tool |
| analysis (4) | load, support, mesh, stress |
| catalogue (4) | gear, spring, bolt, bearing |
| basics (7) | redo, orbit, view-iso, shaded, wireframe, work-plane, work-axis |

72 icons in 2 grids x 4 styles = 576 SVG files. The weakest at 16 px, to look at again before they are used there:
revolve (the arrow), detail-view, orbit, work-axis, brush-inflate, bearing (dense).
