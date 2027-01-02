# The Layers panel

This page says which rows the Layers panel shows and what stands in them, how they are filtered and searched, and what every click, key, menu item and drag does. Where dragged rows land is in EDITING.md, *Dropping rows in the Layers panel*; the thumbnails and the dimming of an isolated drawing are in CANVAS.md; the Layer Options dialog is in DIALOGS.md; the selection of elements on the canvas is in SELECTION.md.

## Two selections

The panel has a selection of its own, the **row selection** (`panel.layers_panel_selection`, a list of tree paths). It is not the selection of elements: selecting rows selects nothing on the canvas and the other way round. Each document has its own row selection, collapsed rows and isolation. All commands and keys of the panel work on the rows of the row selection that a search or a filter leaves showing (see *Search*).

The row selection is a list in the order in which rows came into it. The *last* member is the row from which Shift and the arrow keys start, and F2 renames the first one. For the commands the order does not matter.

When elements are moved, inserted or removed, the row selection, the collapsed rows, the isolated containers and the row that is being renamed follow their elements to the new paths, and what is gone leaves these lists. Undo takes the paths back as well, but does not select a row again that a deletion took out. What solo has kept (below) does not follow: its paths stay as they were written.

## The rows

There is one row for each element; `active_document.element_tree` has them all, and `tree_visible_rows` those that are shown, with the last three fields below (SCHEMA.md). The order is that of the panel: **the topmost element first**, each container directly followed by what it holds. So in a layer whose children are a, a group with b and c, and d, the rows are: layer, d, group, c, b, a.

| field | value |
|---|---|
| `path` | the tree path |
| `depth` | 0 for a top layer, one more for each container |
| `id` | the element's id, or null |
| `name` | its name, or the empty text |
| `type` | `layer`, `group`, `rect`, `ellipse`, `line`, `polyline`, `polygon`, `path`, `text`, `text_path`, `live` |
| `type_label` | see below |
| `name_or_type` | the name, or without one the type label |
| `visibility`, `locked` | the element's **own**, not what comes from its containers |
| `is_container` | true for groups and layers only |
| `element_selected` | the element or one of its containers is selected on the canvas |
| `ancestor_layer_color` | the colour of the element itself if it is a layer, else of the nearest layer above. `""` when *that* layer has none: the search does not go on to a layer further up |
| `collapsed` | the row is a container and its path is in `panel.collapsed_paths` |
| `panel_selected` | its path is in the row selection |
| `renaming` | its path is the one being renamed |

**Type labels:** Layer, Group, Rectangle, Ellipse, Line, Polyline, Polygon, Path, Text, Text Path, Compound Shape, Reference, Recorded, Generated, Transformed. An ellipse whose two radii are equal is a **Circle**; its transform is not considered, so a circle stretched by a transform still is one, and its `type` stays `ellipse`.

**Only groups and layers show what they hold.** The operands of a compound shape, the child of a transformed element and the drawing of a mask have no rows.

**Collapsed rows.** What a collapsed container holds, at every depth, is left out of the list. The container's own row stays. A path of a leaf in `collapsed_paths` has no effect.

*Example.* A layer named A without a colour holds a layer B with a colour: the row of A has `""`, that of B and of all in it B's colour. The other way round, with a colour on A and none on B, what B holds has `""`.

## How a row looks

A row is 24 px high. From left to right: the eye, the lock, a gap of 16 px for each level of depth, the triangle (an empty gap for leaves), a thumbnail of 24 px, the name, and at the right a square of 12 px.

- **Name:** the name, or `<Rectangle>`, `<Text Path>` … in a paler colour. What does not fit ends in an ellipsis.
- **Eye:** open for preview, dashed for outline, struck through for hidden. **It shows what is in force**: the most restricted state among the element and its containers. **Lock:** the element's own. An unlocked row shows none; the open lock appears while the pointer is over the row or the lock has the focus. The place can be pressed all the same. So the eyes and the locks stand in two straight columns, whatever the depth, and only what is locked has a lock.
- **Square:** filled when `element_selected`, with the colour of its layer.
- An instance that has lost its original has a mark in its row (not so yet: LIVE.md, *What depends on what*).
- A selected row has `rgba(51,122,183,0.4)` behind it, in every appearance. Of a row that is there only because of what it holds (see *Filter* and *Search*) the name is drawn at half opacity.
- The eye, the lock and the triangle are cells of 16 px, 2 px apart, and the names have letters of 11 px. Enter and Space press the three when they have the focus.

