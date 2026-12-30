# Selecting

This page says what a click, a marquee, a lasso and Select All take, in which order the selection stands, and what each edit leaves selected. It leans on DOCUMENT.md for tree paths, control points, boxes and the selection as data, on LIVE.md for what live elements show, and on OP_LOG.md for the parameters and refusals of the verbs. How a tool turns pixels into points, and what it does with what it finds, is in TOOLS.md.

## What a click takes

A click looks for the topmost element under a point of the page. jas goes through the top layers from the topmost down, and in each layer through its direct children from the topmost down. **The answer is a direct child of a layer.** The first child that is hit is taken.

- A group is hit where one of its leaves is hit, at any depth, and the whole group is the answer. A gap between its leaves is no hit; the click goes on to what lies below.
- A layer inside a layer is treated like a group and is taken whole.
- **Locked and invisible elements let the click through**, whether the lock or the hiding is their own or comes from above. A locked leaf in an unlocked group does not make the group hit; its unlocked neighbours do. Nothing in a locked layer is hit.
- Masks are not looked at: a part that a mask hides is hit all the same. Neither opacity nor mode matters.

Some tools ask deeper: `hit_test_deep` (TOOLS.md, *What an expression sees*) goes down through groups and nested layers and gives the leaf itself. A transformed element, a compound shape, an instance, a generated or recorded element is one leaf: it does not look inside it.

### What counts as painted

A leaf is hit in its **inside** when it has a fill, and on its **outline** when it has a stroke. With neither it is never hit. Only the presence counts, not the opacity: a fill of opacity 0 is hit. A `fill_gradient` counts as a fill. A `stroke_gradient` without a `stroke` does not count as a stroke.

**Inside.** The point is brought into the element's own coordinates through the inverse of its whole frame (its transform and all above it). An element whose frame has no inverse is not hit. There is no tolerance around a fill. All edges of a rect, an ellipse and a text box belong to the inside. **For every shape judged by its rings, a point exactly on a left or upper edge is in, one exactly on a right or lower edge is out:** the polygon 0,0 10,0 10,10 0,10 without a stroke is hit at 0, 5 and 5, 0, not at 10, 5 and 5, 10; the rect of the same size is hit at all four.

| type | inside |
|---|---|
| rect | `x` ≤ px ≤ `x` + `width`, the same for y; rounded corners are ignored |
| ellipse | ((px − `cx`)/`rx`)² + ((py − `cy`)/`ry`)² ≤ 1; nothing when a radius is 0 or less |
| polygon, polyline | the points as a closed ring, by the nonzero rule |
| path | each piece closed from its end to its start, by the path's `fill_rule`; a piece with fewer than three points does not count |
| compound, recorded, generated | its outline (LIVE.md), curves as in *Outline* below or finer, by the even-odd rule, so a hole is not hit |
| text, text on a path | the painted box, edges included, whatever paint the text has, none too |
| line | nothing |

**Outline.** Take the element's outline as straight pieces: `C` and `Q` in 20 equal steps of t; `S`, `T` and `A` as one straight piece to their end; an ellipse as 64 points at the angles 360°·i/64. A closed shape and a `Z` add the closing piece; what follows a `Z` without an `M` begins where the closed piece began. A piece of a single point is that point. Around it lies a band that reaches to both sides, measured in the element's own coordinates:

- half the stroke's width for a stroke with `align` `center`, and for every open shape;
- **the whole width, on both sides**, for a closed shape with `inside` or `outside`. A path is closed when each of its pieces ends where it began, with or without a `Z`; lines and polylines never are.

The band is carried through the element's whole frame to the page. The outline is hit when the point lies in the band or **at most 3 pixels of the screen from it**, at every zoom: that is 3 points of the page at a zoom of 1, and 0.75 at a zoom of 4. Dashes, arrowheads, width points and brushes make no difference.

