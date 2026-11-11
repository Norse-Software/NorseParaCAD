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
  cut lengths the program suggests for profiles).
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

Today **every row is `unverified`**: the first tables were typed from the makers' knowledge of
the standards, and no person has yet compared them with the documents. Check the dimensions that
matter for your design against the standard or the supplier's data before you make a part.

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
ISO 4017, ISO 4762, ISO 10642, ISO 4032, ISO 4035, ISO 7089, ISO 2338, ISO 8734, ISO 2339, ISO 15,
DIN 471, DIN 472, DIN 6885-1, ISO 3601-1, EN 10219-2, EN 10056-1, EN 10058, DIN 1025-5 and
DIN 1026-1. The kinds made from parameters apply the formulas of ISO 53, ISO 54, ISO 21771,
EN 13906-1, EN 13906-2, EN 13906-3 and ISO 606. The thread sizes and pitches come from ISO 261 and ISO 262 (`crates/sf-standards/src/thread.rs`).
Standard designations are used only to say what a part is; no endorsement by a standards body is
implied.

## Copied data

None yet. When values are copied from an openly licensed source, the source gets an entry here
with its registry id, the files that use it, the upstream name and address, the version and date,
the copyright holder, the licence (text in `LICENSES/`) and what was changed.
