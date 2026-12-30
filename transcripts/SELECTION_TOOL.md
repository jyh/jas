# Selection tools

> **History.** What jas does is now written in [specification/TOOLS.md](../specification/TOOLS.md) and [specification/SELECTION.md](../specification/SELECTION.md). Where they disagree with this page, they are right.

Three related tools manage which elements and parts of elements
are selected. They share a cursor, a visual vocabulary (marquee,
selection bounds, control points), and a set of mouse gestures;
what differs is how hit-testing descends into the document and
what granularity of selection a marquee produces.

| Tool                | Shortcut | Hit-test                    | Marquee granularity       |
|---------------------|----------|-----------------------------|---------------------------|
| Selection           | V        | Top-level layer children, painted geometry | Whole elements |
| Interior Selection  | —        | Recurses into groups, painted geometry     | Whole elements |
| Partial Selection   | A        | Handles + control points    | Control points            |

## Hit test: painted geometry

A click hits what is painted, not a bounding box. This is the rule
for `hit_test` (Selection, Gradient, and the target of an Eyedropper's
Alt+click) and `hit_test_deep` (Interior Selection, Magic Wand, and the
source of an Eyedropper's click). In the owner's words: *"the hit is on painted
geometry, not bounding box. In normal mode, this includes fills, but
for example, clicking in the middle of an unfilled rectangle will not
select it. In outline display mode, there are no displayed fills, only
strokes and anchor points can be selected."*

The point is in document coordinates. Elements are tried topmost
first: layers in reverse order, and the children of each layer or
group in reverse order. An element that is locked, or whose effective
visibility (the minimum of its own and its ancestors') is invisible,
is never hit, and neither is anything inside it.

- **Transforms.** Each element's own transform, and every ancestor's,
  places its geometry. Fill and text-box tests map the point back
  through them into the element's own coordinates; outline and stroke
  hit-testing keep `HIT_TOLERANCE` at 3 pixels of the screen, whatever
  the scale and the zoom, while a stroke's own half-width stays in the shape's own
  coordinates (transformed with the shape).
- **Group, Layer.** Hit when any child is hit. The group's empty
  interior is not painted, so a click there passes through to what
  lies below.
- **Fill (preview mode only).** An element with a fill or a fill
  gradient is hit when the point is inside its filled area: a rect,
  circle, ellipse or polygon by its interior; a path or polyline as if
  each subpath were closed, using the path's fill rule (nonzero by
  default; even-odd leaves holes). A line has no fill.
- **Stroke (preview mode).** An element with a stroke is hit when the point is within `HIT_TOLERANCE` of the
  painted band: within `width / 2` of the outline for a centred
  stroke, within `width` for an inside or outside stroke.
- **Outline mode.** No fills and no stroke widths are displayed, so
  only the outline itself is hit: within `HIT_TOLERANCE` of it, paint
  or no paint. Anchor points lie on the outline, so they are covered.
- **Text, text on a path.** Hit by their bounding box in both modes;
  text renders as preview even in outline mode.
- **Compound shape.** Its evaluated rings stand in for its outline,
  with the compound's own fill and stroke, even-odd.
- **Live copy (reference).** Hit where what it draws is hit: its original,
  standing where the copy stands (SYMBOLS.md §3).
- **Recorded and generated elements.** Their evaluated rings stand in for
  the outline, as a compound shape's do.
- **Transformed wrapper.** When Scale Strokes is on, the point is mapped
  back through the wrapper's matrix and tested against its child; when
  Scale Strokes is off, hit-testing asks what is drawn — the child's
  geometry mapped through the matrix with its stroke width kept.

`HIT_TOLERANCE` is 3 pixels of the screen, so at 400 % it is three
quarters of a point. Curves are flattened with the
path flattener's 20 steps per segment; ellipses and circles are tested
analytically for the fill and as a 64-sided polygon for the outline.

**Known limits** (deliberate, so a reader does not fill them in): the
rounded corners of a rect are tested as square corners; dashes, caps,
joins, arrowheads and variable-width profiles do not change the
stroke band.

## What a marquee or a lasso meets

A region goes by the shape, as a click does, and not by the bounding
box; but it does not ask for the painted band of a stroke. An element
is met when any part of what is named here is in the region:

- **Line, and any shape without a fill:** its outline. A region inside
  an unfilled rectangle, ellipse, polygon or path meets nothing.
- **Filled rectangle, circle, ellipse:** its filled area.
- **Filled polygon, polyline, path and compound shape:** its outline;
  and, so that a small region inside the fill is seen, also a region with
  a corner inside the shape's bounding box, in its empty corners too.
- **Text, text on a path:** the bounding box.
- **Live copy (reference):** what it draws, by these rules.

A stroke's width does not count: a region that touches only the outer
half of a wide stroke misses the shape, where a click there hits it.

## Selection tool

The default tool for working with whole shapes. Click an element
to select it, drag an empty-space rectangle to marquee-select,
drag a selected element to translate it, Alt+drag to copy and
translate.

**Interactions:**

- **Click on element** — replaces the selection with just that
  element, on the release when it was one of several selected (a
  drag from it moves them all). Shift+click toggles the element in and out of the
  current selection.
- **Click on empty space** — clears the selection (unless Shift
  is held).
- **Drag from empty space** — rubber-band marquee that selects
  any element whose shape meets the rectangle on release (see
  "What a marquee or a lasso meets"). The test is made where the element is DRAWN: for an
  element under a transformed layer or group, the rectangle is
  mapped into the element's parent space and tested there (with
  the element's own transform applied as usual). A group, or a
  layer in a layer, is selected whole when any unlocked, visible
  member meets the band; a hidden member does not answer for its
  group. With Shift, an element the band meets is taken out if it
  was selected whole and added if it was not selected; a path of
  which only some points were selected becomes selected whole (a
  click with Shift takes such a path out instead). The rest of the
  selection stays. An element whose frame is singular is never
  selected; a Transformed wrapper that keeps strokes (`scale_strokes=false`)
  carries its matrix in its coordinates rather than its frame, so under a
  singular matrix it answers along its mapped geometry.
- **Drag on selected element** — translates the selection. The
  document is snapshotted once, at the first move, so the whole
  drag is a single undoable step, and the next drag is another.
- **Alt+drag on selected element** — duplicates the selection
  and translates the duplicates. The originals stay put; the
  new copies become the selection so subsequent Alt+drag gestures
  would duplicate the copies.
- **Escape** — cancels an in-progress marquee or drag, and so
  does choosing another tool. The shapes are back, the selection is
  what it was before the press, and there is nothing to undo.

**State:** `idle` · `marquee` · `drag_move`. The Alt-at-press
modifier is captured when the drag starts and frozen for the rest
of the gesture, so releasing Alt mid-drag doesn't flip copy ↔ move.

**Overlay:** a dashed blue rectangle (`stroke: #4a90d9`, 4/4
dash, 8% fill) during marquee mode.

## Interior Selection tool

Same gesture set as Selection, but hit-testing *recurses into
groups* so a click lands on the leaf element under the cursor
even if it's inside a Group. A marquee release runs
`partial_select_rect` — the same rectangle that Selection
treats as "whole-element" selects individual control points
here, matching the behavior of the native Interior Selection
tool in the incumbent.

Useful for editing one object inside a nested group without
having to ungroup first.

**Escape**, or choosing another tool, cancels as with the Selection
tool: the shapes and the selection are what they were before the press.

## Partial Selection tool (Direct Selection)

Hits Bezier handles and individual control points rather than
whole elements. This is the tool for fine-tuning a shape after
it's been drawn.

**Hit-test priority on mousedown:**

1. **Bezier handle on a selected Path** — latches the handle for
   dragging. Moves that handle and reflects the opposite handle
   through the anchor (smooth-symmetric mirror), keeping the
   opposite handle's own length so the anchor stays a smooth point.
2. **Control point on any unlocked element** — makes the CP the
   selection. Plain click replaces, Shift+click toggles.
3. **Empty space** — starts a marquee that selects whatever CPs
   fall inside on release. An empty-ish marquee (< 1px square)
   without Shift clears the selection.

**Where things are drawn.** The probe and the marquee both compare
in document space, where an element is drawn. A control point is
compared through the element's full frame: every ancestor's
transform and its own. The marquee's body test, for an element
whose CPs all miss, maps the marquee rect into the element's parent
space and tests the element there, so an element inside a scaled or
rotated group is selected under the marquee the user drags, and
nowhere else. A Transformed live element is one element unless it
is the innermost isolation entry; then the probe and the marquee
reach its child, under the frame the element gives its child. An
element whose frame is singular is never selected by the marquee; a
Transformed wrapper that keeps strokes (`scale_strokes=false`) carries its
matrix in its coordinates rather than its frame, so under a singular matrix
it answers along its mapped geometry.

**Drag behavior:**

- Past the `DRAG_THRESHOLD` (4 px) from press, the press becomes
  a move. The document is snapshotted once and subsequent
  movements translate just the selected control points.
- Alt+drag mirrors Selection's Alt+drag: copies the selection on
  the first move, translates the copies on every subsequent
  move.
- Dragging a latched handle reflects the OPPOSITE handle through
  the anchor (smooth-symmetric mirror — `move_path_handle`): the
  opposite handle stays collinear through the anchor and keeps its
  own length, so the anchor remains a smooth point. Threshold for
  a handle drag is 0.5 px (tighter than the CP-move threshold).
  Both thresholds, and the 8 px within which a handle or a control
  point is hit, are pixels of the screen, at every zoom.
- Either drag is one undo step. Escape, or choosing another tool,
  puts the points or the handle back, and the selection is what it
  was before the press.

**Overlay:** always on while the tool is active. Shows anchor
squares and in/out handle bars on every selected Path, plus the
dashed marquee rect when actively rubber-banding.

## Relationship to the Anchor Point tools

The Anchor Point tool (see `ANCHOR_POINT_TOOLS.md`) *converts*
between smooth and corner anchors and adjusts individual handles
independently. Partial Selection *moves* existing anchors and
handles along their current vector. The two tools are
complementary.
