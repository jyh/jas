# Where jas is not yet as these pages say

The pages say what is right. In the places listed here jas does something else today. Each page says so at the spot itself, in a paragraph that always begins the same way:

> **Not so yet (bug 6).** What jas does today.

The number is the one in the first table. A paragraph that begins "Not so yet (ruled …)" is about a decision that the program does not follow yet; those are in the second table. Whoever mends one of them takes away the paragraph and the row with it.

## Bugs

"On the Mac too" says whether the Mac app does the same. That was found by reading its source or by asking its core, not by using the app.

| No. | Do this | What happens | What should happen | On the Mac too | Page |
|---|---|---|---|---|---|
| 1 | Save, undo one step, make another edit; or nudge a shape, save, nudge it again | The tab has no star, and closing it does not ask: the edit is gone | A star, and the question | yes | APP.md, OP_LOG.md |
| 2 | Draw, do not save, reload the page, close the tab | The drawing comes back without a star, and closing it does not ask | Still marked as unsaved | yes | APP.md |
| 3 | Close a changed tab and press Save in the question | The question goes, no file is written, the tab stays | Write the file and close the tab | no | APP.md |
| 4 | In the Layers panel click a row, Shift-click one further down, press Delete | Wrong rows are deleted, and one of the marked ones is left | The marked rows go, no others | no | LAYERS.md |
| 5 | Select a shape, click a row of the Artboards panel, press Delete | The shape is deleted | The artboard is deleted | yes | PANELS.md |
| 6 | Lock a layer, then use an anchor tool, the Path Eraser or Partial Selection on a path in it | The path changes | Nothing: locked means locked | yes | TOOLS.md, TOOLS_DRAWING.md |
| 7 | Save with Ctrl+S, edit, choose File ▸ Revert | The version from before that save comes back | The saved version comes back | no | APP.md |
| 8 | Press Ctrl+S while typing a text | No file, no word | Save | no | TYPING.md |
| 9 | Open a file with a gradient on a text, an unused symbol, or a copy of something missing | They are changed or lost without a notice | The notice names them | yes; the gradient on a text not looked at | LEFT_OUT.md |
| 10 | Select a shape and click with the Eyedropper on one with a gradient | The fill is lost, or a plain colour comes | The gradient is taken over | yes | TOOLS.md |
| 11 | Paste plain text from another program | The text has no colour, so nothing is seen, and it stands too low | Black text, at the right place | yes | CLIPBOARD.md |
| 12 | File ▸ Quit | Nothing | Ask about unsaved work | no | APP.md |
| 13 | Ctrl+P | The browser's own print window | The Print dialog of jas | not looked at | APP.md |
| 14 | Change something in the Magic Wand panel, then click with the wand | The wand selects as before; Reset leaves the ticks and numbers | The wand obeys the panel | not known | TOOLS.md |
| 15 | Turn Fill off in the Eyedropper's options, then use it | The fill is copied all the same | The fill is left alone | yes | TOOLS.md |
| 16 | Set the stroke's weight to 8 and paint with the Paintbrush | The stroke is 1 wide | 8 wide, as with Pencil and Line | yes | TOOLS_DRAWING.md |
| 17 | Scale, Rotate or Shear: Alt-click a point and fill in the dialog | It works about the middle of the selection | About the clicked point | not looked at | TOOLS.md |
| 18 | Mark several rows in Layers and choose Delete, Duplicate or Flatten in the menu of the right button | The other rows are unmarked, and one row is dealt with | All marked rows | no | LAYERS.md |
| 19 | Layer Options for a layer that lies in another layer, then OK | Nothing changes | The layer changes | yes | DIALOGS.md |
| 20 | Select a text and press Linear or Radial in the Gradient panel | Nothing | The gradient controls are grey for a text | not looked at | PANELS.md |
| 21 | Place Instance in the Symbols panel | The instance lies exactly on the original, also in a locked layer | Beside it, as Make Instance does, and never in a locked layer | yes; the locked layer not looked at | LIVE.md |
| 22 | Make an instance, then join its original into a compound shape | The instance is no longer seen | Not settled: keep a picture of it, or ask first | not looked at | LIVE.md |
| 23 | Look at a stretched round gradient on a stroke at 200 % | It is drawn at half its size, in the wrong place | As at 100 % | not looked at | CANVAS.md |
| 24 | Edit a mask and paint with the Blob Brush | The blob goes into the drawing | Into the mask, as with Rectangle | not looked at | TOOLS_DRAWING.md |
| 25 | Use the Blob Brush's eraser on a blob in a group | Nothing | Erase it | not looked at | TOOLS_DRAWING.md |
| 26 | Draw in a layer that is itself turned or moved | The shape lands elsewhere | Under the pointer | not looked at | TOOLS_DRAWING.md, TYPING.md |
| 27 | Tick Preview in Hyphenation or in Justification | Nothing before OK | The change is seen | not looked at | TEXT_PANELS.md |
| 28 | Print with Fit to Page, the artboard larger than the paper | The PDF is the same as with Do Not Scale | It is shrunk to the paper | yes | EXPORT.md |
| 29 | Double-click an artboard with the Artboard tool | The options open only after one more click | They open at once | not looked at | TOOLS.md |
| 30 | Mark two layers and choose New Layer, or two shapes with others between them and choose New Group | The new one stands at the place of the lowest | At the place of the topmost | New Layer yes; New Group not looked at | LAYERS.md |
| 31 | Hanging Punctuation on a justified text | A comma at the end of a line does not hang | It hangs, at both sides | yes | TEXT_LAYOUT.md |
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

Three rows say "not settled". There the page says what jas does, without a mark, until the maintainer decides.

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
