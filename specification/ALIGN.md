# Aligning and distributing

This page gives the fourteen operations of the Align panel: which box each element is measured by, against what it is measured, the formulas, and how the elements then move. It leans on DOCUMENT.md for the boxes and for moving, and on SELECTION.md for the order of the selection. In all formulas x and y are those of the page, y growing downward.

## What takes part

Every selected element takes part as a whole, also one selected only by some points. Visibility is not looked at. A locked element is not moved (not so yet: EDITING.md, *Locked elements*). An entry that leads nowhere is left out.

The six Align operations need two such elements, or one when the reference is an artboard: so a single shape is put in the middle of the page. The eight Distribute operations need three, whatever the reference. With fewer nothing happens.

**The box of an element** is its evaluated box (DOCUMENT.md): the four corners of its geometric box, without the stroke, are taken through its own transform and all above it at once, and boxed. For a group, the geometric box is the smallest one around its children's boxes, each taken through the child's transform and boxed there. With **Use Preview Bounds** (`use_preview_bounds`) it is the painted box taken through the same transforms, so with the stroke. Live elements are measured by what they show; compound, generated and recorded ones without a stroke in either case. An element that shows nothing, such as an empty group, counts as a point where its transforms put the origin.

## The reference

| `align_to` | the reference is |
|---|---|
| `selection` | the smallest box around the boxes of all that take part |
| `artboard` | the first of the document's artboards that is selected in the Artboards panel; with none selected there, the first artboard. **In a document without artboards**, which the app never shows (ARTBOARDS_PRINT.md), the smallest box around all that take part stands for the artboard. For the six Align operations that is the same as `selection`; the six Distribute Objects operations run from edge to edge of that box, as told below for an artboard |
| `key_object` | the box of the key object. Without a key object that is selected, nothing happens. **The key object never moves**, in any of the operations |

## The six Align operations

Each element moves so that one of its lines meets the same line of the reference. With the element's box x, y, w, h and the reference's X, Y, W, H:

| operation | dx | dy |
|---|---|---|
| `align_left` | X − x | 0 |
| `align_horizontal_center` | (X + W/2) − (x + w/2) | 0 |
| `align_right` | (X + W) − (x + w) | 0 |
| `align_top` | 0 | Y − y |
| `align_vertical_center` | 0 | (Y + H/2) − (y + h/2) |
| `align_bottom` | 0 | (Y + H) − (y + h) |

## The six Distribute Objects operations

`distribute_left`, `distribute_horizontal_center`, `distribute_right`, `distribute_top`, `distribute_vertical_center` and `distribute_bottom` give n elements equal distances between the same line of each.

1. Let v be that line's coordinate for each element: x, x + w/2, x + w, or the same in y.
2. Sort by v. Equal ones stay in the order of the selection.
3. The span goes from the smallest v to the greatest, for `selection` and `key_object`. For `artboard` it goes **from the artboard's left edge to its right edge** (top to bottom), or from edge to edge of the box that stands for it, whichever line is being distributed. So with `distribute_left` the last element's left edge comes to lie on the artboard's right edge, and it hangs outside.
4. The element at place i (0 … n − 1) goes to v′ = min + (max − min) · i / (n − 1), and moves by v′ − v.
5. The key object, if there is one, keeps its place all the same, though the others are placed as if it moved.

*Example.* Rects with x 0, 20, 70 and 45, all in one row. `distribute_left` sorts them 0, 20, 45, 70 and moves the one at 20 by 3.333333 and the one at 45 by 1.666667. On an artboard from 0 to 200 the left edges go to 0, 66.666667, 133.333333 and 200. If all are 10 wide and `align_to` is `artboard` in a document that has none, they go to 0, 26.666667, 53.333333 and 80.

## The two Distribute Spacing operations

`distribute_horizontal_spacing` and `distribute_vertical_spacing` make the **gaps** between neighbours equal. Sort by the near edge (x or y); equal ones stay in the order of the selection.

**Without a given gap.**

1. The first in this order is the first element. Of the others the one with the greatest far edge (x + w, or y + h) is taken as the last; of equal ones the later in the order. It is put at the end, the rest keep their order.
2. gap = (far edge of the last − near edge of the first − sum of all sizes) / (n − 1). It may be negative; then they overlap evenly.
3. Beginning at the near edge of the first, the elements are laid side by side with this gap. The first and the last do not move.

An artboard as reference makes no difference here.

**With a given gap.** In the panel this is so when `align_to` is `key_object`: the gap is `distribute_spacing_value` in points, plain 0. The field holds it to 0 to 1296 and has a list of common values beside it: 0, 6, 12, 18, 24, 36, 72. The operation takes a negative one too. In the sort order, the elements before the key are laid leftward (upward) from it one after the other, those after it rightward (downward), each at this distance from its neighbour. The key stays. A given gap without a key object moves nothing.

*Examples.* Rects 0, 0, 10 by 10; 20, 5, 20 by 8; 70, 30, 6 by 40; 45, 12, 4 by 4.

| operation | moves |
|---|---|
| horizontal, no gap given | the gap is (76 − 0 − 40)/3 = 12; the second moves by 2, the fourth by 9 |
| vertical, no gap given | the gap is (70 − 0 − 62)/3 = 2.666667; the second moves by 7.666667, the fourth by 11.333333 |
| horizontal, gap 5, the second is the key | the first by 5, the third by −16, the fourth by 0 |
| vertical, gap 0, the second is the key | the first by −5, the fourth by 1, the third by −13 |

## How the elements move

The amounts are lengths on the page. Each element is moved as by Move (EDITING.md): the amount is turned back through the transforms above it, and its numbers change, not its transform.

- An amount of exactly 0 does not move the element.
- An original and its instances, all selected, each arrive where the formula puts them. An instance that need not move itself, while its original moves, is corrected so that it stays. An instance that is **not** selected follows its original as always.
- All moves together are one undo step. When nothing moves there is none.
- The selection stays as it is, also partly selected entries.

*Example.* A rect at x = 0, 8 wide, and an instance of it with {1, 0, 0, 1, 40, 0}, both selected, aligned right: the rect goes to x = 40, the instance's transform becomes null, and both lie at 40.

## The key object

While the panel's `align_to` is `key_object`, every press on the canvas without Shift and Alt names the key object, whichever tool is in use, and does not reach the tool. The point is tested against the painted boxes, on the page and edges included, of the selected elements, **in the order of the selection**; the first that contains it becomes the key object. Clicking the present key object again, or a place in none of the boxes, takes it away. So such a press leaves the selection alone; with Shift or Alt the tool works as always.

- The panel's state holds it as `key_object_path`, a path as a value. An `align_to` that is none of the three words counts as `selection`. The path follows its element when the tree changes.
- It is forgotten when the element is no longer selected, is deleted, or when `align_to` is set to something else. In the first two cases `align_to` stays `key_object`.
- Until there is one, all buttons are off.

Reset Panel sets `align_to` to `selection`, the gap to 0, Use Preview Bounds to off, and forgets the key object.