*Examples*, at a zoom of 1. The rect 0, 0, 40 by 40 without fill, with a 4 pt stroke: at y = 20 it is hit up to x = 45, not at 45.1. With `align` `inside` or `outside` it is hit from x = 33 to 47. The rect 0, 0, 10 by 10 with a 2 pt stroke and the transform {4, 0, 0, 1, 0, 0}: to the right up to x = 47 (40 + 4·1 + 3), below up to y = 14.

**Elements in outline mode.** When the effective visibility is `outline`, a shape is hit only within 3 pixels of the screen of its bare outline, whether or not it has any paint, and never in its inside. So a click in the inside selects nothing (not so yet: bug 48, in TOOLS.md, *Selection*). Texts are hit by their box as always.

**Live elements.** An instance is tested as its original looks, at the instance's place, with the instance's own fill or stroke where it has one. The lock and the visibility of the original do not count. A transformed element is tested as its child under the matrix; when the child itself is locked or invisible, the wrapper is not hit. With `scale_strokes` true the band goes through the matrix like the rest, and nothing is hit when the matrix has no inverse. With `scale_strokes` false the click meets the shape that Release Transform would leave (LIVE.md): the stroke has its own width around the mapped outline, and a rounded rect that is turned has its round corners also for the click. A live element that shows nothing is never hit. Members of an original group that are themselves locked or invisible are not hit.

### Inside one container

While a person works inside a group, a click asks only the direct children of that container, topmost first, and takes one of them; a group among them is taken whole. This is `hit_test` with a third argument `root`, the path of the container. The result is `root` followed by the child's index. A `root` of `[]` counts as none: the whole document is asked. The result is null when `root` leads to nothing, to a leaf or to a transformed element, or is itself locked or invisible, on its own or from above.

## The verbs that name an element

- **`select_element`** acts like a click on that element. When its direct parent is a group, that group is selected instead, one level up and no further: `[0, 2, 1, 0]` in a group in a group selects `[0, 2, 1]`. Any other element, layers too, is selected itself. When it is effectively locked or invisible nothing happens and the old selection stays.
- **`select_path`** selects exactly this element, whole, locked and hidden ones too.
- **`add_to_selection`** puts the element at the end of the selection. Selected already, or covered by a selected ancestor: nothing happens. When it contains selected elements, those fall out.
- **Shift+click** takes the clicked element out when it has an entry, whole or partial, and else adds it as `add_to_selection` does.
- **`select_by_ids`** selects in the order of the document, not of the ids. What is locked, itself or by a group or layer that it stands in, is passed over, and so are the id of a top layer and an id that nothing has. Hidden elements are taken. `move_by_ids` and `copy_by_ids` find their elements in the same way.

## Select All

Select All takes the direct children of every top layer that are neither effectively locked nor effectively invisible, in the order of the document. A group is one entry, even when some or all of its members are locked. `outline` counts as visible. A nested layer is one entry. Nothing left to take empties the selection.

## The marquee

The Selection tool's marquee and `select_rect` ask **every direct child of every top layer** that is not effectively locked, in a layer that is not hidden. A child is taken whole when **at least one unlocked, visible leaf in it meets the rectangle**. It need not lie inside: touching some part is enough. So a group is taken through any of its leaves and becomes one entry; it is not taken through a gap, through a locked member, or when it is empty.

An element without any paint is taken too; paint matters only in telling a filled shape from a hollow one. Masks and `outline` mode are not considered. A transformed element is asked through its child, and not taken when the child is locked or invisible. One that is pressed flat, with `scale_strokes` false and a matrix without an inverse, is asked as the shape that it draws, an instance too.

*Example.* An instance of the rect 16, 16, 16, 16, its own place moved down by 96, under the matrix {0, 0, 0, 1, 200, 0} with `scale_strokes` false, is a line at x = 200 from y = 112 to 128. A marquee over a piece of that line takes it.

