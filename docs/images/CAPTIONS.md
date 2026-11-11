# Image captions

Taken on 9 Nov 2026 in the real window of the release build (numbered 0.0.1 then, before the first release took the number 26.11.1 alpha), dark
theme, 1600 x 900, on a clean, empty user profile. The demo documents are built by the scripts in
`tools/readme-scenes/`. The tour GIF is 1440 px wide; the print and presentation GIFs are 1280 px wide.

- `norseparacad-tour.gif`: a bearing housing built live (flange sketch made fully constrained,
  extrude, hub, spigot, fillet, counterbored bearing seat, rib and rib pattern, chamfer, rounded rim),
  then the housing assembly opened and its exploded view played. 24.5 s, 15 frames a second.
- `shot-sketch.png`: the fully constrained flange sketch with the constraint list.
- `shot-part.png`: the finished bearing housing and its feature tree.
- `shot-assembly.png`: the housing assembly exploded, with trails.
- `shot-catalogue.png`: the Parts catalogue window over the assembly.
- `shot-sheet-metal.png`: a folded 1.5 mm steel bracket and the Flat pattern window.
- `shot-sculpt.png`: a sculpted handle and the Sculpt layers window.
- `shot-print.png`: the Print tab with the housing on the build plate, filament slots and supports
  (used by `docs/QUICKSTART.md`).
- `norseparacad-print.gif`: print preparation of a camera mount arm (a foot, a post and an arm with a
  pad, standing up on a 256 mm plate): the Print tab, Print Check (overhang under the arm and pad),
  Show overhang, Tree support and **Suggest supports** (seven trees), the supports put in a third
  filament slot and a height band from 0 to 6 mm (the foot) in a second slot, Print Check again
  (251.7 mm2 of overhang still not held; the check says so), and the layer slider moved from layer 1
  to layer 350 with the ghost of the model above the layer. 347 frames, 23.1 s, 1280 px wide, 3.4 MB. The slot and region
  changes were sent over the agent socket while recording; everything else is pointer input.
- `shot-print-supports.png`: the camera mount arm with its tree supports and the black foot, and
  the Check tab of the sidebar.
- `shot-print-layers.png`: the layer preview at layer 71 of 350 (14.2 mm).
- `shot-machining.png`: a cover plate with its toolpath, the Machining window and the Simulate result.
- `shot-mould.png`: a section through a mould (cavity blue, core green) with sprue, runner, gate and
  cooling channels.
- `shot-stress.png`: a finite-element stress check of a cantilever bracket under 4 kN.
- `shot-drawing.png`: an A3 drawing of the housing with dimensions, a hole note, datum A, GD&T
  frames and a surface texture symbol.
- `shot-agent.png`: a cover plate built by an agent over MCP, with the Agent panel.

- `norseparacad-presentation.gif`: the housing assembly with finishes for pictures (red powder coat,
  brushed and polished steel, a stainless bearing, black screws, galvanised washers). In the window:
  the View tab, the Render window set to 1280 x 720, white background and studio light, and the
  traced picture in the window. Then the 61 frames of a six second animation made in the Animate
  system (camera keys round the assembly, the exploded view from 0 to 1) and traced by the program
  with `anim.render` at 1280 x 720, 4 rays a pixel, played at 10 frames a second. 18.7 s, 1280 px wide, 4.8 MB.
- `shot-render.png`: the housing assembly half exploded (t = 0.45), traced by the program with `view.render_realistic` at 1600 x 900, 16 rays a pixel, white background, studio light (`present.py --still`).
- `render-window.png`: the Render window with the traced picture (1280 x 720, white, studio light);
  the live 3D view behind it draws each component in a colour of its own.

Older pictures kept for other pages (from the AppImage of 1 Nov 2026): `shot-home.png`,
`shot-about.png`, `shot-simulate.png`.
