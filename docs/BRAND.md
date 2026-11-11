# Norse ParaCAD: name and logo

## The name

- **Norse ParaCAD** is the program. Write it like that in text: two words, capital N, P, C, A, D.
  Do not write "Norse Paracad", "NorseParaCAD" (except in file names) or "ParaCAD" alone.
- **Norse Software** is the publisher. The program is made by Tux of Valhalla, who also holds the
  licence (MIT, see `LICENSE`).
- The program is one of the publisher's Norse programs, and its logo follows theirs.

The names live in one place in the code: `crates/sf-core/src/names.rs` (`APP_NAME`, `PUBLISHER`,
`BINARY`, `APP_ID`).

## Technical names

| What | Name |
|---|---|
| Executable | `norseparacad` |
| Application id (Wayland app id, X11 window class, `.desktop` file, icon name) | `no.norsesoftware.norseparacad` |
| AppImage | `NorseParaCAD-<version>-x86_64.AppImage`, the version with a hyphen before the label: `NorseParaCAD-26.11.1-alpha-x86_64.AppImage` |
| Settings folder | `~/.config/norseparacad` (or `$XDG_CONFIG_HOME/norseparacad`; `SF_CONFIG_DIR` overrides it) |
| Environment variables | `NORSE_PARACAD_*`: `NORSE_PARACAD_FFMPEG`, `NORSE_PARACAD_FFPROBE`, `NORSE_PARACAD_TOOL_LIBRARY`, `NORSE_PARACAD_NETGEN_DIR`, `NORSE_PARACAD_ROOT`, `NORSE_PARACAD_OCCT_LOG`, `NORSE_PARACAD_SERIAL_BOOLEANS`, `NORSE_PARACAD_SERIAL_MESH`, and `NORSE_PARACAD_RELEASES_DIR` for the build scripts |
| MCP server name (`serverInfo.name`) | `norseparacad` (the command stays `sf-mcp`) |
| 3MF metadata of the program | namespace `urn:norseparacad:print:2026`, prefix `paracad:` |
| Print writer word (`print.set_options`) | `norse_paracad` |
| `format` identifier in a document's manifest | `NORSEPARACAD` (macro files `NORSEPARACAD-MACRO`, feature templates `NORSEPARACAD-TEMPLATE`; all three in `crates/sf-core/src/names.rs`) |

Fixed on purpose, so that every document opens in every version, older and newer: the file
extension `.sforge`, the `format` identifiers above (a file is read only when it carries exactly
the identifier of its kind), and the names of the Rust crates (`sf-*`).

## Earlier names

The program and its publisher had other names before 1 Nov 2026. Nothing of them is read or kept:
settings live only in `~/.config/norseparacad`, environment variables are read only under
`NORSE_PARACAD_*`, and a document whose manifest carries the `format` identifier used before
10 Nov 2026 is refused (`tools/convert-format-id.py` rewrites such a file's manifest). The earlier names may not be used anywhere in the published tree: the branding
guard (`crates/sf-guards/tests/branding.rs`) checks every published file, the members of the
example documents included, and `crates/sf-guards/tests/publisher.rs` keeps the old publisher's
name out of every published file.

## Logo files

| File | Use |
|---|---|
| `assets/brand/norseparacad-wordmark.svg`, `.png` (1200 x 158) | The wordmark on a light ground |
| `assets/brand/norseparacad-wordmark-dark.svg`, `.png` (1200 x 158) | The wordmark on a dark ground |
| `assets/icon/norseparacad.svg` | The app icon, 512 x 512: the single source of the icon |
| `assets/icon/norseparacad-{16,32,48,64,128,256}.png` | The app icon in the sizes that are shipped (window icon: 256) |

The wordmarks and the icon's PNG sizes are made by `tools/make-brand.py` (see the top of that
file); change the script or the icon's SVG, not the PNG files. The icon's SVG is drawn by hand
(the chosen design of the icon round; the other proposals are not shipped). The program shows the wordmark for the theme (About, the Home page, the quick-access
bar) and uses the 256 px icon as its window icon.

**The wordmark.** "Norse" in Germania One, then "ParaCAD" in Manrope SemiBold (600), the same
logo type as the publisher's other programs: "Norse" in navy (cream on a dark ground), the
program's own word in its colours. Here "Para" is the dark orange and "CAD" the light orange.
The letters are outlined paths, so no font is needed to show them. Both fonts are under the SIL
Open Font License 1.1 (Google Fonts); no font file is in this repository.

**The icon.** In the publisher's icon style (a rounded square in the program's colour with a soft
shadow, a light object on it): an orange gradient square with a white isometric block and its
three dimension arrows (height, width, depth): a measured part, which is what parametric CAD is
about. At 16 px only the block on orange is left; that is enough.

## Colours

| Use | Light ground | Dark ground |
|---|---|---|
| "Norse" | navy `#14213D` | cream `#F2EFE6` |
| "Para" (dark orange) | `#C2570C` | `#D2691E` |
| "CAD" (light orange) | `#D4700F` | `#FFB066` |

Contrast (WCAG 2) against the program's panels (`#F8F8F8` light, `#1B1B1B` dark) and against
white: every colour of the wordmark has at least 3:1 on the ground it is made for (the rule for
large text), which `crates/sf-gui/tests/quickbar_wordmark.rs` checks:

| Colour | on white | on `#F8F8F8` | on `#1B1B1B` |
|---|---|---|---|
| `#14213D` | 16.0 | 15.0 | |
| `#C2570C` | 4.5 | 4.2 | 3.8 |
| `#D4700F` | 3.4 | 3.2 | |
| `#F2EFE6` | | | 15.0 |
| `#D2691E` | | | 4.7 |
| `#FFB066` | | | 9.6 |

The light orange of the light-ground wordmark is darker than the one on a dark ground: a light
orange like `#FFB066` has under 2:1 on white and cannot be read there.

## Usage rules

- Use the wordmark for the ground it is made for; do not recolour it, stretch it, outline it or
  put it on a busy picture.
- Keep free space around it of at least the height of the "N".
- Below about 100 px of width, use the icon instead of the wordmark.
- Do not add other products' names or logos to it. Screenshots in `docs/images` that were taken
  before the rename still show the old wordmark until they are taken again.
