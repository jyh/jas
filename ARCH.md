# Jas Architecture

Jas is a vector illustration application with **five** parallel implementations
sharing the same observable semantics (same element tree, state transitions, and
algorithm results — not the same pixels):

| Implementation | UI Framework | Directory      | Shape | Status (POLICY.md §1) |
|----------------|-------------|----------------|-------|-----------------------|
| Rust           | Dioxus/WASM | `jas_dioxus/`  | native MVC | **active** |
| Swift          | AppKit      | `JasSwift/`    | native MVC | **active** |
| Python         | Qt/PySide6  | `jas/`         | native MVC | frozen at `five-port-parity` |
| OCaml          | GTK/lablgtk | `jas_ocaml/`   | native MVC | frozen at `five-port-parity` |
| Flask          | server-side | `jas_flask/`   | generic YAML reference renderer | non-gating |

The **four native apps** follow the MVC pattern below, built around an
**immutable document model**; all four shared these semantics in full at the
`five-port-parity` tag (2026-07-22), from which point new behavior lands in
the active ports (Rust, Swift) and the frozen ports interpret the bundle as
of the tag. `jas_flask` is the generic reference renderer: it interprets
`workspace/*.yaml` server-side and does **not** carry the native tree-path
MVC document model — it exists to pin the generic spec behavior the native
apps must match. Behavior is authored once in `workspace/*.yaml` and
interpreted by the apps; native code is discouraged. The Python
`workspace_interpreter/` remains the live executable reference for the
spec's semantics.

---

## MVC Overview

```
  ┌──────────┐     events      ┌──────────┐
  │  Canvas   │ ──────────────> │   Tool   │
  │  (View)   │ <────────────── │          │
  └──────────┘   draw_overlay   └────┬─────┘
       │                             │
       │ renders                     │ mutations via
       │                             │ ToolContext
       v                             v
  ┌──────────┐               ┌──────────────┐
  │  Model   │ <──────────── │  Controller  │
  │          │  set_document  │              │
  └────┬─────┘               └──────────────┘
       │
       │ notifies listeners
       v
    [Views, Menus, Title bar, ...]
```

**Model** holds the current Document and undo/redo stacks.
**Controller** produces new Documents from user actions.
**Canvas** renders the document and dispatches mouse/key events to the active Tool.
**Tools** implement interaction state machines (press/move/release) and call Controller methods through a ToolContext facade.

---

## Document

A Document is an immutable value consisting of an ordered list of Layers, an
active layer index, a selection state, and an off-canvas store of reusable
master elements (Symbols).

```
Document
  layers:          [Layer, ...]     # ordered back-to-front
  selected_layer:  int              # index of active layer for new elements
  selection:       Selection        # set of ElementSelection entries
  symbols:         [Element, ...]   # off-canvas master store, keyed by common.id
                                    #   (SYMBOLS.md); resolvable but never painted
                                    #   in document order. Iterated sorted-by-id.
```

(Other document-level fields exist — artboards, print preferences, document
setup — described in their own docs.)

### Element paths and identity

Elements have **two** complementary handles:

- **Position** — the **ElementPath**, a tuple of integer indices tracing the
  route through the tree. This is the UI address ("where"):

  ```
  (0,)      -> layers[0]                     (a Layer)
  (0, 2)    -> layers[0].children[2]         (an element)
  (0, 2, 1) -> layers[0].children[2].children[1]  (inside a Group)
  ```

  Paths enable cheap structural operations and remain the primary addressing
  scheme for tools, selection, and rendering.

- **Identity** — an **additive `common.id`** (`Option<String>`) present on every
  element ("which"). It is `None` until something needs a stable handle (a
  reference target, a symbol master), so existing documents stay valid and
  byte-identical. Identity round-trips via the SVG `id` attribute; duplication
  clears ids; undo/redo preserve them. Identity is what makes liveness work
  across the tree (a `Reference` names its target by id, not by path) — see
  **Live elements** below and `REFERENCE_GRAPH.md`.

### Selection

