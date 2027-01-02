# Smart Snapping

What is moved, drawn or pulled catches on the edges and the middles of what stands around it. How a tool is run is in TOOLS.md, the box with handles in BOX.md, the boxes of the elements in DOCUMENT.md.

## Turning it on and off

- **View > Smart Snapping** (Ctrl+U, on the Mac Cmd+U) turns all of it off and on, for all documents. It is on at first, and remembered with the other settings of the app (`preferences.smart_guides.enabled`). The line has a tick while it is on.
- **View > Snapping Distance…** asks for the number of dots from which something catches: 8 at first, from 1 to 50 (`preferences.smart_guides.snap_threshold_px`). A dot is one pixel of the screen as the system counts them, at every zoom: closer in, it is less of the drawing.
- **While Cmd (Mac) or Ctrl (elsewhere) is held, nothing catches.** The key may be pressed and let go in the middle of a drag, also while the pointer rests. The web app takes either key.
- **While a gesture is being recorded nothing catches,** for a recording holds the places of the hand alone; nor when one is played again.

## What catches

| tool | what catches |
|---|---|
| Selection, Interior Selection, a move | the box round all that moves: its two edges and its middle, level and upright each by itself |
| Selection, a pull at the box with handles | the pulled corner; of a side its middle, along the way that the side can go. A turn does not catch |
| Rectangle, rounded rectangle, ellipse, polygon, star, line | the point of the press and the point under the pointer |
| Pen | each new point, the end of the dashed line to the pointer before the press, and a point placed earlier that is held and moved; not a handle |
| Partial Selection | the point that was pressed, and the other chosen points go along; not a handle |
| Artboard, moving or copying | the box of the artboards that move, on the other artboards alone |

Nothing else catches: not the Pencil and the brushes, the erasers, the anchor tools, the Lasso, a marquee, a text frame being drawn, Scale, Rotate, Shear, the gradient's handles, the arrow keys, nor a number typed in a panel. There is no grid, and no guides.

**With Alt** the copy that is pulled off catches on its original too. In drawing from the middle the point under the pointer catches, not the corner across it.

## On what

**On lines.** Every thing in the window gives three upright lines, through its left edge, its middle and its right edge, and three level ones, through its top, its middle and its bottom. The lines go on without end: a shape catches on one also far away from the thing.

- **A thing is seen**: some of its box lies in the window, and it is not hidden, itself or by what it stands in. Whether it is locked and in which layer it lies does not matter. What is in a mask does not count, nor a thing that shows nothing.
- **Its edge is the outline as it was drawn;** the width of the line does not matter. While *Use Preview Bounds* in the Align panel is ticked, the painted box counts instead, on both sides.
- **A turned shape counts by the upright box round it,** the evaluated box (DOCUMENT.md), whose numbers the Properties panel shows.
- **A group is one thing.** In a container that a person has entered each member is a thing by itself. So it is in a group out of which something moves. A hidden member does not count into the group's box.
- **The page:** every artboard is a thing.
- **Not on what moves along.** What is selected and not locked gives no lines while it moves. With Partial Selection the shape whose points are pulled gives none.

**A point that is drawn or pulled by itself catches on points too;** a square of the box with handles catches on lines alone. The points are the control points (DOCUMENT.md) of every line, rect, ellipse, polyline, polygon and path that is seen, at any depth, also of those in transformed elements; with Partial Selection also those points of the same shape that stay. What is caught then lies on that point, in both directions.

**The Pen near the first point of its path closes it,** as it always does (TOOLS_DRAWING.md); this goes before all catching. So does taking hold of a handle or a point placed earlier: with one within 8 pixels of it, the pointer stays where it is. Nothing catches on the other points of the path being drawn.

## How

Distances are measured on the screen. The reach is the number of dots, that distance itself counted in.

1. **A point first looks for points.** The nearest within reach takes it; of equally near ones that of the topmost element.
2. **Else for lines,** upright and level each by itself. Of all pairs of something that catches and a line, the nearest within reach wins. Of equally near ones a pair with fewer middles goes first, then the line further to the left or above.
3. **With Shift the way stays what Shift makes of it** (TOOLS.md, *Shift and Alt in a drag*), and what moves catches only where that way crosses a line: the nearest crossing to the place where it would be without catching. A level way crosses upright lines only. So a square stays a square, and a corner pulled with Shift keeps the proportions. A point catches on a point only when that lies on the way.

**What was caught has the same number afterwards:** the edge, the middle or the point lies on the line to within 10⁻⁹ pt, so a saved file holds the same number for both. An artboard that is moved is still rounded to whole points at the release (*The Artboard tool*, TOOLS.md).

**A click stays a click.** Until the pointer has been more than 4 dots away from the press, nothing is caught anew: what the press caught stays, and moves with the hand. So a click beside a line draws nothing and moves nothing. A handle that the Pen pulls out of a caught point is as long as the way of the hand.

Nothing else changes: a caught place is for the tool as if the hand had been there. It is one undo step with the drag, and Escape takes it back.

## What shows it

**While the button is held, a pink line of 1 pixel (`#d6157c`) goes through what lies on one another:** for each upright or level line on which an edge or a middle of the moved thing lies now, from the first to the last of the things that give this line, the moved one among them. Where a point was caught by a point, a cross of 13 pixels stands on it. Nothing is shown when nothing is caught, and nothing after the release. There are no numbers.

## For the tools

A tool's YAML says with `snap`, a list, what it lets catch. Before each event of the pointer the first entry whose `if` is true is taken; the tool then gets the caught place as the place of the pointer, in `event.x`, `y`, `doc_x` and `doc_y`. Without a true entry it gets the pointer.

| field | value |
|---|---|
| `catch` | `point`; `selection`; `box`; `artboards`; `none`: nothing is caught, and what the press caught stays (the handles of the Pen) |
| `x`, `y` | with `point`: where the point lay at the press, when it is not the pointer itself |
| `hold` | what Shift does: `direction`, steps of 45°; `square`; `axis`, level or upright; `none` |
| `from_x`, `from_y` | the fixed point of `hold`; without them the place of the press |
| `hit` | with `box`: the square that was pressed |
| `copy` | true when copies move and the originals give lines |
