# Where jas is not yet as these pages say

The pages say what is right. In the places listed here jas does something else today. Each page says so at the spot itself, in a paragraph that always begins the same way:

> **Not so yet (bug N).** What jas does today.

N is the number in the first table. A paragraph that begins "Not so yet (ruled …)" is about a decision that the program does not follow yet; those are in the second table. Whoever mends one of them takes away the paragraph and the row with it.

## Bugs

"On the Mac too" says whether the Mac app does the same. That was found by reading its source or by asking its core, not by using the app.

| No. | Do this | What happens | What should happen | On the Mac too | Page |
|---|---|---|---|---|---|
| 53 | Make an instance of a group that stands among the layers and holds a layer; save and open | The instance is a plain copy, or an instance of what stands in the group, or gone when nothing in the group can be seen | It stays an instance | not looked at | SVG_WRITING.md |
| 56 | Save, open and save a shape flattened to a sliver that has an elliptical arc in its path | The curve moves by a few hundredths of a pixel at the second saving: the arc is written with four decimals and read as curves | It stays where it is | not looked at | SVG_WRITING.md |
| 57 | On the Mac: unite two circles, look at a compound shape with round corners, or look for Simplify in the Object menu | Every curve becomes small corners, round corners are lost, and Simplify is not there | The curves stay, and Simplify is there, as in the web app | on the Mac only | BOOLEAN.md, LIVE.md, EDITING.md |
| 59 | Scale a shape, work inside it, make an instance of what is there, hide the scaled shape; save and open | The instance is hidden too | It is still seen | not looked at | SVG_WRITING.md |
| 60 | Only through the operation, no menu does it: `wrap_in_group` or `wrap_in_layer` with the child of a transformed element that stands among the layers | The element is in the new group and also where it was; its ids stand twice | The whole element goes into the group | not looked at | OP_LOG.md |
| 61 | Shear a round shape with Shift, the press exactly level with the fixed point, and unite it with another or make a compound shape; or save a drawing in which a generated shape is made from it | The shape is stretched billions of times, as TOOLS.md tells, and the operation or the saving does not end | It ends | not looked at | BOOLEAN.md |
| 62 | Scale a compound shape, work inside it, and choose Release or Expand | Its shapes are gone, or stand in the group that comes next | They take the place of the scaled shape and look as before | not looked at | LIVE.md |
| 63 | Underline a text in which every piece has a line of its own, or says that it has none; save and open | The text is no longer underlined itself, which is seen when a piece gives up its own | It stays underlined | not looked at | TEXT.md |
| 64 | With the Pen click a point, a second one, and the first again, or draw there and back with the Pencil; select the line with another shape and choose Union, or any other boolean operation | For many pairs of points jas stands still, for 10 to 80 seconds in three that were timed | It is done at once | not looked at | BOOLEAN.md |
| 65 | Open a drawing in which a piece of a text is moved along its line (`dx`), give the text a second line or a box or put it on a path, save it and open it again | The notice says that custom letter positions were left out, though everything came back | No notice: jas reads what it wrote | not looked at | LEFT_OUT.md |
| 66 | Select a text in which a piece without letters has a stroke of its own, and choose a cap, a join, an alignment, the dashes or a profile in the Stroke panel | Two undo steps | One | not looked at | EFFECTS.md |
| 67 | Hide a shape that has an instance, and make a compound shape of the group in which both stand and another; save and open | The instance is hidden too, and no longer counts in the compound shape | It is still seen | not looked at | SVG_WRITING.md |
| 68 | Only in a file made for it: a compound shape holds a generated shape of kind `recorded` that is made from the compound shape itself, which has an instance | The outline of the instance depends on which of the two is worked out first; a build with debug checks stops | The same outline every time | not looked at | LIVE.md |
| 69 | Scale a shape, work inside it, make an instance of what is there, select the scaled shape and choose Release Transform | The instance is scaled now too | It stays as it was: Release changes no look | not looked at | LIVE.md |

Two of them cost more than they are worth, and are left as they are:

- **53.** Any instance of a whole layer draws nothing in jas, and a group at the top is a layer once it is read. If such instances drew, drawings saved before would look different when they are opened, and the index of originals would change in every version.
- **56.** The arc would have to be written with more decimals, and so every saved file that has one would change, to gain a few hundredths of a pixel once. The page says what jas does, without a mark.

## Odd, but as the pages say

jas does what the pages say here. A person who draws may still wonder.

- An instance of a whole layer draws nothing (LIVE.md).
- While a mask is edited that is one single shape, as another program may write it, what is drawn goes into the layer (TOOLS_DRAWING.md).
- After the page is loaded again, Revert has no saved version, though the menu offers it (APP.md).
- The document counts as saved also when the browser or the person stopped the download. A page is not told (APP.md).
- Expand on a compound shape takes originals away without asking, where Delete asks (LIVE.md).
- The notice on opening counts `red` and `#f00` as two colours (LEFT_OUT.md).
- The last line of a right-aligned text ends past the margin when it begins with a hanging character (TEXT_LAYOUT.md).
- With nothing but texts selected the slider, the trash and the eyedropper of the Gradient panel can be used, though no text takes a gradient (PANELS.md).
- On the Mac a group cannot stand among the layers; it gets a layer round it (LIVE.md).

## Where these pages do not agree or do not say

| About | What the pages say | What jas does | Page |
|---|---|---|---|
| The active layer when layers are grouped | OP_LOG.md: every operation that wraps elements corrects `selected_layer`. EDITING.md: it is not corrected when layers are grouped | It is not corrected. When all layers become one compound shape and that is expanded, no layer is left and the active one is number 1 | OP_LOG.md, EDITING.md |
| Several transformed shapes one inside the other, only the innermost with an id | A transformed shape without an id takes over its child's id when it is read. Which of the several gets it is not said | An instance that stands in its own original can come out differently at the second saving | SVG_WRITING.md |

## Decisions not followed yet

| Decided | What should be | What jas does | Page |
|---|---|---|---|
| 2026-07-28 | Locked means immutable: no edit changes a locked element, even a selected one | Most edits do not ask for the lock. A locked element chosen in the Layers panel is painted and deleted like any other | EDITING.md |
| 2026-07-27 | Ungroup, Flatten Artwork and Release hand the group's opacity on to the members where the picture stays the same | It is never handed on: the members come out with opacity 1 | EDITING.md |
| 2026-07-27 | What Ungroup, Flatten Artwork and Release cannot hand on exactly is lost, and jas says so | It is lost without a word | EDITING.md |
| 2026-07-27 | The boolean operations and Ungroup ask first when they take away an original that has instances | Only Delete, Cut and deleting a master ask | LIVE.md |
| 2026-07-27 | A drag of the path eraser or the blob brush that takes an original away gives one notice at its end | Nothing is said; the instances show nothing | LIVE.md |
| 2026-07-27 | Instances that have lost their original are selected, and marked in the Layers panel | They are neither selected nor marked | LIVE.md |
| 2026-07-27 | When a path is cut, each part keeps its own share of the width profile | Every part gets the whole profile anew | STROKES.md |
| 2026-07-27 | A person can take the blob brush's mark off a path | No menu, panel or tool does it | TOOLS_DRAWING.md |
