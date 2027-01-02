# Live elements

A live element stores how a drawing is made, not the drawing itself: jas works it out again whenever it is needed. This page gives, for each of the five kinds, what it shows, whose paint it wears, how it is made and taken apart, and what happens when something it needs is missing. It leans on DOCUMENT.md for boxes, ids, control points and moving, on BOOLEAN.md for the boolean operations themselves, and on CANVAS.md for painting.

| `kind` | made by | what it shows |
|---|---|---|
| `compound_shape` | Make Compound Shape, Alt+click on a shape mode | its operands, joined by one boolean operation |
| `reference` | Make Instance, New Symbol, Place Instance | another element, its original |
| `generated` | the Concepts panel | a figure computed from a few numbers |
| `transformed` | the Scale tool and dialog | its one child under a matrix |
| `recorded` | nothing on the screen; it arrives in files | what a recipe makes out of other elements |

All five have the common fields of every element, and all but `transformed` can have a `fill` and a `stroke` of their own. None has a gradient, a brush or width points of its own. Compound shapes, generated and recorded elements are filled by the even-odd rule and stroked along each closed ring, never with arrowheads.

## From an element to its outline

Compound shapes, recorded elements, the boolean operations and the hit tests of live elements need an element as an area. Its **outline** is a list of closed rings. A ring is a chain of sides, each straight or one cubic curve; where two sides meet is an anchor.

- **rect:** its four corners, clockwise from the top left. With one of the radii 0 it looks like that too, and has these four anchors. **With round corners, both radii above 0,** eight anchors: each corner is a quarter of an ellipse, one cubic curve, with the radii and the factor of CANVAS.md, *One element*. Where two anchors fall on each other, because a radius is half a side, they are one.
- **polygon, polyline:** the points, joined by straight sides; a polyline is closed from its last point to its first. Read by the nonzero rule, as they are painted.
- **ellipse:** four cubic curves between its top, right, bottom and left, with handles of 0.5522847498307933 of the radius. It has no area without two positive radii.
- **path:** each piece as a ring, closed by a straight side where it is open; what follows a `Z` without an `M` is a new piece, which begins where the closed one began. `C` is a curve, `Q` the cubic curve that is the same curve; `S`, `T` and `A` count as straight lines to their ends, as they are painted. The rings are read by the path's `fill_rule`.
- **text on a path:** the outline of its path, read even-odd. **line, text:** nothing.
- **group, layer:** the union of the children, each under its own transform (BOOLEAN.md). One child alone gives its own outline unchanged; none gives nothing.
- **live element:** what it shows; a reference to something needs the document, see each kind.

Sides without length do not count. Whatever is worked out is cut and joined as BOOLEAN.md says, *Where the new outline runs* and *How near is touching*: its curves are curves, and its rings are read by the even-odd rule.

*Example.* A compound of one ellipse with radii 50 and 20 about 0, 0 has four curves and the box −50, −20, 100, 40.

## Compound shapes

The operands are the `children`, the undermost first. Each gives its outline, put under its own transform; then:

| `operation` | result |
|---|---|
| `union`, `intersection`, `exclude` | what the operation of that name makes of them all at once (BOOLEAN.md) |
| `subtract_front` | the union of the others, less the topmost operand. The anchors of all of them, the topmost too, stay as in a result of several operands |

One operand gives itself; none gives nothing. An operand that gives nothing takes part as an empty area, and so does one that reaches too far for a boolean operation (BOOLEAN.md, *Which elements take part*). **Inside a compound shape there are no lines:** an open path or polyline without a fill counts as closed by a straight side, and a `line` or a `text` gives nothing. A text on a path gives the outline of its path. (The panel puts none of these in by themselves: BOOLEAN.md, *Compound shapes from the panel*.)

**A drawing made by an older jas** has the compound shape as it was stored, so it is worked out by these rules as soon as it is opened: curves are true curves, and round corners are there. Nothing is asked and nothing in the file changes.

**Paint.** The result is painted with the compound's own `fill` and `stroke`. The paint, opacity, mode, visibility and mask of the operands do not show. The compound's transform, opacity and mask apply to the result.

**Operands are inside.** They have no tree path and cannot be selected one by one. But their ids can be the target of a reference: **when an original becomes an operand, its instances go on showing it,** with its own paint, as it was drawn. They follow it when the compound shape is moved, and undo, saving and opening change nothing about it. When both an original and its instance are operands, both take part in the result.

