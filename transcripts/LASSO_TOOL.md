# Lasso tool

> **History.** What jas does is now written in [specification/TOOLS.md](../specification/TOOLS.md). Where the two disagree, that page is right.

The Lasso tool selects the elements that a freehand polygon
meets, by their shape and not by their bounding box. Drag to
accumulate the polygon vertices; on release, every element inside
(or crossing) the polygon becomes the selection.

**Shortcut:** Q.

**Cursor:** crosshair.

## Gestures

- **Press** — clears the "lasso" point buffer, pushes the
  press point, captures the Shift modifier state. Enters
  `drawing` mode.
- **Drag** — pushes each intermediate position. The overlay
  draws the growing polygon.
- **Release** —
  - If the buffer has ≥ 3 points, calls
    `doc.select_polygon_from_buffer` with the `additive`
    flag set from the captured Shift state. A selection is not an
    undo step, so nothing is snapshotted. Without Shift the
    elements the polygon meets become the selection. With Shift
    each of them is taken out if it was selected whole and added
    if it was not selected; a path of which only some points were
    selected becomes selected whole (a click with Shift takes such
    a path out instead). The rest of the selection stays.
  - If the buffer has < 3 points (a click or tiny drag): if
    Shift was NOT held, clear the selection (click-in-empty
    semantics); if Shift was held, leave the selection
    unchanged.
- **Escape** — cancels the drag and clears the buffer without
  selecting anything.

## Vertex filtering

The raw drag can produce dense buffers with hundreds of nearby
vertices. The algorithm doesn't filter duplicates — downstream
`select_polygon` hit-testing handles dense polygons fine and
the buffer is cleared on every release, so memory is bounded.
If profiling shows allocation pressure, a minimum-distance
filter (say 1 pt between consecutive samples) is the obvious
optimization.

## Hit-test semantics

`Controller.select_polygon` walks the document's layer children
and, for a Group or a layer in a layer, its direct members, skipping anything locked or
hidden. A member that meets the polygon selects its GROUP (or that layer) whole (LAYER_STRUCTURE.md §16.4); the
member itself is never selected, and one that was selected alone gives way to its group. The polygon is compared where
each element is DRAWN: under a transformed layer or group it is
mapped into the element's parent space first, and an element whose
frame is singular is never selected; a Transformed wrapper that keeps strokes
(`scale_strokes=false`) carries its matrix in its coordinates rather than its
frame, so under a singular matrix it answers along its mapped geometry. What the polygon must meet is the element's shape, by the rule
the marquee goes by (SELECTION_TOOL.md, "What a marquee or a lasso meets").

The polygon need not enclose the element entirely; crossing any
part of its shape is enough. The empty corner of an ellipse's
bounding box is no part of it.

## Overlay

Render type: `buffer_polygon`. Draws the accumulated polygon
(filled outline) with:
`stroke: rgba(0,120,215,0.8); stroke-width: 1;
fill: rgba(0,120,215,0.1);`. The closed polygon reads like the
marquee rectangle Selection draws, just following a freehand
path instead of an axis-aligned box.

## Known gaps

- **Interior-selection variant** — there's no "Lasso interior"
  counterpart that marquee-selects individual control points.
  Partial Selection's rectangle marquee is the closest
  equivalent today.
- **Sub-Lasso inside groups** — the lasso answers with a group,
  or a layer in a layer, and never with what is in it. An
  "Interior Lasso" that does would parallel the
  relationship between Selection and Interior Selection.

## Related tools

- **Selection / Interior Selection** — axis-aligned-rectangle
  alternatives. Easier to aim at dense layouts, worse for
  selecting oddly-shaped subsets.
- **Magic Wand** (see `MAGIC_WAND.md`) — similarity-based
  selection expansion, starting from an already-selected seed.
