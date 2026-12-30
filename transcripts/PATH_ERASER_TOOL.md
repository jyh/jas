# Path Eraser tool

> **History.** What jas does is now written in [specification/TOOLS_DRAWING.md](../specification/TOOLS_DRAWING.md). Where the two disagree, that page is right.

The Path Eraser tool sweeps a rectangular eraser across the
canvas; paths that intersect the rectangle are split or
deleted. Curves are preserved exactly via De Casteljau
splitting — erased paths don't re-flatten.

**Shortcut:** E (currently shared with Rounded Rectangle —
workspace YAML is authoritative for resolving the conflict).

**Cursor:** crosshair.

## Gestures

- **Press** — snapshots the document. Erases at the press
  point with a degenerate (start == end) sweep rectangle.
- **Drag** — each mousemove sweeps from the *previous* cursor
  position to the current one, expanded by `eraser_size` on
  all four sides.
- **Release** — returns to idle. The whole drag is one undo step.
- **Escape**, or choosing another tool, during the drag — cancels
  it: every path is back as it was at the press, and there is
  nothing to undo.

## Algorithm (per-frame)

For each unlocked, visible Path at any Group depth, in document order
(a locked or hidden group or layer is skipped with everything inside
it; a Transformed live element is one element and is not entered,
since its single child slot cannot hold a split):

1. Compute the eraser AABB:
   `[min(last_x, x) − eraser_size,
     min(last_y, y) − eraser_size,
     max(last_x, x) + eraser_size,
     max(last_y, y) + eraser_size]`.
2. Take the path piece by piece: a move begins a piece, and so does
   whatever is drawn right after a close (it gets a move of its own when
   the path is written anew: SMOOTH_TOOL.md, Algorithm). Nothing is drawn
   on the way from one piece to the next, so nothing is erased there.
   A move after which nothing is drawn, at the beginning, between or
   at the end, is not a piece: it is not counted, and it is gone from
   the path once the eraser has cut it. So a path of one line and such
   a move is a path of one piece, and a cut through it makes two
   elements.
3. Flatten each piece to a polyline and map every flat point through
   the path's full frame (every ancestor's transform and the path's
   own): the eraser is asked in document space, where the path is
   drawn. The side that a close draws is a side like any other. A
   path whose frame is singular is left alone.
4. `erase_piece`: every part of the piece that is inside the
   rectangle goes, and nothing else does. One move over two sides cuts
   both; a corner between them that was never under the eraser stays.
   The rectangle's edges are inside it; a line that only touches it in
   a point is not cut. Where to cut is said as how far along a command,
   which a transform does not change; a curve is split there, never
   flattened (`split_cubic_cmd_at` / `split_quad_cmd_at`).
5. What is left of the piece is one open stretch for each gap between
   cuts, in the piece's order. A closed piece is cut as a line that
   comes back to its start: the stretch that goes over the start is one
   stretch, and the last.
6. **Of what it touches, the eraser leaves nothing smaller than
   itself:** a stretch whose document-space box, by its line and not
   its stroke, is no larger than `eraser_size * 2` across and down goes
   with the cut. So a tiny path goes whole, and no specks stay beside a
   cut.
7. A path of ONE piece becomes its stretches, each an element. They
   take the erased path's place in its own parent (a layer or a group),
   at its index and in order, so they are drawn under the same
   transforms; nothing moves to another parent. A path of SEVERAL
   pieces, a square with a hole say, stays one element: a piece that was
   not touched is as it was, its close too, and a touched one is
   replaced by its stretches. With nothing left, the element goes.

When any path is modified, the selection is cleared as a side
effect (matching native behavior — the old selection entries
reference paths that may no longer exist).

## What the fragments inherit

**The Ship of Theseus law (JYH, ratified 2026-07-26):** "the ship
is the same ship even when planks are removed, replaced, the
anchor is heaved — that's what an artist will expect." **Erase
does not remove identity** — it is still the same object.

Stated as a law rather than a field list, so it cannot rot as
fields are added to the Path element:

- **Exactly one surviving fragment** — a closed path cut in one
  place, an open path erased near either end, and every path of
  several pieces, whatever is cut out of it. The fragment is the
  SAME element: everything except `d`
  carries across, including `transform`, the element id, the
  name, fill and stroke, both gradients, the variable-width
  profile, the brush reference and overrides, opacity,
  visibility, blend mode, mask and tool origin.
