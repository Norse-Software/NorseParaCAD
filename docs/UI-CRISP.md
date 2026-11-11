# A crisper interface (a user wish, 25 Oct 2026)

Measured first, then fixed. Everything here is checked by `crates/sf-gui/tests/ui_crisp.rs` and
the neighbours named under each heading. A real window has **not** been looked at (see the end).

## 1. Contrast

WCAG 2.x ratio of the colour drawn over the colour it sits on (see-through colours such as egui's
weak and disabled text are blended over the ground first). Floors: 4.5:1 for text of normal size,
3:1 for disabled text and for icon strokes. The colours are read from `app::visuals(dark)` and
`sf_icons::Palette`, the one place they are set (`crisp.rs` holds the formula). The test covers
three grounds (panel, text field, window) for each kind of text; the table shows the panel and the
buttons, the rows for the other two grounds are in the test output (`cargo test -p sf-gui --test
ui_crisp -- --nocapture`).

| Theme | What | On | Before | After | Needs |
|---|---|---|---|---|---|
| dark | text | panel | 4.79 | 11.57 | 4.5 |
| dark | weak text / hints / group captions | panel | 2.60 (low) | 6.10 | 4.5 |
| dark | strong text | panel | 16.11 | 16.11 | 4.5 |
| dark | disabled text | panel | 2.09 (low) | 3.75 | 3.0 |
| dark | hyperlink | panel | 6.62 | 7.09 | 4.5 |
| dark | warning text | panel | 7.04 | 9.74 | 4.5 |
| dark | error text | panel | 4.03 (low) | 5.95 | 4.5 |
| dark | button text | button | 5.32 | 7.93 | 4.5 |
| dark | button text, hovered | hovered button | 9.16 | 9.16 | 4.5 |
| dark | button text, pressed | pressed button | 6.42 | 6.42 | 4.5 |
| dark | ribbon text | hovered button | 3.10 (low) | 7.50 | 4.5 |
| dark | ribbon text | pressed button | 1.91 (low) | 4.61 | 4.5 |
| dark | ribbon text | selected button | 1.99 (low) | 7.36 | 4.5 |
| dark | ribbon disabled text | panel | 2.60 (low) | 6.10 | 3.0 |
| dark | selection text | selection | 4.81 | 7.38 | 4.5 |
| dark | icon stroke, line | panel | 11.84 | 11.84 | 3.0 |
| dark | icon stroke, line | hovered button | 7.67 | 7.67 | 3.0 |
| dark | icon stroke, line | selected button | 4.91 | 7.53 | 3.0 |
| dark | icon stroke, accent | panel | 6.45 | 7.68 | 3.0 |
| dark | icon stroke, accent | hovered button | 4.18 | 4.97 | 3.0 |
| dark | icon stroke, accent | selected button | 2.68 (low) | 4.88 | 3.0 |
| dark | icon stroke, solid | panel | 3.33 | 5.01 | 3.0 |
| dark | icon stroke, solid | hovered button | 2.15 (low) | 3.25 | 3.0 |
| dark | icon stroke, solid | selected button | 1.38 (low) | 3.19 | 3.0 |
| dark | icon stroke, warm | panel | 7.32 | 7.32 | 3.0 |
| dark | icon stroke, warm | hovered button | 4.74 | 4.74 | 3.0 |
| dark | icon stroke, warm | selected button | 3.03 | 4.65 | 3.0 |
| dark | icon stroke, green | panel | 7.31 | 7.31 | 3.0 |
| dark | icon stroke, green | hovered button | 4.74 | 4.74 | 3.0 |
| dark | icon stroke, green | selected button | 3.03 | 4.65 | 3.0 |
| dark | icon stroke, red | panel | 4.33 | 5.53 | 3.0 |
| dark | icon stroke, red | hovered button | 2.80 (low) | 3.58 | 3.0 |
| dark | icon stroke, red | selected button | 1.79 (low) | 3.52 | 3.0 |
| dark | icon, disabled (line) | panel | 3.45 | 3.45 | 2.0 |
| light | text | panel | 7.59 | 13.94 | 4.5 |
| light | weak text / hints / group captions | panel | 2.89 (low) | 6.07 | 4.5 |
| light | strong text | panel | 19.77 | 19.77 | 4.5 |
| light | disabled text | panel | 2.35 (low) | 3.01 | 3.0 |
| light | hyperlink | panel | 2.77 (low) | 6.87 | 4.5 |
| light | warning text | panel | 2.79 (low) | 6.17 | 4.5 |
| light | error text | panel | 3.76 (low) | 5.83 | 4.5 |
| light | button text | button | 8.84 | 11.87 | 4.5 |
| light | button text, hovered | hovered button | 15.31 | 15.31 | 4.5 |
| light | button text, pressed | pressed button | 8.53 | 8.53 | 4.5 |
| light | ribbon text | hovered button | 5.88 | 10.80 | 4.5 |
| light | ribbon text | pressed button | 3.27 (low) | 6.01 | 4.5 |
| light | ribbon text | selected button | 4.17 (low) | 10.37 | 4.5 |
| light | ribbon disabled text | panel | 2.89 (low) | 6.07 | 3.0 |
| light | selection text | selection | 4.29 (low) | 5.80 | 4.5 |
| light | icon stroke, line | panel | 11.21 | 11.21 | 3.0 |
| light | icon stroke, line | hovered button | 8.68 | 8.68 | 3.0 |
| light | icon stroke, line | selected button | 6.16 | 8.34 | 3.0 |
| light | icon stroke, accent | panel | 5.56 | 5.56 | 3.0 |
| light | icon stroke, accent | hovered button | 4.31 | 4.31 | 3.0 |
| light | icon stroke, accent | selected button | 3.06 | 4.14 | 3.0 |
| light | icon stroke, solid | panel | 2.80 (low) | 4.30 | 3.0 |
| light | icon stroke, solid | hovered button | 2.17 (low) | 3.33 | 3.0 |
| light | icon stroke, solid | selected button | 1.54 (low) | 3.20 | 3.0 |
| light | icon stroke, warm | panel | 3.24 | 5.01 | 3.0 |
| light | icon stroke, warm | hovered button | 2.51 (low) | 3.88 | 3.0 |
| light | icon stroke, warm | selected button | 1.78 (low) | 3.73 | 3.0 |
| light | icon stroke, green | panel | 3.70 | 5.11 | 3.0 |
| light | icon stroke, green | hovered button | 2.87 (low) | 3.96 | 3.0 |
| light | icon stroke, green | selected button | 2.03 (low) | 3.80 | 3.0 |
| light | icon stroke, red | panel | 5.18 | 5.18 | 3.0 |
| light | icon stroke, red | hovered button | 4.01 | 4.01 | 3.0 |
| light | icon stroke, red | selected button | 2.84 (low) | 3.85 | 3.0 |
| light | icon, disabled (line) | panel | 2.43 | 2.43 | 2.0 |