*Example.* The rect 100, 100, 100, 80 has an instance with the transform {1, 0, 0, 1, 0, 250}. Joined with another shape by Make, it leaves the instance's box at 100, 350, 100, 80. The compound moved by (30, 0), the instance is at 130.

**Make** needs two or more selected elements with the same parent that can go in (BOOLEAN.md), else it does nothing. They leave the drawing and become the operands, unchanged; the compound stands where the undermost of them stood and is selected, with what was selected and did not go in. It takes the fill, stroke and mode of the topmost operand, and its opacity. When the topmost is a group, fill and stroke are those of its first leaf that has an area here, so not of a `text` or a `line` that lies below it, but also of an open path, a text on a path or a locked shape, which count in a compound; the opacity is the product of the opacities from the group down to that leaf. The compound has no name, id, mask or transform.

**Release** and **Expand** reach every compound shape in the selection, also through selected groups and layers.

**Inside a transformed element,** where the compound shape is selected as `[…, 0]`, the transformed element stays with its matrix and its looks, and what comes out keeps its size and its place. It has room for one child: a single element takes the compound's place there, and several stand there in a plain group, `[…, 0, 0]`, `[…, 0, 1]` and so on. When nothing comes out, the transformed element goes too, with every transformed element right around it.

**Release** puts the operands back in the compound's place, in their order. The compound's transform is composed outside each operand's own. Its opacity is handed on to them where that is exact, and what is lost of its look is told, as by Ungroup (not so yet: EDITING.md, *Ungrouping*). Each keeps its own paint, id and name; the compound's paint, name and id are gone. All operands become selected.

**Expand** replaces the compound by one element that looks the same: its outline as it is shown, with instances among the operands followed to their originals. BOOLEAN.md, *The type of a result*, says which type it has: one ring of straight sides becomes a polygon, a path is made of the rest, with a hole staying a hole, and a result that is just one of its operands' leaves is of that leaf's type. The element has the compound's fill, stroke and common fields, its name, id and transform too, so instances of the compound go on showing it. The operands are gone, and an instance of one of them shows nothing. Afterwards the elements that have taken the place of compounds are selected and nothing else: a text that was selected beside one falls out, as by Ungroup. Without a compound that can be expanded nothing changes, the selection neither; so it is with Release. A compound whose result is empty is removed, and nothing takes its place.

*Example.* An `exclude` of the rects 0, 0, 12, 12 and 6, 0, 12, 12, expanded, gives one path of two pieces, one from x = 0 to 6, one from x = 12 to 18.

## References: instances of an original

A reference has a `target`, the id of its **original**, and may have an `instance_transform`. The original is a master or any element that an id can find (DOCUMENT.md, *Ids*).

**What it shows.** The original with everything it wears: its transform, opacity, mode and mask. Around it comes the `instance_transform`, around that the reference's own `transform`, its opacity, mode and mask. So a point of the original goes through: original's transform, `instance_transform`, reference's transform, then the containers above the reference. The containers above the original do not count.

The original's own `visibility` and `locked` are not looked at: an instance of a hidden original is seen. The reference's own count as for any element.

**Paint.** Without paint of its own the instance looks like the original. When it has a `fill`, that fill takes the place of the fill of every leaf in the original, through groups and transformed elements, and the leaf's fill gradient is not used; the same for `stroke`. Giving paint to a selected instance sets its own and never changes the original.

**Missing or circular.** When no element has the target's id, the instance shows nothing: it has no box, no control points and cannot be hit. It stays in the document, is moved and transformed like any other through its tree path, and shows again as soon as the id is there. When an original contains, through any number of steps, a reference back to itself, the reference met inside itself shows nothing; the rest is shown.

*Example.* A master rect 5, 6, 7 by 8 with the transform {1,0,0,1,3,0}; a reference with `instance_transform` {2,0,0,2,0,0} and `transform` {1,0,0,1,100,0}. Its evaluated box is 116, 12, 14, 16.

### Making them

- **Make Instance** needs exactly one element, selected whole. The original gets an id if it had none. The reference goes to the top of the active layer with the transform {1, 0, 0, 1, 24, 24} and becomes the selection. It is one undo step.
- **`create_reference`** does the same without the offset: `target_id` is used only when the element has no id yet. A path that leads nowhere changes nothing.
- **`set_instance_transform`** sets the field on a reference; on any other element it does nothing.