A **Selection** is a set of **ElementSelection** entries, each pairing a path
with a set of selected control point indices. Equality and hashing are by path
only, so the collection behaves as a path-keyed map.

```
ElementSelection
  path:            ElementPath
  control_points:  set of int    # which CPs are selected (empty = whole element)
```

Language-specific representations:

| Language | Selection type | ElementSelection equality |
|----------|---------------|--------------------------|
| Python   | `frozenset[ElementSelection]` | path-only `__eq__`/`__hash__` |
| OCaml    | `PathMap` (map keyed by path) | structural |
| Rust     | `Vec<ElementSelection>` (ordered) | path-only `PartialEq`/`Hash` |
| Swift    | `Set<ElementSelection>` | path-only `Hashable` |

### Immutable operations

Documents are never mutated in place. Every change produces a new Document:

- `get_element(path)` -- traverse the tree to find an element
- `replace_element(path, elem)` -- return a new Document with one element swapped
- `insert_element_after(path, elem)` -- return a new Document with an insertion
- `delete_element(path)` -- return a new Document with one element removed
- `delete_selection()` -- remove all selected elements

These delegate to recursive helpers that rebuild only the affected spine of the
tree (structural sharing for unchanged subtrees).

---

## Elements

Elements are immutable value types forming a closed union:

```
Line        x1, y1, x2, y2
Rect        x, y, width, height, rx, ry
Circle      cx, cy, r
Ellipse     cx, cy, rx, ry
Polyline    points: [(x, y), ...]
Polygon     points: [(x, y), ...]
Path        d: [PathCommand, ...]
Text        x, y, content, font_family, font_size, ...
TextPath    d: [PathCommand, ...], content, start_offset, font_family, ...
Group       children: [Element, ...]
Layer       name, children: [Element, ...]    (extends Group)
Live        LiveVariant — a source-evaluated element (see below)
```

### Live elements

A **Live** element stores a *source description* and evaluates it to geometry on
demand, rather than holding baked geometry — the discipline that makes liveness
and equivalence possible. `LiveVariant` is a closed enum with two arms today:

```
CompoundShape   operation, operands: [Element, ...]   # boolean/pathfinder result
Reference       target: ElementRef(id), instance_transform?, paint overrides
```

- **CompoundShape** owns its inputs (containment-based liveness) and evaluates
  them through the boolean algorithm; `release`/`expand` are its inverse verbs.
- **Reference** names its target by stable `common.id` (reference-based,
  many-to-many liveness) and resolves it through an `ElementResolver` seam at
  eval time; a dangling target or a cycle breaks to empty (never a panic). A
  Symbol instance *is* a `Reference` to an off-canvas master.

Evaluation, the dependency graph (`deps`/`rdeps`/`dangling`/`cycles`/
`topo_order`), the persistent id→element index, and the recompute cache are
documented in `REFERENCE_GRAPH.md` and `SYMBOLS.md`. Per-app strategy may
diverge (e.g. the index/cache implementation); equivalence is pinned on
`resolve()` *results*, not the cache internals.

### Common properties

Every element carries:

- **opacity** (0.0--1.0)
- **transform** (optional 2D affine matrix `[a b c d e f]`)
- **locked** (if true, element cannot be selected or edited)

### Presentation attributes

- **Fill**: color
- **Stroke**: color, width, linecap, linejoin
- **Color**: RGBA with components in [0.0, 1.0]
- **Transform**: 2D affine matrix with constructors `translate`, `scale`, `rotate`

### Path commands

Path elements use an SVG-compatible command sequence:

```
MoveTo(x, y)                                    M
LineTo(x, y)                                    L
CurveTo(x1, y1, x2, y2, x, y)                  C  (cubic Bezier)
SmoothCurveTo(x2, y2, x, y)                     S
QuadTo(x1, y1, x, y)                            Q  (quadratic Bezier)
SmoothQuadTo(x, y)                              T
ArcTo(rx, ry, rotation, large_arc, sweep, x, y) A
ClosePath                                        Z
```

### Control points

