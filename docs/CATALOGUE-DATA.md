# Catalogue data: where the numbers come from

The parts catalogue (`catalog.list`, `catalog.dimensions`, `catalog.make`, the *Parts catalogue*
window) draws standard parts from tables of sizes, and makes gears, springs and chain sprockets
from parameters by the formulas of their standards. This page says where those numbers come from,
under which terms they are shipped, and how far each one has been checked.

## The files

The tables are plain text files in `crates/sf-standards/data`, compiled into the program (nothing
is read from disk at run time):

* `sources.toml`: the **sources registry**, one entry per source the numbers come from.
* `series.toml`: the series of nominal lengths (bolt lengths, pin lengths, key lengths, and the
  lengths the program suggests for threaded rod and profiles).
* `property_classes.toml`: the mechanical property classes of bolts, screws and studs of steel
  (ISO 898-1, see below).
* one file per kind of part, for example `fasteners/iso4017.toml` or `bearings/iso15.toml`: what
  the kind is, its columns with their units, and one row per size.

Every row carries its own provenance:

| Field | Meaning |
|---|---|
| `source` | the ids of its sources in `sources.toml`; the first is where the row was typed from, any further one is what it was cross-checked against |
| `licence` | the licence the values are shipped under; it must be the licence of the first source |
| `verified` | how far the row has been checked (see below) |
| `checked` | for a verified row: against what, by whom and when; empty for an unverified row |
| `note` | anything else a reader should know (optional) |

Every column names its unit (all values are in millimetres today).

A kind may also list `aliases`: other words it is found by in a search. They are the older
numbers that the standard replaced (DIN 933 for ISO 4017, DIN 912 for ISO 4762, DIN 934 for
ISO 4032, DIN 125 for ISO 7089, DIN 9021 for ISO 7093-1 ...) and common names (`grub screw`,
`stud`, `jam nut`, `fender washer`). A name a company uses for its own product is only ever a
search word: it never names a kind, a column or a part.

## What the tables hold

| Group | Kinds (standard) | Sizes |
|---|---|---|
| Bolts | hex head bolts, full and partial thread (ISO 4017, ISO 4014); threaded rod (DIN 976-1); studs with a metal end of 1 d and 2 d (DIN 938, DIN 835) | M1.6 to M64, where the standard has the size |
| Screws | socket head cap (ISO 4762), countersunk socket (ISO 10642), button head socket (ISO 7380-1), slotted cheese and pan head (ISO 1207, ISO 1580), socket set screws with flat and cup point (ISO 4026, ISO 4029) | M1.6 to M64 (socket head cap); the others to the end of their standard |
| Nuts | hex nut, style 1 and 2 (ISO 4032, ISO 4033), thin (ISO 4035), prevailing torque with a non-metallic insert (ISO 7040), with flange (EN 1661) | M1.6 to M64 |
| Washers | flat, chamfered, grade C, small, large and extra large series (ISO 7089, 7090, 7091, 7092, 7093-1, 7094); spring lock washer (DIN 127 B) | M1.6 to M64 |
| Pins | parallel, hardened parallel, taper (ISO 2338, ISO 8734, ISO 2339); slotted spring pins, heavy and light duty (ISO 8752, ISO 13337) | 1 to 50 |
| Rings | retaining rings for shafts and bores (DIN 471, DIN 472) | 3 to 100 |
| Bearings (wave 3) | cylindrical roller bearings NU2xx and NU3xx (ISO 15 boundary plan), tapered roller bearings 302xx and 303xx (ISO 355) | bore 20 to 50 |
| Seals (wave 3) | radial shaft seals, preferred sizes (ISO 6194-1); O-rings of the metric series, cross-sections 2, 3, 4 and 5 mm | shaft 12 to 60; 79 O-ring sizes |
| Profiles (wave 3) | H-beams HEA and HEB with the root radius (EN 10365), rolled equal angles with root and toe radius (EN 10056-1), round and square bars (EN 10060, EN 10059) | HEA and HEB 100 to 300; angles 20 to 150; bars 10 to 100 |

A thread is the coarse metric thread of the size (ISO 261), as before; a part made with a thread
mode gets it modelled, marked or left out. Bearings, keys, O-rings and profiles are as in the
first release.

## Property classes