**Colours on the page.** Here a layer without a colour is not colourless: a top layer takes one of nine by its place from the undermost, i modulo 9: `#4a90d9`, `#d94a4a`, `#4ad94a`, `#4a4ad9`, `#d9d94a`, `#d94ad9`, `#4ad9d9`, `#b0b0b0`, `#2a7a2a`. A nested layer without a colour takes that of the layer above it. New layers get no colour of their own; only the Layer Options dialog writes one.

## Filter

The button beside the search field opens a list of types that can be ticked: Layer, Group, Path, Rectangle, Circle, Ellipse, Polyline, Polygon, Text, Text Path, Line, Compound Shape (`layer`, `group`, `path`, `rectangle`, `circle`, `ellipse`, `polyline`, `polygon`, `text`, `text_path`, `line`, `live`). `panel.type_filter` holds the ticked ones in the order they were ticked. **Nothing ticked shows everything.**

- A click ticks or unticks a type. Alt with a click shows this type alone; the same again shows everything. **All** clears the list and is ticked while the list is empty.
- `live` stands for all live elements, not only for compound shapes. A circle counts as `circle` and not as `ellipse`.
- Shown are the elements of the ticked types and all containers above them, however deep. An empty container whose type is not ticked goes.

## Search

The text is looked for in the shown label, large and small letters alike, as plain text without wildcards: `path` finds a nameless path, shown as `<Path>`, and an element named "Footpath"; `<` finds everything nameless. Empty text ends the search; blanks count. Found rows are shown with all containers above them, those at half opacity.

Filter, isolation and search work together: first the filter, then only what the isolated container holds, then the search. A container that the filter left only for its members' sake is not itself found by a search.

**What a collapsed container holds is not searched,** and nothing is unfolded.

While a search or a filter is on, rows can be selected and changed as always, but not dropped anywhere. Ctrl+A and the arrow keys go by the unfiltered rows.

**A row that is not showing is left alone.** Rows that a search or a filter hides stay selected, and are there again when it ends. But the commands, the menus and the keys act only on the selected rows that are showing, which `active_document.layers_panel_selection_showing` lists in the order of the row selection. A row counts as showing when it was found, or when it is there because of what it holds. A row in a collapsed container counts as showing. When a deletion or Flatten ends, the whole row selection is empty, the hidden rows too. *Example.* Red and Blue are selected, and "red" is searched. Delete removes Red alone. A group that is shown for the sake of a member named Red goes with all it holds, also with what the search hides.

## Clicks on a row

| place | click | what happens |
|---|---|---|
| gap, thumbnail, name | plain | this row is the only one selected |
| | Ctrl or Cmd | the row is added at the end, or taken out |
| | Shift | the row selection becomes all rows from the last member to this one, both included, listed from the top of the panel down. With nothing selected: this row alone |
| | right | the context menu opens with its corner at the pointer, on the other side of it where there is no room. A row that was not selected becomes the only one first; a selected one leaves the selection whole, and the commands act on all of it. A press elsewhere closes the menu |
| name | double | the name can be edited |
| elsewhere on a group or layer | double | isolates it |
| triangle | plain | collapses or unfolds; no undo step |
| eye | plain | the next state: preview, outline, hidden, preview |
| eye | Alt | solo, see below |
| lock | plain | locks or unlocks |
| square | plain | selects the element on the canvas |
| square | Cmd or Ctrl | adds it to the selection of elements, or takes it out |
| | Shift | selects the elements of all rows from the last one to this one, see below |

**A Shift range over a collapsed container** takes only the rows that are shown. It changes nothing when the last member of the row selection is not among them. The action `layers_panel_select` with `modifier` `shift`, called by a script of the YAML, differs: it takes in everything that the collapsed containers in the range hold, and leaves nothing selected when one end of the range is itself hidden in a collapsed container.