Each element type exposes a fixed number of **control points** -- the
draggable handles that define its geometry. Functions:

- `control_point_count(elem)` -- how many CPs the element has
- `control_points(elem)` -- list of (x, y) positions
- `move_control_points(elem, cp_indices, dx, dy)` -- return new element with CPs moved

For Path elements, additional handle manipulation:

- `move_path_handle(path, anchor_idx, handle_type, dx, dy)` -- move a Bezier in/out handle

### Bounds

Every element computes its axis-aligned bounding box via `bounds()`,
returning `(x, y, width, height)`. Bezier curves use derivative root-finding
(`cubic_extrema`, `quadratic_extremum`) for tight bounds. Stroke width
inflates the bounding box by half the stroke width on all sides.

---

## Model

The Model holds the current Document and provides undo/redo through an
immutable-snapshot mechanism.

```
Model
  document:        Document         # current state
  saved_document:  Document         # last-saved state (for is_modified)
  filename:        string
  undo_stack:      [Document, ...]  # max 100 entries
  redo_stack:      [Document, ...]
```

### Undo/redo protocol

1. Before a mutation, call `model.snapshot()` -- pushes the current document
   onto the undo stack and clears the redo stack.
2. The Controller produces a new Document and calls `model.set_document(new_doc)`.
3. `model.undo()` pops from the undo stack, pushes current to redo, restores.
4. `model.redo()` pops from the redo stack, pushes current to undo, restores.

### Observation

Views register callbacks with `on_document_changed(callback)` and
`on_filename_changed(callback)`. Every call to `set_document` or
`undo`/`redo` fires the document-changed listeners, triggering a canvas
repaint and UI update.

Rust uses a generation counter instead of reference equality for `is_modified`.

---

## Controller

The Controller is the command dispatcher. It receives high-level operations
(select, move, add element, group, etc.), snapshots the model, computes a new
Document, and updates the model.

### Selection operations

Three selection modes correspond to the three selection tools:

| Operation | Tool | Behavior |
|-----------|------|----------|
| `select_rect` | Selection | Select elements whose shape meets the rect (transcripts/SELECTION_TOOL.md). Groups selected as a whole. |
| `interior_select_rect` | Interior Selection | Traverse into groups; select individual elements with all CPs. |
| `partial_select_rect` | Partial Selection | Select only the control points that fall within rect. |

All three accept an `extend` flag (Shift key) that toggles selection at the
control-point level using symmetric difference.

### Element mutations

- `add_element(elem)` -- append to active layer
- `move_selection(dx, dy)` -- translate all selected control points
- `copy_selection(dx, dy)` -- duplicate selected elements with offset
- `lock_selection()` / `unlock_all()`
- `group_selection()` / `ungroup_selection()`
- `move_path_handle(path, anchor_idx, handle_type, dx, dy)`

### Clipboard

- `copy()` / `cut()` / `paste()` -- internal clipboard of element lists
- Paste applies a `PASTE_OFFSET` translation to distinguish from original

---

## Canvas and Rendering

The Canvas is the view component. It:

1. **Renders** all layers and elements using the platform's 2D graphics API
   (QPainter, Cairo, CanvasRenderingContext2d, CGContext).
2. **Draws selection overlays** -- bounding boxes, control point handles
   (circles at `HANDLE_DRAW_SIZE = 10` px), Bezier handle lines.
3. **Dispatches mouse and key events** to the active Tool via the ToolContext.
4. **Provides hit-testing callbacks** to tools for querying what's under the cursor.

---

## Tools

Tools implement the `CanvasTool` interface -- a state machine driven by
mouse and keyboard events:

```
CanvasTool
  on_press(ctx, x, y, shift, alt)
  on_move(ctx, x, y, shift, dragging)
  on_release(ctx, x, y, shift, alt)
  on_double_click(ctx, x, y)
  on_key(ctx, key) -> bool
  draw_overlay(ctx, painter)
  activate(ctx)
  deactivate(ctx)

  # Optional in-place text editing surface (default: no-op).
  captures_keyboard() -> bool       # tool wants exclusive key input
  is_editing() -> bool              # tool owns an active editing session
  cursor_css_override() -> str?     # override the default tool cursor
  paste_text(ctx, text) -> bool     # paste plain text into a session
  on_key_event(ctx, key, mods) -> bool   # JS-style key events
```