`property_classes.toml` gives, for each class of ISO 898-1 (4.6, 4.8, 5.6, 5.8, 6.8, 8.8, 9.8,
10.9, 12.9) and range of diameters, the nominal and least tensile strength, the least yield
strength (or stress at 0.2 % non-proportional elongation) and the proof stress, in MPa. A kind of
bolt, screw or stud lists the classes it is made in. `catalog.dimensions` gives, up to M39 (the
end of ISO 898-1), the stress area of the thread, worked from the pitch by the formula of the
standard, and from it the proof load and the least breaking load of each class.
`catalog.make` takes a `property_class` and keeps it in the part's properties. The classes of
nuts (ISO 898-2) and set screws (ISO 898-5) are not in the tables yet.

## Kinds made from parameters

Some kinds have no table of sizes: they are made from parameters by formulas. They are described
in `generators.toml` (in the same folder), one entry per kind with its name, its standard, its
group (`Gears`, `Springs`, `Drives`), search aliases and its parameters. Each parameter has a unit
(`mm`, `deg`, `MPa`, `N` or none), a kind (`number`, `whole` or `choice`), a default, a smallest and
largest value and a one-line meaning. Each kind carries the same provenance as a row (`source`,
`licence`, `verified`, `checked`), and its source is registered with the use `formulas applied`:
the formulas of the standard are worked by the program's own code (`crates/sf-standards/src/gears.rs`,
`springs.rs`, `drives.rs`, described in `docs/GEAR-SPRING-FORMULAS.md`), and no table is typed in.

| Kind | Group | Standard of the formulas |
|---|---|---|
| Spur gear, helical gear, rack | Gears | ISO 53 (basic rack), ISO 54 (module series) |
| Internal gear | Gears | ISO 21771 (geometry) |
| Compression spring | Springs | EN 13906-1 |
| Extension spring | Springs | EN 13906-2 |
| Torsion spring | Springs | EN 13906-3 |
| Roller chain sprocket | Drives | ISO 606 |

`catalog.list` gives these kinds with their parameters, `catalog.dimensions` with `params` checks
the parameters (an error names the one that is wrong) and gives the numbers that follow (pitch,
tip and root diameter, rate, solid length...), and `catalog.make` with `params` builds the part
with ordinary features, every parameter and every derived number kept as a parameter of the part.
The keyway of a gear or sprocket takes its width from the DIN 6885-1 rows of the keys table.

Every kind made from parameters is `unverified` today, as the tables are: see the list of what a
person must check in `docs/GEAR-SPRING-FORMULAS.md`.

## Licences

A row or source may only have one of these licences:

* `facts`: dimensions of a published standard or other document, typed again by the program's
  makers into columns, order and rounding of their own. A dimension is a fact, not a work. The
  text, figures, notes and table layout of the standard are not reproduced; the standard is only
  cited by its number.
* `MIT`: the program's own choices (for example the suggested cut lengths of profiles), under the
  program's licence.
* `CC0-1.0`, `BSD-2-Clause`, `BSD-3-Clause`, `Apache-2.0`, `CC-BY-4.0`: data from an openly
  licensed source, copied with the notice and credit that licence asks for (listed under
  "Copied data" below).

Data under copyleft or share-alike licences (GPL, LGPL, CC BY-SA) and data with a non-commercial
clause is never copied into the program, and no separate data package under such a licence is
shipped. Other programs' and libraries' tables may be read to find our own typing mistakes, but
their values are not copied. Manufacturers' catalogues and commercial part libraries are not used
as sources. Standards are not bought for this work: values that cannot be confirmed against an
openly available source stay marked unverified.

## The verified flag

| Value | Meaning |
|---|---|
| `unverified` | typed from the source named and not compared with anything since |
| `cross-checked` | compared with a second, independent source (named as the second `source`) |
| `human-checked` | compared by a person with the document itself; `checked` says which edition and when |

No row is `human-checked` yet: the tables were typed from the makers' knowledge of the standards,
and no person has yet compared them with the documents. Check the dimensions that matter for your
design against the standard or the supplier's data before you make a part.

Many fastener and ring rows are `cross-checked` (329 of the 544 rows of the fastener, pin and
ring tables in this release). They were compared value by value with the fastener tables of
another open-source project, published under the Apache License 2.0 and registered as
`xcheck-open-tables` with the use `cross-check only`: nothing of it is copied, it only shows our
own typing mistakes. A row is marked `cross-checked` only when every dimension column of the row
was compared and agrees; its `checked` note names the columns. Where that source gives the
largest value of a range and our row the nominal one, the row agrees when the difference is that
of the standard's tolerance (for example the knurl of a socket head, or js15 on a head height).
The rows that source has no values for, or whose values differ from ours, stay `unverified`:
among them the countersunk screws, the set screws' points, the nylon insert nuts, the small
series washers, the spring washers, the threaded rod, the studs, all pins, and a few single rows
(listed with the reasons in the release checklist).

