# Where jas is not yet as these pages say

The pages say what is right. In the places listed here jas does something else today. Each page says so at the spot itself, in a paragraph that always begins the same way:

> **Not so yet (bug 51).** What jas does today.

The number is the one in the first table. A paragraph that begins "Not so yet (ruled …)" is about a decision that the program does not follow yet; those are in the second table. Whoever mends one of them takes away the paragraph and the row with it.

## Bugs

"On the Mac too" says whether the Mac app does the same. That was found by reading its source or by asking its core, not by using the app.

| No. | Do this | What happens | What should happen | On the Mac too | Page |
|---|---|---|---|---|---|
| 32 | Rename an artboard to nothing, to blanks, or to 300 letters | Taken as typed; an empty name cannot be clicked again | Refuse an empty name, cut off blanks, stop at 256 | not looked at | ARTBOARDS_PRINT.md |
| 33 | Type `abc` into a number field | The field goes on showing `abc`; the value stays | It shows the value again | not looked at | WIDGET_EVENTS.md |
| 34 | Drag a shape and press Alt just before letting go | The original stays moved, and the copy lands twice as far | The original goes back, the copy lies at the pointer | not looked at | TOOLS.md |
| 35 | Drag one corner of a wholly selected shape with Partial Selection | The whole shape moves | Only the corner | yes | TOOLS.md |
| 36 | Give a stroke the weight 0 | A thin line on the screen, none in the PDF | No line | not looked at | CANVAS.md |
| 37 | Duplicate two overlapping artboards that share a shape | The shape is copied twice | Once | not looked at | ARTBOARDS_PRINT.md |
| 38 | Make a new brush | It is not chosen in the panel | It is chosen | not looked at | PANELS.md |
| 39 | Delete the brush in use and paint on | The Paintbrush still names the deleted brush | It forgets it | not looked at | PANELS.md |
| 40 | Save Brush Library | Afterwards only the new library is open | Not settled: perhaps the others stay open | not looked at | EFFECTS.md |
| 41 | Draw on a locked layer | Nothing, without a word; the Pen drops a half-made path when its layer is locked meanwhile | jas says that the layer is locked | not looked at | TOOLS_DRAWING.md |
| 42 | Press Ctrl+Z in the middle of a drag, then let go | The rest of the drag still moves the shape | The drag is over | not looked at | TOOLS.md |
| 43 | Open the same file twice | Two tabs of one name | Not settled: perhaps the tab that is open comes forward | not looked at | APP.md |
| 44 | Open an HTML file | An empty drawing, without a word | Refuse it, as jas does with plain nonsense | not looked at | SVG_READING.md |
| 45 | On the Mac: tick Apply Simplify After Each Boolean Operation | Nothing in the program reads it | Simplify, as the web app does | on the Mac only | BOOLEAN.md |
| 46 | Type 370 for a gradient's angle, 5000 for its aspect, or −5 for the size of an arrowhead | The number is written into the drawing as typed | It is held at the field's limits, as in other number fields | not looked at | WIDGET_EVENTS.md |
| 47 | Swatches panel: Duplicate, Delete, Select All Unused, Add Used Colors or Sort by Name, from the menu | Nothing | What each item says | not looked at | PANELS.md |
| 48 | In outline mode, click in the inside of a filled shape | The shape is selected | Nothing: only its outline can be hit | not looked at | TOOLS.md |
| 49 | Select a brush in the Brushes panel and choose Brush Options… from the menu | The form is empty: no name, plain numbers | It shows the selected brush, as after a double click | not looked at | PANELS.md |
| 50 | Drag a shape with a selection tool, or a gradient's handle, and choose another tool with its key before letting go | It stays where the drag had brought it, as one undo step; an artboard goes back but leaves an undo step | The drag is taken back, as with Escape | not looked at | TOOLS.md |
| 51 | With nothing selected, click Dither in the Gradient panel | Nothing | It is ticked and remembered, as the angle and the method are | not looked at | PANELS.md |
| 52 | Give a path a mask in which something has an id, and cut the path in two with the Path Eraser, or divide it | The masks of both parts have the same id in them; after a reload the second mask has it no more | No id stands twice: the masks of the parts are copied without ids | not looked at | DOCUMENT.md |
| 53 | Make an instance of a group that stands among the layers and holds a layer; save and open | The instance is a plain copy, or gone when nothing in the group can be seen | It stays an instance | not looked at | SVG_WRITING.md |
| 54 | Change a field of an artboard by less than a millionth, from 0.0000001 to 0 for example | The change is made but is no undo step | It is one | not looked at | OP_LOG.md |
| 55 | Cut something in a moved layer and choose Paste in Place | It gets a transform of about 0.00003 pt where it had none: the clipboard's numbers are rounded | Not settled: perhaps so small a rest is dropped | not looked at | CLIPBOARD.md |
| 56 | Save, open and save a shape flattened to a sliver that has an elliptical arc in its path | The curve moves by a few hundredths of a pixel at the second saving: the arc is written with four decimals and read as curves | Not settled | not looked at | SVG_WRITING.md |

Four rows say "not settled". There the page says what jas does, without a mark, until the maintainer decides.

## Where these pages do not agree or do not say

| About | What the pages say | What jas does | Page |
|---|---|---|---|
| The active layer when layers are grouped | OP_LOG.md: every operation that wraps elements corrects `selected_layer`. EDITING.md: it is not corrected when layers are grouped | It is not corrected. When all layers become one compound shape and that is expanded, no layer is left and the active one is number 1 | OP_LOG.md, EDITING.md |
| Several transformed shapes one inside the other, only the innermost with an id | A transformed shape without an id takes over its child's id when it is read. Which of the several gets it is not said | An instance that stands in its own original can come out differently at the second saving | SVG_WRITING.md |

## Decisions not followed yet

| Decided | What should be | What jas does | Page |
|---|---|---|---|
| 2026-07-29 | No element is selected together with its own ancestor, after Show All too | Show All selects a hidden group and also a hidden member of it | SELECTION.md |
| 2026-07-28 | Locked means immutable: no edit changes a locked element, even a selected one | Most edits do not ask for the lock. A locked element chosen in the Layers panel is painted and deleted like any other | EDITING.md |
| 2026-07-27 | Ungroup, Flatten Artwork and Release hand the group's opacity on to the members where the picture stays the same | It is never handed on: the members come out with opacity 1 | EDITING.md |
| 2026-07-27 | What Ungroup, Flatten Artwork and Release cannot hand on exactly is lost, and jas says so | It is lost without a word | EDITING.md |
| 2026-07-27 | The boolean operations and Ungroup ask first when they take away an original that has instances | Only Delete, Cut and deleting a master ask | LIVE.md |
| 2026-07-27 | A drag of the path eraser or the blob brush that takes an original away gives one notice at its end | Nothing is said; the instances show nothing | LIVE.md |
| 2026-07-27 | Instances that have lost their original are selected, and marked in the Layers panel | They are neither selected nor marked | LIVE.md |
| 2026-07-27 | When a path is cut, each part keeps its own share of the width profile | Every part gets the whole profile anew | STROKES.md |
| 2026-07-27 | A person can take the blob brush's mark off a path | No menu, panel or tool does it | TOOLS_DRAWING.md |
| 2026-07-27 | The results of the boolean operations keep the gradient of the shape whose paint they wear | The gradient is lost, and the solid paint beneath it is seen | BOOLEAN.md |