### Moving an original and its copies

A copy follows its original by itself. When an original and its live copies are moved together, each copy's transform is corrected so that everything travels exactly by the move and not twice: from its e and f is taken the linear part of (reference's `transform` · `instance_transform`) applied to the original's move, as it is in the original's parent. A transform that comes out as the identity becomes null.

- Selected whole, or with every control point, counts; an original of which only some points move does not. What lies in a selected group or layer, and an operand of a selected compound shape, moves along and counts. So does an instance that is the child of a selected transformed element or an operand of a selected compound shape: it is itself corrected.
- **An original that is not moved but shows something that is:** when it is an instance, or a transformed element around one, what it shows travels by the linear part of all its own transforms applied to the move of what it refers to, and that is taken as the original's move. So on through any number of instances. It is not followed into groups.
- **Only moving is corrected.** Scaled, turned or sheared together, both are changed, and the copy shows the change twice.

*Example.* A rect, a plain copy of it and a copy with the transform {2, 0, 0, 2, 0, 0}, all moved by (10, 0): the rect moves by 10, the plain copy keeps no transform, and the other gets e = −10. Had the first copy {2, 0, 0, 2, 0, 0} and not been selected, a plain copy of that copy, moved with the rect, would get e = 10 − 20 = −10.

## Symbols and masters

A **master** is an element in the document's `symbols`; it is not on the canvas. Masters are kept in the order they were made; **in a document as JSON and in a file they stand sorted by id**, by code points, those without an id first. Its name in the Symbols panel is its `name`, else `Symbol` and its place from 1. Its use count is the number of elements that refer to it.

| action or operation | what happens |
|---|---|
| New Symbol, `make_symbol` | Needs one element, selected whole. It becomes a master, with its transform and all it wears; an id it had stays its id, else it gets `master_id`. In its place, at the same path, stands a plain reference with the id `ref_id`. An instance that pointed to the element now points to the master. The selection is left as it is: an entry for the element now names the reference, one for something inside it stays and names nothing. A layer can become a master too; the reference then stands among the layers, and in the saved file in a layer of its own around it. In the Mac app it has that layer from the start, and an entry of the selection for the old layer names the new one. |
| Place Instance | A reference goes to the top of the active layer with the transform {1, 0, 0, 1, 24, 24}, as with Make Instance, so that it does not lie on the one that is there already. It becomes the selection. When the active layer is locked, nothing happens. |
| `place_instance` | The operation adds a plain reference, without a transform, and does not ask whether the layer is locked. It does so even when there is no such master; the reference then shows nothing. |
| `redefine` | The element at `path` takes the master's place under the master's id, and a plain reference with `ref_id` takes the element's place. All instances show the new one. When the master or the path is missing, nothing happens. |
| Redefine Symbol | `redefine` of the panel's master with the one selected element, in one undo step with what keeps the page quiet. Before it the element gets the master's name (none if the master has none) and is moved so that the middle of its evaluated box lies on the middle of the master's, seen in the element's parent; after it the new instance is moved back by as much. Nothing is moved when the element or the master has no box, or when a transform of the element or above it flattens the element. The instance keeps the id the element had, so that what referred to the element shows the instance; without one it gets a new id. When the element shows the master or a part of it, through any number of instances, nothing happens. |
| Duplicate Symbol, `duplicate_symbol` | A copy of the master stands right after it among the masters, with the id `new_id`, the name `name` (none when it is missing or empty) and no other ids in it. When there is no such master, nothing happens. |
| Detach Instance | `detach` of every selected instance, in one undo step; each copy then gets the id its instance had, so that what referred to the instance still shows it. |
| Delete Symbol, `delete_symbol` | The master goes. Its instances stay and show nothing. When it is in use, the panel's action asks first. |
| `detach` | The instance becomes an ordinary drawing, see next. |

### Detaching

`detach` works on a reference that shows something; on anything else it does nothing. The result is a copy of the original without any ids, painted with the reference's own paint, in the reference's place:

- transform = reference's `transform` · `instance_transform` · original's transform;
- opacity = the two multiplied;
- `locked` and `visibility` are the reference's;
- `mode`, mask and `name` are the reference's where it has its own (a mode other than `normal`), else the original's.