*Example.* A layer has from bottom to top a, the group G with b and c, and e. e is selected, then Shift and a: e, G, c, b, a, in this order.

**The target layer.** After a click or an arrow key that leaves something selected, the top layer that holds its *last* member becomes `selected_layer`, the layer into which new elements are drawn. For a row in a nested layer that is still the top layer. When the last row is taken out, and after Ctrl+A, the target layer stays. This makes no undo step. When layers are inserted, moved or removed, the target goes along with its layer; if that is collected into a new layer, the new one is the target. If it is deleted, the place in the list stays, or the topmost layer is taken where that place no longer exists. Undo brings back the target layer from before the step. While the target layer is locked or hidden, the tools draw nothing (TOOLS_DRAWING.md).

**The square** selects exactly the element of the row, also a member of a group, a locked or hidden element, and a layer; it is not lifted to the group as a click on the canvas would be. No undo step.

**Shift on a square** makes the selection of elements all the rows that are shown from the row *last selected* to this one, both included. The row last selected is that of the last member of the selection of elements that has a row showing; the canvas may have selected it. It stays the last member, so another Shift click begins at the same row. Of a container and what it holds, both in the range, only the container is selected, as everything in it is with it. With no such row it is a plain click. *Example.* A layer has from bottom to top a, the group G with b and c, and e. The square of e, then Shift and the square of a: a, G and e are selected.

There is no dragging across several eyes or locks. Each eye or lock is one click and one undo step.

### Eye and lock

- The eye writes the element's own `visibility` and nothing on what it holds. The next state is counted from the element's own state, even when a container above hides it and the eye therefore looks different.
- The lock turns round the element's own `locked`. What is in a locked container is locked with it, without anything being written there. A locked row can still be renamed, moved and duplicated in the panel, but not deleted (not so yet: EDITING.md, *Locked elements*).
- An element that is hidden or locked in this way leaves the selection of elements, with everything in it. Outline leaves it selected. The three "All" commands below take nothing out of the selection of elements.

**Solo.** Alt and a click on an eye hides all siblings of the element; the element itself is set to preview if it was hidden, and stays in outline if it was in outline. What the siblings were is kept (`solo_path`, `solo_saved`). Alt and a click on the same eye brings exactly that back for the siblings, outline included; the element itself keeps the state it has then. In between:

- A plain click on any eye forgets what was kept; the next Alt click begins anew from what is then there.
- An Alt click on another eye also begins anew: it keeps the states as they are now, so the first solo's hidden siblings stay hidden when the second ends.

Each step is one undo step.

## Renaming

A double click on the name, F2 or Enter makes the name a text field with the stored name in it, all of it marked, so that the first letter typed replaces it; a nameless element starts empty. Any element can be renamed, also a locked one.

- **Enter, or leaving the field,** stores the text as it was typed, blanks included. An empty text takes the name away. One undo step; none when the name is the same.
- **Escape** leaves the name as it was.
- Names may occur twice. While a name is edited the row cannot be dragged and the keys of the panel are off.

## Isolation

Isolating a group or layer lets a person work in it alone. `panel.isolation_stack` holds the isolated containers, the outermost first; the last counts. It makes no undo step and is not saved.

- **In:** a double click on the row, or Enter Isolation Mode with exactly one row selected, a container. A leaf cannot be isolated. Isolating the same container twice puts it on the list twice. A double click with the Selection tool on a group does the same, and one on empty canvas goes out by one.
- **Out by one:** Escape while the panel's list has the keys, Exit Isolation Mode. With nothing isolated they do nothing.
- **The bar** above the search field shows the path: a click on a name goes back to that level, the arrow at its left leaves isolation altogether.
- **The rows** are now only what lies in the container; its own row is not shown, and the indents begin anew. The canvas dims all else (CANVAS.md).
- The Selection tool finds only what is in the container, and a marquee takes the container's children (TOOLS.md). Select All is not bound by it, nor are the menu commands. **Entering changes neither the selection of elements nor the row selection**, not even when they lie outside; only a double click on a row leaves that row alone selected.
- Nothing about visibility is kept on entering or brought back on leaving.
- Collect in New Layer is greyed out. New Layer is not; it puts the layer among the top layers as always.