The optional text editing methods are implemented by the Type and
Type-on-Path tools. While `captures_keyboard()` is true the canvas
routes *all* key events through `on_key_event` first (so Cmd+Z, etc.
go to the per-session undo stack instead of the document undo stack).
A blink timer drives caret animation while `is_editing()` is true.

### ToolContext

Tools do not access the Model or Controller directly. Instead, the canvas
constructs a **ToolContext** facade that bundles:

- `model` / `controller` -- references for reading state and issuing commands
- `hit_test_selection(x, y)` -- is the point over a selected element?
- `hit_test_handle(x, y)` -- is the point over a Bezier handle?
- `hit_test_text(x, y)` -- is the point over a text element?
- `hit_test_path_curve(x, y)` -- is the point over a path curve?
- `request_update()` -- schedule a canvas repaint

This decouples tools from the UI framework.

### Tool constants

```
HIT_RADIUS          = 8.0 px    click detection radius for control points
HANDLE_DRAW_SIZE    = 10.0 px   diameter of drawn control point handles
DRAG_THRESHOLD      = 4.0 px    movement before a click becomes a drag
PASTE_OFFSET        = 24.0 pt   translation applied when pasting
LONG_PRESS_MS       = 500 ms    long-press detection threshold
POLYGON_SIDES       = 5         default sides for polygon tool
```

### Tool inventory

| Tool | Description |
|------|-------------|
| **Selection** | Marquee select (bounds intersection), drag-to-move, Alt+drag to copy. Groups selected as a unit. |
| **Interior Selection** | Like Selection but traverses into groups to select individual children. |
| **Partial Selection** | Select individual control points within a marquee. Drag Bezier handles directly. |
| **Pen** | Click to place anchor points, drag to create Bezier handles. Builds a Path element. Double-click or Escape to finish. |
| **Pencil** | Freehand drawing: samples mouse points during drag, fits Bezier curves to the stroke. |
| **Path Eraser** | Drag through paths to split them, preserving curve shape on either side. |
| **Smooth** | Drag along a path to smooth its anchor points. |
| **Add Anchor Point** | Click on a path to add a smooth anchor point that preserves the curve shape. |
| **Delete Anchor Point** | Click an anchor point to remove it. |
| **Anchor Point** | Convert smooth/corner/cusp anchor types by clicking or dragging on points and handles. |
| **Type** | Click on empty canvas to start a new text element; click on existing text to enter an in-place editing session. Drag to create an area-text box. |
| **Type on a Path** | Drag a curve to create a TextPath; click on an existing Path to convert it. Editing happens in place along the path. |
| **Line** | Press-drag-release to create a Line element. |
| **Rect** | Press-drag-release to create a Rect element. Coordinates normalized for any drag direction. |
| **Ellipse** | Press-drag-release to create an Ellipse element (overlay preview, commit on mouse-up). |
| **Polygon** | Press-drag-release to create a regular polygon. First edge defined by drag vector. |
| **Paintbrush / Blob Brush** | Freehand brush strokes; commit through the shared point-buffer → curve-fit pipeline. |
| **Magic Wand** | Select elements by similarity. |
| **Eyedropper** | Sample and apply appearance from one element to another. |
| **Transform (Scale / Rotate / Shear / Reflect)** | Direct-manipulation transform tools with overlay preview, on_change, and apply-to-strokes/corners. |
| **Zoom / Hand** | View navigation (zoom to point/marquee; pan). |

Additional non-tool interaction surfaces (Boolean, Brushes, Gradient, Align,
Color, Swatches, Layers, …) are **panels** defined in `workspace/*.yaml`, not
`CanvasTool` state machines.