One element cannot always wear both looks. A **group** is made instead, holding the original's copy, in two cases: the original's mode is not `normal`, and the reference has a mode other than `normal` or an opacity below 1; or the reference has a mask, and the original has a mode other than `normal`, a mask or a transform, or the reference an `instance_transform`. The group carries the reference's transform, opacity, mode, mask, name, lock and visibility; the copy inside carries the original's own, with its transform under the `instance_transform`; it is `preview` and not locked. A text painted by the reference loses its pieces' own paint of that side, and pieces that then say the same are joined.

*Example.* An original with opacity 0.5 and the transform {1,0,0,1,1,1}, an instance with opacity 0.5, `instance_transform` {2,0,0,2,0,0} and `transform` {1,0,0,1,100,0}. Detached: opacity 0.25, transform {2,0,0,2,102,2}. Had the original the mode `multiply`: a group with opacity 0.5 and {1,0,0,1,100,0}, in it the copy with opacity 0.5 and {2,0,0,2,2,2}.

## Generated elements and concepts

A generated element has a `concept` and `params`. The concept's `generator` in `workspace/concepts/` is evaluated (see SCHEMA.md) with the element's parameters as `param`, and must give a list of points [x, y]. Entries that are not two numbers are left out. The points form **one closed ring**, filled by the even-odd rule: an area that the outline goes round twice stays empty. Fewer than two points, an unknown concept or a generator that fails: the element shows nothing.

`closed: false` in a concept has no effect: a spiral is filled and stroked as a closed ring too.

The figure lies around the origin, the first vertex on the positive x axis, going clockwise on the screen (y grows downward). Where it stands is the element's `transform`.

| concept | parameters (plain values) | points |
|---|---|---|
| `regular_polygon` | `sides` 6, `radius` 50 | for i from 0 while i < `sides`: angle 360·i/`sides`, distance `radius` |
| `star` | `points` 5, `outer` 50, `inner` 20 | 2·`points` of them, 180/`points` degrees apart, even ones at `outer`, odd ones at `inner` |
| `gear` | `teeth` 12, `outer` 50, `root` 38 | four for each tooth t, step = 360/`teeth`: (t·step, `root`), (t·step, `outer`), (t·step + step/2, `outer`), (t·step + step/2, `root`) |
| `spiral` | `steps` 64, `angle_step` 30, `r0` 5, `growth` 2 | for each i < `steps`: angle `angle_step`·i, distance `r0` + `growth`·i |

**Plain values are only for placing.** A parameter that is missing in the element is not filled in: a `regular_polygon` without parameters shows nothing. Nor are `min`, `max` and `constraints` enforced; a broken constraint is only shown in the panel, and the figure is drawn as the numbers say. With `sides` 2.5 it has three points, at 0, 144 and 288 degrees.

*Example.* The star with its plain values has the evaluated box −40.450850, −47.552826, 90.450850, 95.105652; the spiral −113, −119, 238, 250.

**Paint.** Its own `fill` and `stroke`. A placed instance has neither, until a person gives it one.

### What the Concepts panel does

- **Place Instance** puts a new element with the concept's plain values, a new id and no transform at the top of the active layer and selects it.
- **Setting a parameter** needs exactly one selected element, a generated one. The value must be a finite number or a decimal number as text; anything else does nothing. It is stored as given, also outside `min` and `max`.
- **An operation button** evaluates the operation's `set` expressions, all over the parameters as they were, and stores those that give a number different from the present one. If none does (Remove Side on a triangle, Remove Tooth at three teeth) nothing changes and there is no undo step, although the gear's description promises one.
- **Promote to Concept** needs exactly one selected polygon or polyline. Its transform is applied to its points, then the `fitter` of each concept that has one is tried, in the order of the concepts' ids. A fitter's answer counts when it has at least k + 3 numbers: the k parameters, then cx, cy and the rotation in degrees. The first that counts wins. The element is replaced by a generated one with the same id, name, paint and other common fields and with the transform {cos, sin, −sin, cos, cx, cy} of the rotation. A gradient or a brush is lost. Without a match nothing happens. Only `regular_polygon` has a fitter: all points equally far from their mean and all sides equally long.

*Example.* The square polygon (0,0) (12,0) (12,12) (0,12) with the transform {2, 0, 0, 2, 0, 0} becomes `sides` 4, `radius` 16.970563, with the transform {−0.707107, −0.707107, 0.707107, −0.707107, 12, 12}.

## Transformed elements