## Keys

They work while the tree has the focus and no name is being edited. Each runs an action. "Selected" means selected and showing (*Search*).

| key | action |
|---|---|
| Delete, Backspace | `delete_layer_selection`, unless every top layer is selected. Also with nothing selected, when the action does nothing |
| F2 | `rename_element` with the first selected row |
| Enter | the same, only with exactly one row selected |
| Ctrl+A | `layers_select_all` |
| arrows | `layers_nav_up`, `_down`, `_right`, `_left` |
| Escape | `cancel_rename` while renaming, else `exit_isolation_mode` |

Each needs exactly the modifiers given: Shift with an arrow does nothing. Escape first ends a drag that is under way, and Cmd counts as Ctrl.

**Select all** takes all shown rows from the top of the panel down; what is in collapsed containers is left out, and in isolation only what the container holds counts.

**Arrows** start from the last member of the row selection and select one row alone, as a plain click does.

- **Up, Down:** the row above or below among the shown ones. At the end nothing happens. Without a selection Up takes the last row and Down the first.
- **Right:** unfolds a collapsed container; on an unfolded one goes to its first row, its topmost child; on a leaf or an empty container nothing.
- **Left:** folds an unfolded container; on a folded one or a leaf goes to the container above; on a folded top layer nothing.
- When the last selected row is itself hidden in a collapsed container, the arrows do nothing.

## The commands

The panel's menu has these. All but the two for isolation are one undo step. The selected rows are here always those that are showing (*Search*). Items that are greyed out cannot be picked; "can be used" says when they are not.

| command | can be used | result |
|---|---|---|
| New Layer… | always | see below. **No dialog opens**, in spite of the dots |
| New Group | one row or more, all in the same container, no top layers | see below |
| Duplicate | something is selected | see below |
| Delete Selection | something is selected, but not every top layer | see below |
| Delete Hidden Layers | a layer is hidden, and not every top layer is | see below |
| Options for Layer… | a layer is among the selected rows | opens the Layer Options dialog for the topmost of them; no undo step until OK |
| Hide / Show All Layers | always | if any top layer is not hidden, all are hidden; else all are set to preview. Which of them were in outline is forgotten |
| Outline / Preview All Layers | always | if any top layer is in preview, all are set to outline, hidden ones too; else all to preview |
| Lock / Unlock All Layers | always | if any top layer is unlocked, all are locked; else all are unlocked |
| Enter, Exit Isolation Mode | see above | no undo step |
| Flatten Artwork | a group is among the selected rows | see below |
| Collect in New Layer | something is selected, nothing is isolated | see below |

The three "All" commands write only on the top layers, not on what they hold, and not on a group that stands among the top layers. Each has the label of what it will do; but the label also looks at a group among the top layers, so with such a group shown and all layers hidden it says Hide All Layers, and the layers are shown.

**The context menu** has Options for Layer… (only on a layer; it opens the Layer Options dialog for the clicked row), Duplicate, Delete Selection, Enter Isolation Mode for the row that was clicked (while anything is isolated, Exit Isolation Mode instead), Flatten Artwork and Collect in New Layer.

**Three buttons** under the list are New Layer, New Group and Delete Selection. They do what the menu items do and are greyed out when those are. They stay in place when the list scrolls.

### New layer

An empty layer, unlocked, shown, without a colour. Its name is `Layer n` with the smallest n from 1 that no top layer's name has. It goes directly above the *topmost* top layer among the selected rows; rows that are not top layers do not count. Without one it goes on top of all. `active_document.new_layer_insert_index` is this place. The new layer becomes the target layer, so what is drawn next goes into it, and its row becomes the only selected one. One undo takes the layer away and brings the old target layer back.

*Example.* Three layers, the first and the third selected: the new one gets the index 3.

### New group

The elements are put into a nameless group in the order of the document, whatever the order of the row selection. It stands at the place of the topmost of them. *Example.* A layer holds a to f from below, and b and e are grouped: a, c, d, the group, f. Afterwards the row selection holds the same elements, now inside the group.

By the action itself, without the menu's guard, rows of different containers can be grouped too: the group then stands where the topmost of all stood, in its container. Even top layers can; the group then stands among the top layers.

