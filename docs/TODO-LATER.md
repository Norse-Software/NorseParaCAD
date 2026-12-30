# Later (not yet scheduled)

Things we agreed to keep in mind. Not blocking the alpha unless a line says so.

## User manual (low priority, Tux 2026-11-21)

- Three layers: "Getting started" (2-3 pages: sketch, extrude, hole and fillet, a drawing, export),
  a reference (one page per area, text taken from the existing button tips so the app and the
  manual say the same), and a Help > Manual entry in the app (also on the Home page).
- English first, Markdown in `docs/manual/`, HTML or PDF later. Pictures come from the real-window
  runs. Must look right in Frost, Navy and Rose.

## From P2 (not done)

- Cosmetic threads in slanted or isometric views; patterned or mirrored holes keep their thread;
  callout text on drawings; tolerance classes; NPT taper.
- Loft end tangent to a face of the body; moving the title block; symbols placed clear of
  dimension lines.
- Error UX: `profile.substituted`, `rebuild.fixed`, 3D problem highlight, ignored warnings kept
  in the file, `broke_later` for undo/redo and parameter changes.
- P2 performance: rebuild cost and per-feature cache.

## From the Sculpt real-window run 12 (2026-11-25, not done)

- Heat map is all blue ("Stretch: 1.0 (none)", "most 1.00x") after heavy Grab, Inflate and Pinch
  strokes. Check whether the stretch it shows counts only frame or anchor stretch and not the
  layer offsets; if so, say that in the legend or count the offsets too.
- Window placement on the Sculpt tab: Resize frame and Sculpt layers open on top of each other and
  both cover the navigation cube (Classic); in Floating, Health & Export opens over the document
  tab strip. Give the tool windows a stacking rule that keeps them clear of each other and of the
  cube and the tabs.
- Also seen, not defects: a thin dark line along a very sharp fold of a coarse skin (resolution
  12) is the crease pass shading, not a crack; options if wanted are a lower crease angle,
  collapsing sliver triangles, or a `sculpt.health` note for folds over 150 degrees.
