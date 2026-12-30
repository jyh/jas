# Gradient Tool

> **History.** What jas does is now written in [specification/TOOLS.md](../specification/TOOLS.md). Where the two disagree, that page is right.

The **Gradient tool** edits a gradient where it is drawn. It is the
canvas side of the Gradient panel (`GRADIENT.md`): the panel edits a
gradient by numbers and a strip of stops, and the tool by handles on the
shape. Both read and write the one gradient object on `element.fill` or
`element.stroke`, so there is nothing to keep in step between them.

*Designed 2026-12-22. Phase 1 is linear and radial gradients: their
handles, and a drag that says a gradient anew. Phase 2 is the stops on the
canvas, and freeform nodes when something draws them.*

**Shortcut:** `G`, in `workspace/shortcuts.yaml`.

**Toolbar slot:** Row 6, Col 1 of the tool grid, beside the Artboard
tool. It stands alone: no long-press alternates.

**Tool icon:** `gradient` in `workspace/icons.yaml`: a square whose fill
falls off from left to right, crossed by the gradient's line with a round
start and a square end.

**Double-click toolbar icon:** opens the Gradient panel. Choosing the
tool does not open it.

## What the tool edits

- **Which paint.** The fill when the fill is on top, else the stroke
  (`state.fill_on_top`), as the panel does.
- **Which elements.** The selected elements that can hold a gradient, and
  the members of a selected group, as the panel does. Locked and hidden
  ones are left alone. For the Gradient tool a selected layer is as a
  selected group: a drag that is not on a handle changes every shape in
  it that can hold a gradient, at every depth. What is locked or hidden
  is left alone, with all that it holds; so a locked layer changes
  nothing. A text and a scaled shape (a Transformed wrapper) are passed
  over, and so is a line when the fill is on top.
- **The box.** A gradient is laid out on its element's own box, before the
  element's transform (`gradient_bbox` in the painter: the raw geometry of
  a rectangle, an ellipse and a polygon, `bounds()` of a line and a path).
  A handle is a point of that box's space, drawn through the transforms of
  the element and of what holds it; a pointer's document point goes back
  through the same transforms. So the handles of a turned shape turn with
  it. A shape whose transform cannot be undone has no handles.

## Handles

Handles are drawn when the tool is active and **exactly one** element that
can hold a gradient is selected, and its paint is a linear or a radial
gradient. Each handle writes the fields that are named beside it and
nothing else.

| Gradient | Handle | Where it stands | A drag writes |
|---|---|---|---|
| linear | `start` | the end of the line where location 0 is | `angle` |
| linear | `end` | the end of the line where location 100 is | `angle` |
| radial | `center` | the centre | `center_x`, `center_y` |
| radial | `first` | the end of the first half-axis | `radius`, `angle` |
| radial | `second` | the end of the second half-axis | `aspect_ratio` |
| radial | `focus` | the focus, when it is not on the centre | `focus_x`, `focus_y` |

**A linear gradient's line always spans its box**: it runs through the
middle, half the box's diagonal to each side, at `angle`. The model has no
other start or end, so a drag of either end turns the line about the
middle, and the handle follows the pointer's direction and not its
distance. Where the colours begin and end on that line is the stops'
business.

**The centre carries the focus.** A radial without a focus of its own has
none after the move either. One that has a focus keeps the same step from
the centre to it.

**The focus stands on the centre until it is pulled off it.** A press on
the centre takes the centre; with `Alt` it takes the focus. A focus that is
let go within the hit radius of the centre goes back to it, and the two
fields are gone.

**The first half-axis** takes both its length and its direction from the
pointer. `radius` is the length in percent of half the box's longer side,
at least 1 and at most 1,000, as the panel's fields are bounded. The
second half-axis keeps its proportion.

**The second half-axis** stands a quarter turn from the first,
counter-clockwise, `aspect_ratio` percent as long. Its handle moves along
that line only: the length is the pointer's distance from the centre along
it, and a pointer on the other side counts the same. From 1 to 1,000
percent.

**Shift** holds an angle to the nearest 45° (`start`, `end`, `first`), and
a centre or a focus to the nearer of the horizontal and the vertical
through where it stood at the press.

**Numbers.** `angle` is in (−180, 180], counter-clockwise from the
positive x axis, and is rounded to a tenth of a degree; percents to a
tenth; fractions of the box to a ten-thousandth. A drag that comes back to
where it began writes what was there.

## Gestures

### Hit test

At a press the tool asks, in this order, with a radius of 8 points on the
screen:

1. A handle of the one selected element. The nearest wins; of two at one
   distance `focus`, then `first`, `second`, `center`, `end`, `start`.
2. Nothing: the press may become a drag that says the gradient anew, or a
   click.

### Dragging a handle

The gradient changes as the pointer moves. The whole drag is one undo step.
It writes through the panel's own commit, so the panel shows the new
numbers at each frame.

### A drag that is not on a handle

After 4 points in either direction the drag says the gradient of **every**
selected element anew, each on its own box:

- **linear:** `angle` is the drag's direction.
- **radial:** the centre is the press, the first half-axis runs to the
  pointer, and the focus goes to the centre. `aspect_ratio` stays.
- **a solid colour, or none:** it becomes a gradient first, by the panel's
  promotion (`GRADIENT.md`, *Promotion to gradient*), which is linear.
- **freeform:** nothing.

With nothing selected a drag does nothing.

### A click

A press that is let go within 4 pixels of the screen selects the element under it, as
the Selection tool's click does, and `Shift` adds to the selection. On an
empty place it changes nothing: a gradient's handles are often outside
their shape, and a near miss must not lose them. A click on a handle
changes nothing.

### Escape, and leaving the tool

During a drag either takes the drag back whole: the gradient is as it was
at the press, and there is no undo step.

## Overlay

Drawn over the drawing in screen points, whatever the zoom, in the
selection's blue with a white casing so that it reads on any fill.

- **linear:** the line from `start` to `end`; `start` is a circle and
  `end` a square, so that the direction can be seen.
- **radial:** the oval of the two half-axes, dashed; the line from the
  centre to `first`; `center` a circle, `first` a square, `second` a
  smaller circle, and `focus` a diamond with a line to the centre.

With several elements selected, or a paint that is not a gradient, there
is no overlay. During a drag that is not on a handle the line of the drag
is drawn.

## Cursor

A crosshair. Over a handle the open hand, and the closed one while the
handle is dragged.

## What proves it

- `test_fixtures/algorithms/gradient_handles.json`: for a gradient, a box
  and a transform, where each handle stands; and for a handle, a pointer
  and `Shift`, the fields that come out. The reference, Rust and Swift.
- `test_fixtures/gestures/gradient_tool.json`: each gesture above from the
  press to the release, with its undo steps, in both apps.
- One picture of each overlay beside the gradient that it is drawn on.

## Phase 2

- **Stops on the canvas.** The panel's strip along the line, or along the
  first half-axis, by the same law (`GRADIENT.md`, *The slider law*), with
  the same selected stop (`state.selected_gradient_stop_index`).
- **Freeform nodes.** Click to add, drag to move, `Delete` to remove, when
  a painter draws a freeform gradient.
- **A gradient in the document's space**, shared by several shapes.