What changed: dark text 140 grey -> (214,219,226), weak text a solid (152,160,172) instead of 55 %
of the text colour, light text (36,40,46), light weak text (88,95,106), links, warnings and errors
darker or lighter per theme, selected button darker in the dark theme (46,66,92) and paler in the
light one (196,218,246). Icons: `Palette::dark_screen()` lifts the two dimmest tones and the red a
step on the screen; `Palette::dark()` is untouched because the oracle pictures from the old
program are compared against it (`sf-icons/tests/old_set.rs`). The light palette's amber, green
and the dim tone are deeper so they hold 3:1 on the paler selected button.

## 2. Text size

| Style | Before | After |
|---|---|---|
| Body and button text (`size::TEXT`) | 12 | 13.5 |
| Ribbon captions, status line, monospace (`size::CAPTION`) | 11 | 12 |
| Group names, small text (`size::GROUP`) | 10 | 11 |
| Heading text style (`TEXT + 4`) | 16 | 17.5 |
| Home screen headings "New" and "Recent" (`TEXT + 2`) | 16 | 15.5 |

13.5 and not 14 for the body text because Noto Sans (section 4) measured the fullest ink at 13.5 at
100 % (section 5). The icons and the boxes keep
the old program's sizes (large icons 26 in a button 68 high, small icons 17 in a row 20 high).

Widths grew: the 3D Model tab was 1386 points wide before. With 12-point captions and the old
14-point padding it was 1438 (Ubuntu-Light), and 1414 with Noto Sans (section 4, 5 % wider than
Ubuntu-Light) and a padding of 9. The roadmap and `ribbon::GROUP_AIR` say the tab must fit a
1400-point window, and `ribbon_fit.rs` pins it, so the padding round the text of a ribbon button is
now 6 points (`ribbon::BUTTON_PAD`, was 14): the tab is 1386.5 points. Most large buttons have
short labels and are 52 points wide whatever the padding, so only the long labels sit closer to the
edge of their box. The ribbon tests are unchanged and green; the "More buttons" menu still comes
only when the tab does not fit.