- **More than one surviving fragment** (a severing erase) —
  appearance, `transform` and `name` carry to every fragment,
  but the element **id does not**, because a live document may
  not hold two elements with the same id (`REFERENCE_GRAPH.md`
  §2.5). Each fragment wears a FRESH id minted inside the
  effect.

  A LINEAR gradient's stops are **remapped onto each fragment's
  own extent** (S-2, ruled 2026-07-26). A gradient carries no
  position — a linear one is an angle plus stops, resolved
  against the element's OWN bbox centre and half-diagonal — so
  a fragment that inherited the parent's stops verbatim re-fit
  the whole ramp to its smaller box: three fragments of a
  red-to-blue hull each ran the full red-to-blue. Parent and
  fragment share the angle, so both project onto the same
  direction, every parent stop has a well-defined absolute
  position along it, and re-expressing that position as a
  fraction of the fragment's span is a plain affine map of
  `location`. Stops outside `[0, 100]` are clipped, with
  interpolated colours inserted at the endpoints so the visible
  ramp is exact. The algorithm is
  `algorithms::gradient_remap::remap_linear_stops` /
  `remapLinearStops`, gated by the `gradient_remap`
  cross-language corpus family.

  **RADIAL is not remapped and re-centres.** Its centre is
  forced to the bbox centre and the model has nowhere to record
  an anchor, so a fragment necessarily re-centres; JYH accepted
  that, and a "gradient anchor" field is banked as a separate
  stone. **FREEFORM** is unaffected: the painter builds no brush
  for it. `midpoint_to_next` is carried through unchanged — the
  painter does not read it today, so a clipped segment's
  midpoint is not corrected.

  Only the SEVERING arm remaps. A single surviving fragment is
  the one-element case, which the Ship of Theseus law owns;
  whether a trimmed-but-whole outline should re-fit its ramp is
  a separate ruling.

The same law governs the other path edits — delete / insert
anchor, the anchor-point conversions, Smooth, and the
Paintbrush edit-gesture splice. Each replaces one element with
one element and so preserves everything but `d`. (Delete-anchor
has one non-edit outcome: on a path with too few anchors left it
removes the element entirely rather than rewriting it.)

The two cases above generalize to the **cardinality law** (JYH,
same ratification): identity survives a one-to-one edit; it does
not survive a change in cardinality. So it also governs the
Blob Brush merge, where the count runs the other way: a sweep
that merges with exactly ONE element rewrites that element and
keeps everything but `d`, while a sweep that merges two or more
mints a fresh element with no id — the same withholding as a
severing erase, for the same reason. See `BLOB_BRUSH_TOOL.md`
§ Multi-element merge step 6, which also records what is still
unruled there.

## eraser_size parameter

`eraser_size` is the half-extent of the eraser rectangle
perpendicular to the cursor path. Default 2 pt. Exposed as a
YAML parameter so a future Path Eraser Options dialog could
wire it to a combo.

## Overlay

The native Path Eraser draws a red outlined circle of radius
`eraser_size` at the cursor. The YAML-driven overlay for this
tool isn't wired yet (no `path_eraser_overlay` render type in
the workspace dispatcher); adding one is a small follow-up
since the circle-at-cursor shape is already well-known.

## Limitations

- **A cut opens a closed path** — the line is cut, not the area
  inside it: a fill still goes straight from one end of what is
  left to the other. To take a bite out of the area, use Boolean
  subtraction (the Boolean panel).
- **Stroke-only paths** — the algorithm flattens the d
  commands, not the rendered stroke. For very thick strokes,
  cursor positions near the stroke's outer edge but inside
  the stroked extent don't trigger erasure.
- **Paths inside a Transformed live element are not reached.** The
  element holds exactly one child, so a path split into two could not
  be put back in its place.
- **No eraser-shape variants** — the sweep is always an
  axis-aligned rectangle. Circular erasers, pressure-varying
  shapes, etc., are out of scope today.

## Related tools

- **Boolean panel** subtract-from and intersect-with operators
  are the "clean" way to remove a region from a path.
- **Smooth tool** addresses the opposite problem — too many
  anchors from a jittery pencil drag, rather than too many
  anchors from an erase-through.