A transformed element holds one `child`, a `matrix` and `scale_strokes`. The child is drawn under its own transform, then the matrix, then the wrapper's own transform. The wrapper has no paint; what a person gives it goes to the child, and the panels show the child's.

- **`scale_strokes` true:** the finished drawing of the child is put under the matrix, so a stroke gets thicker, and uneven when the matrix is.
- **`scale_strokes` false:** the matrix changes the coordinates only, and the stroke is drawn on the changed outline with its own width. The child's own transform still acts on the stroke: width, dashes, dash offset and width points are multiplied by √|det| of the child's transform.

### How scaling makes them

Scaling with `wrap` (the Scale tool and dialog) puts each selected element into a wrapper of its own. The scale and its fixed point are the page's; the `matrix` is that scale turned into the coordinates of the element's parent (OP_LOG.md, *Turning, scaling, shearing*), so that the element grows where it is seen. For a selected layer, or whatever else stands directly among the layers, its children are wrapped; a layer inside another is wrapped as a whole. The wrapper takes the child's id; the child has none any more, and keeps all else. The wrapper's other common fields are plain. Entries of the selection become `all`, and their paths name the wrappers. (After `show_all` an element and its child can both be selected: the second path then names the element inside its new wrapper, which is wrapped once more.)

**A second scaling makes no second wrapper.** When the element is a wrapper already, with the same `scale_strokes`, without a linked mask, and its own transform at most a move, the new matrix = scale · wrapper's transform · old matrix, and the wrapper's transform becomes null. Otherwise it is wrapped again. A selected child of a wrapper gets a wrapper of its own inside the old one.

With Scale Corners off, the radii of the rect, or of the rects in the group, are divided by |sx| and |sy|, so that they look the same. This goes through a wrapper only when the scale joins it, and then only through the outermost; rects in other live elements and in masks keep theirs. With a factor 0 nothing is divided. A scale by 1 and 1 (within 10⁻⁹) does nothing and makes no undo step.

*Example.* A rect scaled by 2 and 3 about the origin, twice: one wrapper with the matrix {4, 0, 0, 9, 0, 0}.

### Release Transform

Every transformed element in the selection, also inside selected groups and layers, is replaced by its child, and the drawing stays as it was. The selection stays. When there is nothing to release there is no undo step.

> **Not so yet (bug 69).** An instance of the child, or of something in it, does not stay as it was: from then on it shows the matrix too.

**With `scale_strokes` true** the matrix is composed onto the child's transform. A child that is a transformed element itself stays one, under that transform.

**With `scale_strokes` false** m = matrix · child's transform is worked into the child's numbers, and the child's transform goes. Strokes (width, dashes, dash offset, width points) are multiplied by k = √|det| of the child's transform only.

| child | becomes |
|---|---|
| line, polyline, polygon | the same with each point mapped |
| rect, m without turn or shear | a rect; `rx` · \|a\|, `ry` · \|d\| |
| rect, any other m | a closed path with the corners (or, as soon as one of the radii is above 0, the round corners as cubic curves) mapped, starting at the top left, clockwise |
| ellipse | an ellipse with the mapped centre and the new axes, the longer one as `rx`; a rotation about its centre, told below, becomes its transform, unless it is 0 |
| path | each command mapped; an arc gets new radii and rotation, and the other `sweep` when m mirrors |
| text, text on a path | keeps its letters and its path and takes m as its transform; its stroke is divided by √\|det\| of the matrix alone, so that it looks as before |
| group, layer, compound shape | each child or operand treated in this way |
| transformed, `scale_strokes` false | one wrapper stays, with the matrices composed |
| transformed, `scale_strokes` true | both wrappers go; the inner one's child is mapped by both matrices, and its stroke is also multiplied by √\|det\| of the inner matrix; a lock of the inner wrapper goes to the child |
| reference, recorded, generated | cannot hold it: **the wrapper stays**, and nothing changes. One that lies in a group being released gets a wrapper of its own there. |

**The rotation of the ellipse** is ½ · ( atan2(b − c, a + d) + atan2(b + c, a − d) ), where a and b are those of m times the old `rx`, c and d those of m times the old `ry`, and c and d change their sign when m mirrors. *Example.* `rx` 2, `ry` 1 under {1, 0, 0, 3, 0, 0} becomes `rx` 3, `ry` 2 with a quarter turn.