Drawing tools share a common base that handles the press/move/release state
machine and overlay drawing. Selection tools share a base with states `Idle`,
`Marquee`, and `Moving`.

**Tool runtime (YAML-driven).** The interaction logic for most tools is now
authored once in `workspace/*.yaml` and interpreted by a thin per-app tool
runtime, rather than re-implemented natively in each app — the migration is
complete across all four native apps (see `RUST_TOOL_RUNTIME.md` /
`SWIFT_TOOL_RUNTIME.md` / `OCAML_TOOL_RUNTIME.md` / `PYTHON_TOOL_RUNTIME.md`).
Only **Type** and **Type on a Path** remain permanently native (per
`NATIVE_BOUNDARY.md` §6), because in-place text editing needs the platform text
stack. The `CanvasTool` interface above is the native seam the YAML runtime and
the two permanent-native tools both implement.

---

## Hit Testing

The `geometry/hit_test` module provides pure functions for geometric queries
used by selection tools and the canvas hit-test callbacks:

- `point_in_rect` -- point containment
- `segments_intersect` -- 2D line segment intersection via cross products
- `segment_intersects_rect` -- segment vs. rectangle edges
- `rects_intersect` -- axis-aligned rectangle overlap
- `circle_intersects_rect` / `ellipse_intersects_rect` -- shape vs. rectangle
- `segments_of_element` -- flatten an element to its visible line segments
- `element_intersects_rect` -- does an element's visible geometry overlap a rectangle?
- `all_cps` -- return the full set of control point indices for an element

Filled shapes use bounding-box intersection. Stroked shapes check whether
individual drawn segments cross the selection rectangle. Paths and polylines
are flattened to line segments before testing.

---

## SVG Import/Export

The `geometry/svg` module handles reading and writing SVG files:

- **Export**: walks the document tree, emitting SVG XML. Colors, strokes, fills,
  transforms, and path data are converted to SVG attribute format.
