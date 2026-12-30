# Examples

Open any of these with **Open** in Norse ParaCAD. Each file has a one-line description in
**Document Properties**. [`docs/FIRST-HOUR.md`](../docs/FIRST-HOUR.md) says what each one teaches.

The angle bracket, flange, sheet-metal tray, hinge and rule bracket are also cards on the Home page
(`example.list` and `example.open` for agents). A click opens a copy: the files here are never written
to. They travel in the AppImage (`tools/pack-examples.sh` names each file that goes in). Each card's
picture is `preview.png` in the example's folder, drawn by the program's own renderer
(`SF_WRITE_EXAMPLES=1 cargo test -p sf-gui --test home_examples`); draw it again when the example
changes.

| Folder | File | What it is |
|---|---|---|
| `angle_bracket` | `Angle Bracket.sforge` | L-bracket with two holes in the foot (sketch, extrude, hole) |
| `flange` | `Flange.sforge` | round flange with a bore and a circle of six bolt holes (circular pattern) |
| `sheet_box` | `Sheet Box.sforge` | open sheet-metal tray: a floor and four bent walls |
| `hinge` | `Hinge.sforge` (with `Base.sforge`, `Arm.sforge`) | a small assembly with one revolute joint |
| `sculpt_pad` | `Sculpt Pad.sforge` | a block with a sculpt skin and one bump |
| `bracket` | `Bracket.sforge` | a bracket that keeps its proportions (rule and script) |
| `railing` | `Stair Railing.sforge` | a stair railing made almost entirely of code |
| `dragon`, `imp` | `Dragon.sforge`, `Imp.sforge` | large assemblies and sculpts (see their own notes) |

The files of the first five rows are made by `crates/sf-gui/tests/examples_pack.rs`
(`SF_WRITE_EXAMPLES=1 cargo test -p sf-gui --test examples_pack`), and the same test opens each one
through `document.open` and checks its volume and mass against a hand calculation.