### Duplicating

Every selected element gets a copy directly above it, with the same name and everything in it but without ids. A selected row that stands in another selected one is copied with it, and not once more. The row selection and the selection of elements stay with the originals. A duplicated layer is a new top layer.

Which rows are copied does not depend on the order in which they were selected. *Example.* A layer holds a, G, e, and a and e are selected: a, a, G, e, e.

### Deleting

Exactly the selected elements go, whatever the order in which their rows were selected.

- A container goes with all it holds. A selected row inside another selected one makes no difference.
- When elements elsewhere refer by id to what would go, the panel asks first (DIALOGS.md, *Questions before something is lost*). Delete then does the same; Cancel changes nothing.
- Afterwards the row selection is empty. The menu item and the key are off when all top layers are selected, so that one layer always stays. Deleting the last element of a layer leaves the empty layer.
- Elements that go also leave the selection of elements, and the others in it stay selected at their new paths.

**Delete Hidden Layers** deletes every layer whose own eye is closed, at any depth, with all it holds, whatever rows are selected and whatever a search or a filter leaves out. Hidden groups and other elements stay, and so does a layer that is hidden only by the layer it stands in, unless that one goes. It asks as above when instances would lose their original. The row selection keeps the rows that are still there.

### Collect in New Layer

A new layer, named as above (the names are counted before anything moves), is put on top of all, and the selected elements move into it, in the order of the document. Of a container and a member of it only the container is moved. Selected layers are moved in as nested layers. Layers that become empty stay. The row selection and the selection of elements follow the elements.

### Flatten Artwork

Each selected **group** is dissolved: its children take its place, in their order. **Only this one level:** groups inside it stay, unless they are selected too. If a group and a group in it are both selected, both are dissolved, whichever was selected first. Selected layers and leaves are not changed, not even the groups in a selected layer. The group's transform goes over to the children; what becomes of its opacity, mode and mask, and that jas says what is lost, is told in EDITING.md, *Ungrouping* (not so yet: they are lost without a word). A locked group stays (not so yet: EDITING.md, *Locked elements*). Afterwards the row selection is empty. If no group was selected there is no undo step.

## Dragging rows

- **Begin.** The main button is pressed on a row that is not being renamed, and the pointer leaves that row. The selected rows are dragged; a row that was not selected becomes the only selected one first.
- **Where it lands** goes by the row under the pointer and the height in it: EDITING.md, *Dropping rows in the Layers panel*. A search or a filter that is on refuses every drop.
- **Marks.** Before a row: a line of 2 px at its upper edge. After it: at the lower edge of the last shown row that belongs to it. The line begins 40 px from the left, after the eye and the lock, plus 16 px for each level. Into a container: an outline of 2 px round its row. Where the drop is refused nothing is drawn, and the pointer shows `not-allowed`.
- **Unfolding.** After the pointer has rested for 500 ms on the middle of a collapsed container, the container unfolds.
- **Let go:** the elements move as by `move_elements`, one undo step, none when nothing moves. The moved rows stay selected, and the selection of elements keeps its elements. Escape, or letting go outside the tree, ends the drag without a change.

## When the canvas selection changes

All collapsed containers above every newly selected element are unfolded, and the tree scrolls to the first selected one. A selected container that is itself collapsed stays so.

## Where the YAML says something else

| the YAML | jas |
|---|---|
| New Layer… opens the Layer Options dialog | the layer is made at once |
| new layers take the next of nine colours, `next_layer_color_index` counts them | they have no colour; the count is not used |
| Flatten Artwork dissolves groups at every depth | one level of the selected groups |
| a selected row has the colour `selection` of the theme | one blue in every appearance |
| a search looks into collapsed containers and unfolds them | it does not |
| the row selection is bound to the isolated container | it is not |
| isolation dims to 10 per cent | to 15 per cent |
| the visibility before isolation comes back on leaving | nothing is kept |
| New Group is then the selected row | its members stay the selected rows |
| a thumbnail shows hidden and outlined elements as in preview | hidden ones are blank (CANVAS.md) |
| a container's eye applies to all in it | nothing is written on them; it is in force through the container |
| New Layer is disabled in isolation | it is not |
