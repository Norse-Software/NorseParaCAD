%
O1000
(Cutting sheet doc2)
(Made by Norse ParaCAD. Not tried on a machine: check it in a simulator first.)
(Dialect generic, units mm)
(Cutting sheet 100 x 80 x 3 mm, zero at the front left corner of its top)
(Cuts through to z=-3.2, 0.2 mm below the sheet, material wood)
(T1: 6 mm router bit)
(Estimated time 0.1 min)
G17 G21 G90 G94 G40 G49 G80
G54
G0 Z5
(6 mm router bit)
T1 M6
S21221 M3
(disc:1: Hole 10.0 mm, cut inside)
G0 X52 Y40 Z5
G1 Z-3.2 F1131.768
G3 X48 Y40 I-2 J0 F3395.305
G3 X52 Y40 I2 J0
G0 Z5
(disc:1: Outline, cut outside)
G0 X73
G1 Z-3.2 F1131.768
G2 X27 Y40 I-23 J0 F3395.305
G2 X73 Y40 I23 J0
G0 Z5
M5
M30
%