Heights grew too: Noto Sans has a taller line (19 points for a 14-point text against 16), so every
row of every window is taller by about a fifth. That moved things in tests that look at pixels, and
in a few windows that no longer fit a 900-point-high test window. Changed on purpose, test by test:
the test window is 1000 points high (appearance, looks, assembly, shortcuts, animate, view_dialogs)
or 1200 (print_support_ui, print_support_contour_ui) instead of 900, `appearance.rs` checks its
window against 1000; `walkthrough.rs` brings a drop-down, a field and a check box into view
(`scroll_to_me`) before clicking them, because the panel now scrolls; `catalogue.rs` scrolls the
"Add to the assembly" button into view in the one test that opens a tall entry; `animate.rs` allows
1.5 points instead of 0.5 for the camera's own controls being taller than the parameter's (the
window still must not grow with the number of keys). `ui.rs` `the_sizes_keep_the_old_programs_proportions_to_its_text`
pins 13.5/12/11 (it pinned the old 12/11/10 and the proportion of the large icon to the text).
The home screen kept its old height (row height from `CAPTION`, headings `TEXT + 2`, the gaps
10 %/7 %/10 % of the height instead of 12/8/12) so its small-window fit test passes, and the
quick-access row is given its height (26) before the first item, so the wordmark is centred in it.
The whole of `sf-gui`, `sf-icons` and `sf-guards` is green (677 tests).

## 3. Pixel alignment

epaint 0.36 (`TessellationOptions`) already rounds text positions (`round_text_to_pixels`), straight
line segments and rectangles (`round_rects_to_pixels`) to whole physical pixels, all on by default;
`feathering` only softens the edge of shapes that are not pixel aligned, and does not touch text.
An image is a mesh and is not rounded, so an icon centred in a button of odd size, or at 125 %,
landed on a half pixel and every texel was blended with its neighbour. Now:

- `icons::snap_to_pixels(ppp, rect)` rounds the corner and the size to `round(x * ppp) / ppp` (never
  below one pixel); `Icons::paint` uses it, which covers every icon of the ribbon, the quick bar,
  the tree and the home screen. The texture is drawn for `round(size * ppp)` pixels, so it is
  now covered texel for pixel.
- The wordmark in the quick bar (a large picture scaled down) has its corner on a whole pixel.
- The three rounding options are set on every start in `apply_theme`, and a test turns them off and
  checks they come back.

Test: every picture of the Part and Assembly ribbons at 100, 125 and 150 % has its corner on a
whole pixel (within 0.001 of a pixel), and every square icon also its size.

## 4. The font

Which font the text really used: egui's own Ubuntu-Light (a thin weight), not DejaVu. DejaVu Sans
was only the fallback behind it for the geometric symbols (`main.rs` pushed it last). Noto Sans
Regular 2.015 (SIL OFL 1.1, 0.62 MB, hinted with `ttfautohint`) is now first
(`crates/sf-gui/src/fonts.rs`, compiled in with `include_bytes!`, so tests draw the same letters as
the program; the file and its licence are in `assets/fonts/`, in `THIRD-PARTY-NOTICES.md`, in
`tools/appdir.sh`, and guarded by `sf-guards/tests/licence.rs`). DejaVu Sans stays as the fallback
for the symbols. Inter was not tried: it is not on this machine and nothing is downloaded without
a yes.

egui 0.36 hints glyphs itself (skrifa; `TextOptions::font_hinting` is on by default), so the font's
instructions count; an earlier note in the roadmap that egui does not hint was wrong.
Candidates on the same sample line (see section 5; 12 points, 100 %, dark theme):

| Font | Width of the line | Line height at 14 pt | acuity | full ink | strength |
|---|---|---|---|---|---|
| Ubuntu-Light (before) | 605 | 16 | 0.717 | 0.194 | 0.605 |
| DejaVu Sans | 679 (+12 %) | 16 | 0.718 | 0.285 | 0.637 |
| DejaVu Sans Condensed | 611 | 16 | 0.669 | 0.167 | 0.590 |
| Noto Sans Regular | 635 (+5 %) | 19 | 0.718 | 0.254 | 0.639 |

DejaVu Sans measures fuller still (at 14 points full ink 0.32 against 0.29) and is compact in
height, but is 12 % wider than the thin font (the ribbon would grow by about 80 points) and was not
what the roadmap suggested; Noto Sans is the narrower of the two heavy ones, with the taller line
(the quick bar and the home screen needed the small layout changes above). The condensed DejaVu is
no better than the thin font. Noto Sans: chosen for its width, its licence (OFL, already in
`LICENSES/`) and its measured heavier stem; DejaVu Sans would be the alternative if the full-ink
measure is held to be the thing.

