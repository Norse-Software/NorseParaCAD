# The navigation cube: axis letters and the "Match the look" style (21 Nov 2026)

Two findings from a look at the real window: the Z letter of the cube's XYZ axes was covered by an
arrow, and the default cube style did not look like the rest of the interface (cards, ribbon).

## Axis letters

* The letters were painted with their axis, in the far-to-near order of the cube's parts, so any
  nearer arrow head, shaft or face could be painted over a letter. Now every letter is painted
  **last** (after the faces, the arrows and the buttons round the cube), on a small round card in
  the interface's colours (the floating cards' `overlay` at `CARD_OPACITY`, a hairline of
  `border_strong`), in the app's font (medium, `text::SMALL` on the cube, `text::CAPTION` on the
  corner triad).
* Where a letter goes is worked out from the geometry (`viewcube::cube_axes`,
  `viewcube::triad_axes`, `viewcube/axes.rs`): just past the tip of its own arrow; if that place
  touches any shaft (with its stroke width), any head, the ball where the axes meet or another
  letter, it is turned aside in 15 degree steps or moved further out, the nearest clear place
  inside the view. The cube itself and the buttons round it are soft: a letter goes beside them
  when there is room near its tip, so the letter of an axis hidden behind the cube is not laid on a
  face.
* The letter colour is the axis colour moved towards the look's text colour until it has 4.5:1 on
  its card. A style with colours of its own (Obsidian, cement, timber) gets the cards of the dark
  mode of the same look, so nothing bright is painted with it in a light mode either.
* An axis seen end-on has no head (it was a triangle with no direction).

## "Match the look"

* Flat fills from the surface tokens (dark: `raised` to `hover` by how much a face faces the
  light, the chamfers `surface` to `raised`; light: `surface` to `raised`, chamfers `well` to
  `surface`), one hairline of `border_strong` round every facet and button instead of the two-tone
  bevel, no engraving: the face words are one layer in `text` (capped at `#d0d0d0` in the dark
  modes, as before), in the app's medium font at the small text size.
* The face or button under the pointer: the accent mixed over the fill (30 % dark, 14 % light) with
  a 1.5 point accent edge, the word in `text_strong`.
* A soft shadow under the cube: its outline twice, a little lower, in the popups' shadow colour
  (two polygons a frame).
* The other styles are unchanged apart from the letters (painted on the cards, last).

## Tests

* `tests/viewcube_look.rs`: no axis letter of the cube is under a shaft, a head or another letter
  over 450 orientations (standard views, corners, a rolled spiral); the same for the corner triad;
  the letters are the last shapes painted; and pictures drawn on the processor in every look, dark
  and light, at 100/125/150/200 %, where each letter's ink is found inside its box. With
  `SF_CUBE_SHOTS=<folder>` the pictures are written there to be looked at.
