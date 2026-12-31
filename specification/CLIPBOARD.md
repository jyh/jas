# Copy, cut and paste

This page says what Copy and Cut put on the system's clipboard, and what the three Paste commands and the operation `paste` make of what they find there. It leans on `workspace/actions.yaml`, which describes the commands for the person, on EDITING.md (*Keeping the place on the page*), LIVE.md (originals and instances) and SVG_WRITING.md for the form of the file. Text that is copied while one types is in TYPING.md.

## What Copy puts out

Copy writes **one SVG drawing as text**, in the form jas saves. With nothing selected there is nothing to copy, and the clipboard keeps what it has. Copy changes nothing in the document and makes no undo step.

The drawing holds one layer without a name, and in it a copy of each selected element:

- **In the order of the selection**, not of the document. What was selected first lies undermost after pasting.
- Whole, also when only some points were selected. A group goes with all its members, a selected layer as a layer inside the unnamed one.
- With name, id, lock, visibility, mask and paint as they are. (An id that would stand twice, because an original below holds an element that is also copied itself, stays only on the copied element.)
- **At its place on the page.** The transforms of the containers it is taken out of are composed into its own (EDITING.md). The child of a transformed element takes the wrapper's matrix along. When an instance is copied together with its original, its transform is corrected as EDITING.md tells for elements that moved in the tree, so that it does not wear the original's old surroundings twice: a rect and a plain instance of it, both in a layer with {2, 0, 0, 2, 0, 0}, come out as a rect with that transform and an instance with none.

**Originals.** For every instance that is copied, also one in a group, a mask or a transformed element, its original goes along among the drawing's symbols, with its own transform only, unless it is copied itself or lies in something that goes along. What a recorded element needs does not go along. What that one needs in turn goes along too. Originals that are ordinary elements in a layer travel as symbols in the same way. When there are symbols, the document's artboards are written as well; this is how Paste recognises the document it came from.

*Example.* A layer with the transform {2, 0, 0, 2, 0, 0} holds the rects P (no id) and Q (id `a`); another layer holds R (locked) and an instance I of Q. Selected are I, P, R in this order. The clipboard's one layer holds I, P with the transform {2, 0, 0, 2, 0, 0}, and R, still locked; its symbols hold Q, without the transform of its layer.

**Cut** is Copy and Delete in one undo step. When instances that are not cut themselves would lose their original, the dialog `cut_orphan_confirm` is asked first, and until its answer neither the clipboard nor the document has changed.

## What Paste takes the clipboard for

| the clipboard holds | what happens |
|---|---|
| nothing, or empty text | nothing |
| text that begins as a drawing: after blanks `<?xml`, or whose first element after blanks, comments and a document type is `svg`, with any prefix | it is read as a file is (SVG_READING.md) and pasted |
| such text that cannot be read as a drawing | nothing is pasted; the app opens the dialog `open_refused_notice` |
| a drawing without elements | nothing |
| any other text, HTML and blanks alone too | a text element with exactly these letters |

"Nothing" means: no undo step, the same selection, and the row of offsets (below) does not go on. While a text is being edited, Paste goes into the text instead.

**Plain text** becomes one point text: `sans-serif`, size 16, normal, with a black fill and no stroke. `x` is the offset, and the baseline of its first line lies at the offset + 16, one line below the place; so `y`, the top, is the offset + 3.2. Every line end (CR LF, CR, VT, FF, NEL, LS, PS) becomes LF.

`paste` with `svg` treats that string in the same way, except that a string that is no drawing pastes nothing.

## Where it lands

**The layer.** Plain Paste and Paste in Place put everything on top of the active layer, in the order of the drawing. If this layer is locked, **nothing at all is pasted**; the operation is then refused with `LockedTarget` (OP_LOG.md). A hidden layer takes it. Without any layer nothing is pasted.

**The offset** is added to the place on the page. Paste and Paste, Preserving Layers use 24, Paste in Place 0, both to the right and down. First every pasted element is moved by it (DOCUMENT.md, *Moving an element*); then its place is kept against the transform of the layer it goes into. So in a layer that is scaled by 2 and moved right by 3, a rect without transform gets {0.5, 0, 0, 0.5, −1.5, 0}. What is no more than a rest of the clipboard's rounding (SVG_WRITING.md) is dropped: a transform that would move the element by at most 0.0001 pt on the page, and do nothing else, is not given. An instance whose original is not pasted with it gets a transform even when the offset is 0: {1, 0, 0, 1, 0, 0}, not null.

**The row of offsets.** The Nth paste of the same clipboard text lands at N times the offset. The count belongs to the document and compares the whole text:

- Another text begins again at 1, also when it is the older text once more.
- Plain Paste and Paste, Preserving Layers share the count.
- A paste with offset 0 neither counts nor begins anew.
- The count multiplies the offset that is given now: `x` pasted with 10, then with 5, lands at 10 and at 10.
- Undo takes the count back with the document.

**Afterwards** the pasted elements are the selection, whole, in the order in which they were read, also when they went to several layers. The active layer stays the same. It is one undo step.

## The drawing's own layers

A top layer of the pasted drawing is not a thing of its own; its children go into the target. Its lock and its visibility are lost: what was in a hidden or locked layer comes out visible and free. Layers inside layers stay layers.

**A layer that has a look of its own comes as a group** instead: when it has a transform other than the identity, an opacity other than 1, a mode other than `normal`, a mask, `isolated_blending` or `knockout_group`, or when something in the drawing refers to its id. The group takes over these, the name, the id **and the visibility**, but not the lock and the `color`: a hidden layer of opacity 0.5 becomes a hidden group. Empty layers are left out, with a look too; layers inside layers stay even when empty.

**Paste, Preserving Layers** (`preserve_layers` true) looks at each top layer of the drawing:

| layer in the drawing | target |
|---|---|
| has a name, and the document has a top layer of that name, not locked | that layer, on top, even if it is hidden. Of several with the name the first (undermost) counts |
| has a name, and the first of that name is locked | the name with " 2", " 3" and so on: the first that is not locked, or that does not exist yet and is then made |
| has a name that the document has not | a new layer of this name on top of all layers |
| has no name | the active layer. **If that is locked, nothing at all is pasted**, into the named layers neither, and the operation is refused with `LockedTarget` |

A new layer takes only the name: it is visible, open, without transform. Two layers of the drawing with the same name go into the same target. A layer with a look comes as a group here too, inside the target of its name. What jas copied itself has only the unnamed layer, so for it this command does what plain Paste does; so it does for plain text.

*Example.* The document has the layers A (active), Sky (locked) and Sky 2 (locked). Pasting a drawing with a layer Sky twice makes one new layer, Sky 3, with both copies in it.

## Ids

No id stands twice after a paste, and nothing that referred to a pasted element loses it:

- **A free id is kept.** So an element that was cut and pasted is found again by its instances.
- **A taken id gets a number.** If it ends in `-` and one to six digits, these are cut off and count as its number n; else n is 1. The new id is the rest, `-`, and the first number from n + 1 on (at least 2) whose id is free in the document and in what is being pasted, the new ids given before included. The pasted elements get theirs in the order of the drawing, a group before its members.
- References, recorded elements and masks in the pasted drawing follow the new ids. The id of an empty layer that is left out is numbered too, so an instance of it then points to an id that nothing bears.

*Examples.* `logo` becomes `logo-2`; if that is taken too, `logo-3`. With `logo` and `logo-2` in the document, pasting `logo`, `logo-2` and `logo-3` gives `logo-4`, `logo-5` and `logo-3`. `a-7` becomes `a-8`, whether or not `a-2` is free. `c-0` becomes `c-2`. `part-0000001`, with seven digits, is an id without a number and would become `part-0000001-2`.

## Instances and their originals

**Original and instance pasted together** stay together: the new instance shows the new original, and both travel by the offset once, however deep in pasted groups either lies (LIVE.md, *Moving an original and its copies*).

**An original that came among the symbols** is only looked at when a pasted instance needs it, directly or through another original. Others are left out. Then:

1. If the document has no such id, the original is added at the end of the document's `symbols` under its id.
2. If the document has an element or a master with that id, and it is **the same one**, the instance refers to it and nothing is added. The same it is when the drawing and the document have an artboard with the same id (then the drawing comes from this document, and the original counts as it is now, even if it was changed since); or when both are equal in everything they hold, what they refer to included.
3. Else the original is added to `symbols` with a new number, and the pasted instances refer to that.

The comparison takes place after the drawing was read, so a length that the file's four decimals have changed (1 pt is written 1.3333 and read as 0.999975) makes two originals different.

*Example.* The clipboard holds an instance of `m`, a rect 3 by 3. In a document from elsewhere where `m` is a rect 8 by 8, there is afterwards a second master `m-2`, 3 by 3, and the instance has the target `m-2`.

An instance whose original is neither in the drawing nor in the document stays, and shows nothing.

## Related commands

**Duplicate** in the Layers panel, Alt+drag and `copy_selection` do not use the clipboard. Their copies have no ids at all, and their instances go on showing the old originals (EDITING.md).