*Examples.* A 3 pt stroked rect 3, 3, 12 by 12 with the transform {1,0,0,1,6,6} under the matrix {2,0,0,3,0,0}. Released with strokes scaled: the same rect with the transform {2,0,0,3,12,18}. Released without: the rect 18, 27, 24 by 36, no transform, stroke 3. A text on a path with a 2 pt stroke under {2, 0, 0, 3, 1, 1} takes that as its transform, and its stroke becomes 0.816497. The rect 0, 0, 12, 12 under {0.6, 0.8, −0.8, 0.6, 0, 0} becomes the path 0,0 – 7.2,9.6 – −2.4,16.8 – −9.6,7.2.

**What the child takes over.** The wrapper's own transform is composed outside. Opacities are multiplied; the lower visibility counts; the wrapper's mode is taken if the child's is `normal`; its id if the child has none (after scaling this is always so, and instances keep their original). The wrapper's name and lock end. A **group** with the wrapper's looks and transform is put around the child when the wrapper has a mask, or when the child has a mode other than `normal` and the wrapper has one too or an opacity below 1.

**Masks inside.** With `scale_strokes` true a linked mask stays as it is, and an unlinked one gets the matrix composed outside its `unlink_transform`. With false the mask's subtree is worked by the table too: an unlinked one with matrix · `unlink_transform`, which then becomes null; a linked one with m, but for a text or a text on a path, whose linked mask stays.

## Recorded elements

A recorded element has `inputs`, a list of ids, and `ops`, a recipe. jas takes the inputs with their own transforms and runs the operations in order:

| `op` | `params` | effect |
|---|---|---|
| `copy` | `from` (ids), `dx`, `dy` | Each named element is copied and moved. The copies are named `$0`, `$1`, … in the order they are made, through the whole recipe; a name not found makes no copy and uses no number. **Each copy becomes part of the result.** |
| `translate` | `ids`, `dx`, `dy` | Moves the named inputs or copies. The originals in the document stay. |

Any other operation is skipped. The result is the union of all copies, each under its transform, with their curves; the inputs themselves are not in it. It is painted with the recorded element's own `fill` and `stroke`, under its own transform. When one input is missing, or the element depends on itself, it shows nothing. A reference inside an input counts as nothing.

> **Not so yet (bug 68).** When the element stands inside its own input, and an instance shows that input, the outline depends on which of the two is worked out first.

*Example.* The input `m` is the rect 5, 6, 7 by 8 with the transform {2,0,0,2,0,0}. The recipe: `copy` from `m` by (20, 0), `translate` `$0` by (0, 5), `copy` from `$0` by (10, 0). The evaluated box is 30, 17, 24, 16.

## What depends on what

A reference depends on its target, a recorded element on its inputs. jas looks for such elements everywhere: in containers, in the child of a transformed element, among the operands of compound shapes, in masks and in masters.

**Orphans** of a deletion are the elements that depend on an id in the deleted elements (at any depth, operands of compound shapes too) and are not deleted themselves. Their number is `active_document.selection_orphan_count` for the selection, and `active_document.layers_panel_selection_orphan_count` for those rows chosen in the Layers panel that its search and filter leave showing. An original deleted together with all its instances asks nothing.

**An original never goes without a word.** The orphans stay and show nothing until the original is there again. They are never turned to another element, a part or a joined shape for example.

**A command that takes an original away asks first,** and nothing has happened yet while the question stands (DIALOGS.md, *Questions before something is lost*). Such commands are Delete, Cut, deleting a master, the boolean operations, and Ungroup when the group itself has instances.

> **Not so yet (ruled 2026-07-27).** Only Delete, Cut and deleting a master ask. After a Union of an original with another shape, or an Ungroup of an original group, its instances show nothing, and no question was asked.

**A drag that takes an original away goes on,** for a question in the middle of it could not be answered. When it has ended jas gives one notice for the whole undo step, which does not stop the work. Such drags are those of the path eraser that cut an original in parts or erase it, and those of the blob brush that join blobs.

> **Not so yet (ruled 2026-07-27).** Neither tool says anything. The instances show nothing from then on.

**The orphans can be found:** the edit leaves them selected. Their rows in the Layers panel look like those of any other instance.

> **Not so yet (ruled 2026-07-27).** They are not selected, not after Delete either.

`active_document.symbol_usage` gives the use count for each master's id. Copies of an instance refer to the same original; copying an original does not touch its instances, because the copy has no id.