An instance meets the marquee as its original looks, with its own fill where it has one, the lock and the visibility of the original ignored; a dangling one is never taken. **When the original is a group or a layer, or a transformed element that holds one, the marquee meets the painted box of that group like a filled rect**: gaps, hollow shapes and hidden members count too. So an instance of a group with two rects far apart is taken by a marquee in the gap between them, and the group itself is not.

### When a leaf meets the rectangle

"Hollow" here means without a `fill`. **A fill gradient does not count: a shape with only a gradient is hollow for the marquee**, though a click hits its inside.

For a leaf without any transform, its own or from above:

| leaf | meets the rectangle when |
|---|---|
| line | the segment touches it or lies in it |
| rect, filled | the two boxes overlap by more than an edge; the stroke does not count |
| text, text on a path, filled polyline | its painted box overlaps by more than an edge |
| polygon, path, live element, filled | an outline point lies in the rectangle, or a corner of the rectangle lies in the element's **painted box**, or an outline piece touches the rectangle |
| rect, polyline, polygon, path, live element, hollow | an outline piece touches the rectangle |
| ellipse, filled | with x and y divided by the radii, the point of the rectangle nearest to the centre is at most 1 away from it |
| ellipse, hollow | as filled, and the farthest corner is at least 1 away |

A piece of a path that is a lone `M` counts for a click on a stroke, but not here, unless a `Z` follows it. It still belongs to the painted box of a filled path.

For a compound, generated or recorded element the painted box is the box of its outline, without its stroke.

Three consequences are worth knowing. A marquee drawn wholly inside a hollow shape misses it. A marquee in the empty corner of a filled triangle's box takes the triangle, and one in the hole of a filled compound shape takes the compound. An ellipse with a radius of 0 is the line from (`cx` − `rx`, `cy` − `ry`) to (`cx` + `rx`, `cy` + `ry`).

Outlines are the straight pieces of the section above. Touching counts for segments. A rectangle without width or height still takes a filled rect when it lies strictly inside.

**With a transform**, stored on the leaf or on anything above it, the identity too, or as the child of a transformed element: the rectangle's four corners are brought into the leaf's own coordinates, and the leaf is tested against that four-sided figure. A filled rect or a text box meets it when one of its corners lies in the figure, a corner of the figure lies in the box, or two edges meet. **So here touching is enough:** a marquee from x = 10 on takes the filled rect 0, 0, 10, 10 when the rect has the transform {1, 0, 0, 1, 0, 0}, and misses it when that is null. A filled polyline goes by the row of polygon and path. An ellipse uses the distance from its centre to the figure (0 when the centre is inside), in the coordinates divided by the radii. The others go as in the table, with the figure in the place of the rectangle. Whether a point lies in the figure goes by the even-odd rule. A frame without inverse: not taken; only a matrix with `scale_strokes` false may lack one, and then the mapped shape is asked.

A negative `width` or `height` is not turned round by `select_rect`. Two boxes overlap when x < X + W and x + w > X, and the same in y, with the numbers as they stand; so a rectangle at 25, 25 with −10 and −10 misses the filled rect 0, 0, 20, 20. The tools always send positive sides.

### Without and with `extend`

Without `extend` the elements found replace the selection, in the order of the document; none found empties it.

With `extend` (Shift) the selection is toggled against what was found:

- An entry that was not found stays.
- Whole before and found whole: it goes.
- Partial before and found partial: its control points are switched one by one; those in both lists go, those in one stay. This may leave an entry without points.
- One whole and the other partial: the entry is whole.
- Found and not selected before: added.

The entries that were there keep their order, the new ones follow in the order of the document.

*Example.* Selected are `[0,0]` and `[0,2]`; the marquee meets `[0,0]` and `[0,1]`. Afterwards the selection is `[0,2]`, `[0,1]`.

### With `root`

With `root` the direct children of that container are the ones asked, each taken whole. `[]` means the whole document as without `root`; `[0]` the children of the first layer. A path that leads to a leaf, a transformed element or nothing, and a container that is locked or hidden, itself or from above, finds nothing, so without `extend` it empties the selection. With `extend`, a child found below an element that stays selected falls out as covered.