The catalogue window shows the source and the flag of the size chosen, and a part made from the
catalogue carries them in its properties (`Source`, `Verified`). `catalog.dimensions` returns them
as `source` and `verified`, `catalog.list` gives the sources and the weakest flag of each kind,
and `catalog.sources` lists the registry.

## The rules, and the test that keeps them

A test (`crates/sf-standards/tests/data_guard.rs`) refuses the data files when:

* a row or series has no source, or names a source that is not in the registry;
* a row has no licence, a licence that is not on the list above, or a licence that is not that of
  its first source;
* a row is typed from a source that is registered for cross-checking only;
* a row says `cross-checked` or `human-checked` without a note of what it was checked against, or
  `cross-checked` with only one source;
* a source has a licence off the list, an unknown kind or use, or says its facts were copied;
* a file has the wrong shape (a value that is not a number, a column without a unit, a size twice);
* a source whose values were copied under a licence is not credited on this page.

The program itself refuses to start the catalogue with data that breaks these rules.

## Sources cited

The tables in this release re-key facts from these standards (cited, not reproduced): ISO 4014,
ISO 4017, DIN 976-1, DIN 938, DIN 835, ISO 4762, ISO 10642, ISO 7380-1, ISO 1207, ISO 1580,
ISO 4026, ISO 4029, ISO 4032, ISO 4033, ISO 4035, ISO 7040, EN 1661, ISO 7089, ISO 7090,
ISO 7091, ISO 7092, ISO 7093-1, ISO 7094, DIN 127, ISO 898-1, ISO 2338, ISO 8734, ISO 2339,
ISO 8752, ISO 13337, ISO 15, DIN 471, DIN 472, DIN 6885-1, ISO 3601-1, EN 10219-2, EN 10056-1,
EN 10058, DIN 1025-5 and DIN 1026-1. The kinds made from parameters apply the formulas of ISO 53, ISO 54, ISO 21771,
EN 13906-1, EN 13906-2, EN 13906-3 and ISO 606. The thread sizes and pitches come from ISO 261 and ISO 262 (`crates/sf-standards/src/thread.rs`).
Standard designations are used only to say what a part is; no endorsement by a standards body is
implied.

## Copied data

None yet. When values are copied from an openly licensed source, the source gets an entry here
with its registry id, the files that use it, the upstream name and address, the version and date,
the copyright holder, the licence (text in `LICENSES/`) and what was changed.

## The user's own catalogue

The person's own parts (`catalog.own_*`, window *Own Catalogue*) are not part of the shipped
data: nothing is shipped in them, and the rules above apply to what the program ships. Each entry
is a folder (`entry.json` with the table of variants and the supplier data, and `part.sforge`, a
copy of the part) in the project's `catalogue` folder or in the user's (`SF_OWN_CATALOGUE_DIR`, else
`catalogue` in the settings folder). The format (version 1), the CSV rules and the meaning of the
supplier columns (`Vendor`, `ArticleNumber`, `Cost` in the entry's currency, `Mass` in kg) are
written down in `crates/sf-catalog/src/own.rs`. An entry has a free-text `source` for where the
person took the supplier data from; a placed variant is written to `catalogue-parts/` next to the
assembly with that data in its document properties.

## Wave 3 additions (profiles with radii, roller bearings, shaft seals)

The rows of these nine kinds were typed from memory by the program's makers and are all
`unverified`: no person and no second open source has compared them with the standards. What was
checked is arithmetic that does not depend on the typing being right by luck: the area of every
HEA and HEB section, worked from its row with the root radii (A = 2 b tf + (h - 2 tf) tw +
(4 - pi) r^2), agrees within 0.6 % with the areas the makers remember from the tables; the
rolled angles agree within 1 % with their published areas (A = t (2 a - t) + (1 - pi/4) (r1^2 -
2 r2^2)); the NU roller bearings have the same d, D and B as the deep groove bearing of the same
number, and the tapered ones the same d and D as the 62xx and 63xx bearing of the same bore. These
checks use numbers remembered by the same people, so they find slips, not a shared misreading. The
radii of a square or rectangular hollow section are not a column: they follow the rule of
EN 10219-2 (outer radius 2 t up to 6 mm wall, 2.5 t up to 10 mm, 3 t beyond; inner radius that
less the wall), which is also from memory.