- **Import**: parses SVG XML, reconstructing the element tree. Path `d`
  attributes are parsed into PathCommand sequences. Numeric values are
  validated with safe parsing (non-finite values replaced with 0.0).
  Before any element is read, one pass settles what another program says in
  a way this app does not (`svg/foreign.rs`, `SvgForeign.swift`): a link, a
  `<switch>` and an inner `<svg>` become groups, a `<use>` whose target would
  look different there becomes the shapes it draws (SYMBOLS.md §5), units and
  percentages become numbers, inherited paint and fonts are written on the shape
  or text that takes them, and a text's letters become a flat list of tspans.
  Lines placed evenly under one another are one text with line ends in it
  (TSPAN.md); letters in places no one text has become a group of texts. A file this app
  wrote passes through it unchanged. Clip paths and masks are read and
  become the mask of the element (transcripts/OPACITY.md, *Clips and masks
  of another program's file*). A style rule may select by an attribute, a
  sibling or a place among the children; one that selects by a state
  (`:hover`) applies to nothing. Images, filters, patterns and markers are not
  read; the notice on opening names what is lost
  (`workspace/dialogs/open_unread_notice.yaml`; when it names which part:
  OPEN_NOTICE.md). What every attribute of our
  own means, what it means that one is missing, and a whole saved file as an
  example are in SVG_FILE.md.
- **Unit conversion**: `PT_TO_PX = 96/72` (CSS pixels per point at 96 DPI).

### The laws of opening a file

These hold for every file, whoever wrote it, unless one says otherwise.

- **An opened layer that the file does not name has no name.** Its name is
  null. Opening makes none up: not "Layer 1", not "Layer", not the `id`.
  The same holds for a group, a shape and a text. "Layer 1" is the name of
  the one layer of a NEW drawing (`workspace/panels/layers.yaml`) and of
  layers that a person adds. One exception: an opened drawing with nothing
  in it has one layer, and that is named "Layer".
- **Loose shapes make a layer.** On opening, each group at the top of the
  page becomes a layer, and each run of neighbouring shapes there that
  stand in no group becomes one unnamed layer at its own place in the
  order; a loose shape never joins the layer before or after it. What
  opening makes a group of counts as one: a link, a `<switch>`, an inner
  `<svg>`, a text whose letters become several texts, an opened `<use>`
  that stays a group. A live copy and a masked shape are loose shapes.
  `<defs>`, a `<title>`, a comment or an element that is not read does not
  end the run; an empty or a hidden group does.
- **The name of an element.** On opening an SVG file the name of an
  element is its `inkscape:label`, else the text of its first `<title>`
  child as it stands, spaces and line ends included, and none of it is
  among the words of a text. A title that is empty or holds blanks alone
  gives no name, and where there is an `inkscape:label`, even an empty
  one, the title is not asked. This holds for shapes, texts, groups and
  layers, and for the shapes of a clip. The `<title>` of a `<use>` that is
  opened is not kept.
- **A text without a font is sans-serif.** A `<text>`, on a path too, that
  is given no `font-family` in the file, by itself or by anything round
  it, opens with the family `sans-serif`; so does one whose family is
  `initial` or cannot be read. This holds for files of this app and of
  other programs. A range that names no family keeps none of its own.
- **The corner of the `viewBox` moves nothing.** The first two numbers of
  the root's `viewBox` move nothing on opening: a shape keeps the
  coordinates that the file gives it, times the scale, whichever program
  wrote the file, and so does an artboard read from an `inkscape:page`.
  The `viewBox` gives only the scale: the root's `width` over the width of
  the `viewBox`, or its `height` over the height; the smaller of the two
  where both are said, whatever `preserveAspectRatio` says; 1 where
  neither is said as a length (a percentage is none); and always times
  0.75, since a pixel is 0.75 pt. The corner of an inner `<svg>` is
  different: it is taken off, as SVG says.
- **An inner `<svg>` wears its edge.** An inner `<svg>` that opens as a
  group, or as a layer at the top of the page, always wears a mask that is
  its edge, also when nothing crosses the edge: a white rectangle without
  a line, in the inner coordinates, as large as the room the drawing has.
  With a `viewBox` that is fitted whole it is wider or higher than the
  `viewBox` by what is left over; with `slice` it is smaller than the
  `viewBox`, the part that is seen; with `none` it is the `viewBox`. If
  the room has no width or no height (`width="0"`), the mask is an empty
  group. Only `overflow` `visible` or `auto` (also as `overflow-x`, in a
  style, or by `inherit`) leaves the mask out; a word that is not known
  does not. An inner `<svg>` that is kept as a master has it too. If the
  inner `<svg>` also has a `clip-path`, the white rectangle wears that
  clip as a mask of its own, so both cut; where `overflow` leaves the
  rectangle out, only the clip is there. For an opened `<symbol>` see
  SYMBOLS.md §5.
- **Clips and masks in parts of a box.** In a `<clipPath>` with
  `clipPathUnits="objectBoundingBox"`, and in a `<mask>` with
  `maskContentUnits="objectBoundingBox"`, the numbers of the shapes stay
  parts of the box: plain numbers stay as the file says them and are not
  made points, and neither is a stroke width or a letter size there. A
  length with a unit is its number of pixels (`1in` is 96), a percentage
  is of the page in pixels (`50%` of a page 200 wide is 100). The artwork
  of the mask is a group round these shapes, also round a single one,
  whose transform is the box of what is clipped or masked, in points: `{a:
  width, b: 0, c: 0, d: height, e: x, f: y}`; a `transform` on the
  `<clipPath>` itself is multiplied in front of it. The box is the one
  without the stroke. A transform on a shape inside, or the `x` and `y`
  of a `<use>`, stays on that shape, in parts of the box too. If the box
  has no width or no height, the group is empty and has no transform.
  Where the region of a mask cuts its artwork, or a `<clipPath>` wears
  another, a second group without a transform round this one wears that
  rectangle or clip, which is in points. The box of a scaled shape: for a
  Transformed element (what the Scale tool leaves) it is the box of the
  shape inside, taken whole in the coordinates in which that shape stands
  (a group's too; a `transform` that the shape says itself counts), whose
  four corners are then mapped by the matrix of the scale and put in an
  upright box. It is so whether its strokes scale or not, and also where
  the `<g>` says the matrix by its `transform` alone. Only the wrapper's
  own transform (`data-jas-own-transform`) stays outside; it counts in
  the box of a group round the wrapper. The region of a mask that goes by
  the box goes by the same one.
- **A file with a fault is refused whole.** What is opened must be well
  formed by XML 1.0 and by its rule of names (Namespaces in XML), as a
  strict reader takes it. One fault anywhere, also in a part that is not
  drawn, and nothing is opened. Take a strict reader; do not write a kind
  one. These are faults too, though many readers let them through: an XML
  declaration that is not the very first thing in the file (a blank or a
  comment before it, or a second one further on); a processing
  instruction whose target is `xml` in any letters; a DOCTYPE without a
  name, or one in which a declaration names something by what is no name;
  a prefix bound to the empty string (`xmlns:k=""`); `xmlns` bound as a
  prefix, `xml` bound to another address, or another prefix bound to the
  address of `xml`; an entity that nobody declared; a character reference
  to a character that XML does not have; `<` in a value; two attributes
  of one name; no blank between two attributes; `--` in a comment; `]]>`
  among the words of a text; a second root, or words after the root; an
  empty file. Forgiven are these alone: blanks before the root where
  there is no XML declaration; a prefix that nobody declared, on an
  element or an attribute; a namespace that is no proper address; raw
  control characters, which are left out; an entity that is not known
  where the DOCTYPE names an outer DTD; a wrong word for the encoding;
  the version 1.1; a root that is not `<svg>`, or without SVG's
  namespace.
- **A name in the file must be a name.** A tag or attribute name may hold
  one colon at most, and what stands before it and after it must each be a
  name by itself. So a name with a colon at its start or its end, with two
  colons, or with a digit right after the colon (q:1b) is a fault and the
  file is refused, although a prefix that is only undeclared is forgiven.
  The same holds for the target of a processing instruction, which takes
  no colon at all. Colons in a value or in the words of a text are free.
- **A bad declaration drops out.** A declaration in a `style` or in a
  style sheet whose value cannot be read does not set the default. It is
  as if it were not written, and the next one down counts: an earlier one
  in the same style, then the rules of the sheet, last the attribute of
  that name. Such values are a length with an unknown unit, a number that
  ends in its point, a sum without blanks round its sign, a sum of a
  length and a plain number, an empty value, and a negative `width`,
  `height`, `rx`, `ry` or `r`. In a style a plain number is read as
  pixels, and `auto` is a good value (0 for a width or a height). An
  ATTRIBUTE that cannot be read has nothing under it: it is the default,
  0 for a length. A negative number in the attribute is read, and stays
  negative. The two radii are different. An `rx` or `ry` of a `<rect>` or
  an `<ellipse>` that is missing, is `auto`, is negative or cannot be
  read takes the other one, and both are 0 if the other is no better. But
  the words `inherit`, `initial`, `unset` and `revert`, in any letters,
  are 0 in the attribute, whatever stands round the shape, and so is a
  sum that comes out negative, there and in a style (a width or a height
  too); the other radius then keeps its own number. In a style `initial`,
  `unset` and `revert` mean `auto` and so take the other radius, and
  `inherit` takes what the style of the direct parent says (its attribute
  does not count), `auto` if that says nothing. `transform: none` in a
  style takes the attribute's transform away; a `transform` there that
  cannot be read leaves it.
- **What asks for a language or an extension.** An element that is drawn
  (a shape, an image, a group, a link, a `<switch>`, an inner `<svg>`, a
  `<symbol>`, a `<use>`, a `<foreignObject>`, a `<text>`, a `<tspan>`, a
  `<textPath>`) is left out when a condition on it is not met.
  `requiredExtensions` is a list with blanks between its names, and every
  name in it must be one that the app knows. It knows two, letter for
  letter: `http://www.w3.org/1999/xhtml` and
  `http://www.w3.org/1998/Math/MathML`. Any other name, the same name in
  capitals or with a `/` behind it, a comma between the two, and an empty
  or blank list are not met. `systemLanguage` is a list with commas; one
  entry must be `en` or begin with `en-`, in any letters; an empty list
  is not met. Where both are said, both must be met. A `<switch>` draws
  the first child that meets its conditions and that the app can read, so
  a `<foreignObject>` or an `<image>` in it is passed over; one with
  `display="none"` is taken, and nothing is seen. Clips, masks,
  gradients, markers, patterns, `<defs>` and the outermost `<svg>` are
  not asked. The notice on opening names what stands in a left-out
  element as if it were there. A shape in `<defs>` that does not meet its
  own conditions is no master. A `<use>` that is left out, or stands in
  something left out, counts for nothing: a shape in `<defs>` that only
  such uses name stays a master, as one that no use names does.

---

## Menu System

Menus are defined as declarative data structures (lists of items with labels,
keyboard shortcuts, and command identifiers). Each command maps to a function
that typically:

1. Calls `model.snapshot()`
2. Computes a new Document via Controller methods
3. Calls `model.set_document(new_doc)`

Menu commands include: New, Open, Save, Save As, Export SVG, Undo, Redo,
Cut, Copy, Paste, Delete, Select All, Group, Ungroup, Lock, Unlock All.

---

## Directory Layout

The four native apps mirror this structure (names vary slightly per language):

```
document/
  document          # Document (layers, selection, symbols store), ElementPath
  model             # Model with undo/redo stacks (each paired with its id_index)
  controller        # Controller: selection, mutation, reference/symbol operations
  id_index          # Persistent id->element index + builders (core; REFERENCE_GRAPH.md §2.4)
  dependency_index  # Derived deps/rdeps/dangling/cycles/topo_order graph
  artboard          # Artboard model + current artboard
  print_preferences # Print/document-setup state
geometry/
  element           # Element types (incl. Live/LiveVariant), PathCommand, bounds, control points
  live              # LiveElement framework: CompoundShape + Reference eval, resolver seam, recompute cache
  svg               # SVG import/export (id/<use>/<defs> round-trip)
  measure           # Unit types and text-on-path measurement
tools/
  tool              # CanvasTool interface, ToolContext, constants (the native seam)
  <tool runtime>    # Generic YAML tool interpreter (drives most tools from workspace/*.yaml)
  type_tool         # Type tool — permanently native (in-place text editing)
  type_on_path      # Type on a Path tool — permanently native
  text_edit         # Shared in-place edit session, undo/redo, blink clock
canvas/
  canvas / render   # Canvas view, rendering, hit-test callbacks, tool dispatch;
                    #   render-scoped reference resolver installation
panels/             # Dock-panel bodies and panel glue over the YAML panel
                    #   interpreter (per-panel native remnants shrinking)
algorithms/         # Path/geometry algorithms: booleans, offset, simplify,
                    #   brush outlines, planar map — pinned by the
                    #   cross-language algorithm corpus
  hit_test          # Pure geometric query functions
  text_layout       # Pure word-wrap layout, glyph index, hit-test (UTF-8)
  path_text_layout  # Arc-length glyph placement for text-on-path
  fit_curve         # Bezier curve fitting (used by freehand brushes)
workspace/          # Workspace layout: panes, dock/panel management,
                    #   persistence
interpreter/        # Generic workspace YAML interpreter: expr language, effects,
                    #   state store, panel/widget rendering. (The Python app
                    #   has no in-app copy — it imports the shared
                    #   workspace_interpreter/ directly.)
menu/               # Menu definitions and command dispatch (in the Rust app these
                    #   are workspace/menu.rs, menu_bar.rs and menu_native.rs)
```

`jas_flask/` does not follow this layout — it is a Flask server that renders
`workspace/*.yaml` generically (see `FLASK_INTEGRATION_GAPS.md` /
`FLASK_PARITY.md`).