`subpixel_binning` (egui draws each glyph at up to four fractional offsets, which its own
documentation says makes text blurrier) is switched off at whole scales (100 %, 200 %;
`fonts::wants_subpixel_binning`, set in `apply_theme`) and left on at 125 % and 150 %, where the
glyphs cannot all sit on whole pixels. For Noto Sans at 100 % off measures 0.770/0.371 (acuity/full ink)
against 0.718/0.254 on at 12 points, 0.740/0.326 against 0.723/0.291 at 13, 0.697/0.330 against
0.703/0.284 at 13.5, and 0.687/0.218 against 0.704/0.286 at 14: better at the ribbon's 12 and the
body text's 13.5, worse at 14.

## 5. Sharpness, measured on a picture

`tests/crisp_common/mod.rs` is a drawing device on the processor: it fills the triangles egui
makes pixel by pixel (centre sampling with the top-left rule, bilinear texture, premultiplied
blending in gamma space, like egui's own renderer; no dithering), and `tests/ui_sharpness.rs` draws
the ribbon and a block of text with it. No GPU, no window. Measures, with every pixel placed between
the ground and the ink colour (0 to 1):

- **acuity**: the sum of the squares of the steps between neighbouring pixels over the sum of the
  steps. 1.0 is every edge a clean step; 0.5 is every edge spread over two pixels.
- **full ink**: of the pixels that carry ink (over 5 %), the share that are fully ink (over 95 %).
- **strength**: of the same pixels, the average distance to the ink colour.

Ribbon (top 140 points of a 1440-point window with a part open, 100 %):

| | acuity dark | full ink dark | acuity light | full ink light |
|---|---|---|---|---|
| The program before (12/11/10, Ubuntu-Light) | 0.628 | 0.129 | 0.600 | 0.080 |
| After contrast, sizes (14/12/11 at that time) | 0.641 | 0.138 | 0.609 | 0.084 |
| Now (Noto Sans, hinted, binning off at 100 %) | 0.671 | 0.211 | 0.623 | 0.129 |

The test holds the ribbon above 0.65/0.18 (dark) and 0.61/0.10 (light).

A line of body text (13.5 points), the fonts of before against now:

| | acuity | full ink | strength |
|---|---|---|---|
| 100 %, before | 0.729 | 0.243 | 0.621 |
| 100 %, now | 0.697 | 0.330 | 0.634 |
| 125 %, before | 0.731 | 0.277 | 0.657 |
| 125 %, now | 0.684 | 0.344 | 0.678 |

The honest reading: the ink is fuller (full ink +36 % at 100 %, +24 % at 125 %) and the ribbon, which
is where most of the screen's text is, measures steeper edges, but the edges of the body text are
about 0.03 less steep (a heavier stem is less often exactly on a pixel). The test asserts fuller ink
and a stronger pixel, and that the acuity is no more than 0.06 lower. The figures are for the one
sample line; they move by a few hundredths with the text and the size, which is why the floors are
loose.

## 6. The Settings window on small screens

The taller text (and a new key row, *Wireframe*) made the Settings window taller than the screen at
150 % on a 1000 px high window (667 points). `egui` keeps a window inside the rectangle it is given
by moving it, not by shrinking it, and clips it to that rectangle, so what ran out at the bottom
(the *SpaceMouse settings* button under the list of keys) could not be seen or clicked. Now
(`settingsui.rs`): the title bar and the line *Changes are kept for the next time* stay fixed and the
rest scrolls; the window is at most 85 % of the screen high (`settingsui::MAX_SHARE`). The controls are
in sections that open and close, in this order: *How it looks*, *Agent and menus*, *Preview
features*, *3D mouse*, *Keys*. *Keys* (the long list) is closed at first; which sections are open is
kept in the settings file (`settings_sections`). `tests/settings_window.rs` opens the window at 720,
900, 1000 and 1440 px and 100, 125, 150 and 200 %, checks that it lies inside the screen and clicks
every control after scrolling to it, adds made-up rows to 30 keys (the window does not grow past the
cap), and measures that every text of the window fits its room (not clipped, not cut short) at 100
to 150 %. Not tried in a real window.

## 7. Not verified

No real window has been looked at: no real GPU, no display, no 125 % or 150 % scale on a real
screen, and the measuring device is a copy of what egui's renderer does, not the card's output
(no dithering, and the blending may differ in the last digit). Pictures of the ribbon from the
device were looked at before and after and the text is brighter and heavier, as the numbers say.
The roadmap's "try in a real window at 100, 125 and 150 %" is still open. Inter was not tried. The
light theme's `weak` text is deliberately at 4.5:1 and so closer to the normal text than before.