## The lasso

The Lasso asks the same elements by the same rules, with the drawn polygon in the place of the rectangle, always by the tests of a figure with corners. It has no `root`.

## The marquee that takes control points

The Partial Selection tool's marquee goes down to **every unlocked, visible leaf at any depth**. For each leaf:

1. Its control points (DOCUMENT.md) are taken to the page. Those in the rectangle, edges included, make a partial entry with these numbers.
2. If none is in it, but the leaf meets the rectangle by the rules above, it gets a partial entry **without points**.
3. Else it is not taken.

Even all points together make a partial entry, not a whole one. Text and live elements offer the corners of their painted box. A transformed element is one leaf with its box's four corners; only when a person works inside it is its child asked, as `[…, 0]`. A leaf whose frame has no inverse is not taken. With Shift the result is toggled as told above.

*Example.* The rect 20, 20, 20 by 20 and a marquee from 10, 10 to 30, 30: partial with the point 0. A marquee from 25, 10 to 35, 30 meets only its top edge: partial without points.

## The order and the tidying of the selection

The order of the entries matters for Align's ties, for Copy and for the "first selected element" of the panels. It is the order in which things came in, as told above, and a reload keeps it; jas does not sort by path. Edits that make new elements list them in the order of the document, unless a page says otherwise.

**Covered entries fall out** whenever a command makes a selection, or changes where elements stand in the tree: an ancestor and something in it are never both chosen. A document that arrives as JSON (DATA.md) is taken as it stands, with its unsorted and covered entries, until such a command. Show All keeps to this too: of a hidden element inside another hidden one, only the outer is selected afterwards.

> **Not so yet (ruled 2026-07-29).** Show All selects every element that it has shown again, so a hidden group and a hidden member of it are both selected.

`selected_layer`, the active layer, does not change when elements are selected by these verbs.

## What each edit leaves selected

| edit | selected afterwards |
|---|---|
| move, scale, rotate, shear, colour, stroke, attributes, masks | the same entries, in the same order and of the same kind. `scale_transform` with `wrap` makes them whole. Moving some points of a rect turns it into a polygon and renames the points (DOCUMENT.md) |
| copy (Alt+drag, `copy_selection`) | the copies, whole, in the order of the document |
| delete | nothing, but for instances that have lost their original (not so yet: LIVE.md, *What depends on what*) |
| lock, hide | nothing |
| show all | the elements that were shown again, without those inside another of them (not so yet: *The order and the tidying of the selection*, above); nothing when none was hidden |
| unlock all | the same as before |
| group | the group |
| ungroup | only the freed children, each whole. Selected elements that were no groups fall out. Without a selected group nothing changes |
| ungroup all | nothing, if any group was dissolved; else the same as before |
| wrapping, unpacking, moving in the tree, inserting | each entry follows its element; an unpacked group's entry goes, and so does that of an element which has come into a selected container |
| `delete_at` | each entry follows its element; those deleted go |
| locking or making invisible by path | the element and all that is in it fall out |
| boolean operation | the results, the groups that stay, and what was selected and took no part (BOOLEAN.md); nothing when there is none of them |
| make compound shape | the compound, and what was selected and did not go in |
| release compound shapes | the parts, and nothing else. When there is nothing to release nothing changes |
| expand compound shapes | the one element that each becomes, and nothing else. When there is nothing to expand nothing changes |
| simplify, promote or demote a gradient, Release Transform | the same entries |
| make instance, place instance, paste | the new elements |
| make symbol, `redefine`, `detach` | the same entries; the path now names the reference or the copy |

An element that is locked or hidden can be selected all the same, for example through `select_path`. The edits then work on a hidden one as on any other, and leave a locked one as it is (not so yet: EDITING.md, *Locked elements*).

## What the YAML says otherwise

The description of Select All in the YAML speaks of a marquee that selects a group together with its touched members: jas selects the group alone.
