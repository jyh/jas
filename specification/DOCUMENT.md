# The document and its elements

This page says what a document holds: every type of element and its plain values, tree paths, ids, control points and what moving them does, the three boxes, transforms, visibility and lock, the selection as data, colours, fills, strokes and gradients, and what a deletion leaves behind. Most other pages lean on it. It leans on LIVE.md for live elements, and leaves the exact layout of letters to TEXT_LAYOUT.md and the drawing of strokes to STROKES.md.

## What every element holds

y grows downward. All lengths are points. Every element has these fields, and an element that somebody draws starts with their plain values.

| field | plain value | remarks |
|---|---|---|
| `name` | null | An empty name is stored as null. |
| `id` | none | See *Ids*. |
| `opacity` | 1 | 0–1. |
| `mode` | `normal` | One of `normal`, `darken`, `multiply`, `color_burn`, `lighten`, `screen`, `color_dodge`, `overlay`, `soft_light`, `hard_light`, `difference`, `exclusion`, `hue`, `saturation`, `color`, `luminosity`. |
| `transform` | null | See *Transforms*. |
| `locked` | false | |
| `visibility` | `preview` | `invisible` < `outline` < `preview`. |
| `mask` | none | One subtree (any one element, often a group) and its settings, below. |
| `tool_origin` | none | The tool that made a path, for example the Blob Brush's mark. |

`isolated_blending` and `knockout_group` (both false) matter on layers and groups.

A **mask** has `subtree`, `clip` (plain true), `invert` (false), `disabled` (false), `linked` (true) and `unlink_transform` (null). Its subtree is written in the same coordinates as the element's own points: a linked mask is drawn under the element's transform. When a mask is unlinked, `unlink_transform` keeps the transform the element had at that moment, and the mask is drawn under that one instead.

## The types of elements

| type | what it is |
|---|---|
| `layer` | A container that stands at the top of the document, or inside another layer. Has a `color` and a switch `print`. |
| `group` | A container. |
| `line` | Two ends. Has a stroke only, never a fill. |
| `rect` | `x`, `y` (the top left corner), `width`, `height`, `rx`, `ry` (radii of all four corners, plain 0). |
| `ellipse` | Centre and two radii. This is the only round type; a circle is an ellipse with equal radii. |
| `polyline`, `polygon` | A list of points. A polyline is open, a polygon closed. |
| `path` | The commands in `d`. `fill_rule` is `nonzero` (plain) or `evenodd`. |
| `text` | Letters at a point or in an area. |
| `text_path` | Letters along a path. |
| `live` | See LIVE.md. |

A layer's `color` is kept only when it is written `#rrggbb`; it is stored in lower case. Any other spelling, also `#abc` and a colour's name, gives a layer without a colour. `print` (plain: true) says whether the layer, with all it holds, is meant for paper; it changes nothing on the canvas (EXPORT.md, *What is drawn*). A copy of a layer keeps both.

`fill_gradient` and `stroke_gradient` exist on rect, ellipse, polyline, polygon and path, `stroke_gradient` also on line. Text, text on a path, containers and live elements carry none. `width_points` exists on line and path; `stroke_brush` (written `library/brush`) and `stroke_brush_overrides` only on path.

`text` is **area text** when its `width` and its `height` are both above 0, else **point text**. `text_anchor` places the lines of point text on `x`: `start` begins there, `middle` is centred there, `end` ends there. Area text pays no heed to it.

**The empty document.** File ▸ New gives one layer named `Layer` without elements, `selected_layer` 0, nothing selected, and one artboard (see ARTBOARDS_PRINT.md). A document read from a file also has `selected_layer` 0 and nothing selected.

### Values that a document handed over as data leaves out

When a document or an element arrives as JSON (DATA.md), a missing or wrongly typed value is read as follows.

| missing | read as |
|---|---|
| any number of the geometry | 0 |
| `opacity` of an element | 0 (so write it out) |
| `opacity` of a fill or a stroke | 1 |
| `a` of a colour | 1 |
| `visibility`, also an unknown word | `preview` |
| `font_family`, `font_weight`, `font_style` | `sans-serif`, `normal`, `normal` |
| a stroke's `linecap`, `linejoin`, `miter_limit`, `align` | `butt`, `miter`, 10, `center` |
| `dash_pattern`, `dash_offset` | none, 0 |
| arrowheads, their scales, `arrow_align` | `none`, 100, `tip_at_end` |
| a gradient stop's `opacity`, `midpoint_to_next` | 100, 50 |
| a gradient's `aspect_ratio`, `radius`, `center_x`, `center_y` | 100, 100, 0.5, 0.5 |
| a gradient's `type`, `method`, `stroke_sub_mode`, `spread_method`, also an unknown word | `linear`, `classic`, `within`, `pad` |
| `opacity`, `spread` of a freeform gradient's node | 100, 25 |
| `clip`, `linked` of a mask; its other flags | true; false |
| `tspans` of a text | one piece with the text's own `content`, else empty |
| an artboard's `fill`; its `video_ruler_pixel_aspect_ratio`, also when it is 0 | `transparent`; 1 |
| a field of the setup, the print settings or the artboard options | its plain value (ARTBOARDS_PRINT.md) |
| `fill_rule`, or any word but `evenodd` | `nonzero` |
| `kind` of an entry of the selection | `all` |

A dash pattern keeps its first six numbers. A path command of unknown name is read as `Z`. An unknown type of element, an unknown kind of live element, and a `transformed` element without `matrix` or `scale_strokes` cannot be read at all.

## Tree paths

The first number of a tree path is the index of a top layer, each further number an index among the children. Three things about them are not plain:

- Only layers and groups have children that can be inserted, removed or counted. The operands of a compound shape and the subtree of a mask have no tree path.
- The one child of a `transformed` element has the path of the wrapper followed by `0`. It can be edited and replaced there. Nothing can be inserted beside it.
- The empty path `[]` names nothing.

An insertion index beyond the end means the end. A path that leads nowhere is passed over: reading gives nothing, changing changes nothing.

## Ids

An id is a name for the program, not for the person. An element gets one only when something has to point at it (an instance, a recorded element, the History); elements without one are the rule.

A new id has eight characters out of `0`–`9` and `a`–`z`, by chance. It is never equal to an id that stands anywhere in the document: in layers and groups, in compound operands, in the child of a transformed element, in masks, in masters.

**No id stands twice.** When a document is opened, the first element that has an id keeps it, and every later one with the same id loses it. The order is: layers from the undermost, then the masters; in each, a container before its children, and an element's operands, child and mask subtree counted with it. A copy (duplicate, paste, Alt+drag) is born without ids, in its whole subtree and its masks. Only an operation that is given an id can write one that is taken; then a reference finds the first element with it, in the same order.

When an element with a mask is cut into parts, by the Path Eraser or by Divide, each part has the mask. What is in the mask of the first part keeps its ids; the masks of the others have none.

**What a reference can find.** An id is found on an element below a layer, at any depth, also on the child of a transformed element and on an operand of a compound shape, and on a master and what lies inside it. The id of a top layer and of anything inside a mask is not found: a reference to it stays empty.

## Visibility and lock

The **effective visibility** of an element is the lowest among itself and everything above it. It is **effectively locked** when itself or anything above it is locked. The own flags are stored untouched: a hidden layer does not write anything on its children. A path that leads nowhere counts as `preview` and not locked.

- `toggle_element_lock` turns the element's own flag. Locking takes the element and all its descendants out of the selection.
- `cycle_element_visibility` goes `preview` → `outline` → `invisible` → `preview`, on the own value. Becoming `invisible` takes the element and its descendants out of the selection.

What a click, Select All, Hide or Lock does with hidden and locked elements is in SELECTION.md. That a locked element is not changed is in EDITING.md, *Locked elements* (not so yet).

## The selection as data

The selection is a list of entries, at most one for each tree path. **The list keeps the order in which the elements were selected** (SELECTION.md), in its JSON too: with `[1, 0]` selected and then `[0, 2]` added, it is `[1, 0]`, `[0, 2]`. An entry is of kind `all` (selected whole), or `partial` with a sorted list of control point numbers, each once.

- `partial` with an empty list means that the element is selected and none of its points is.
- `partial` with every control point moves the element exactly as `all` does.
- An entry whose ancestor is selected too is **covered**. No command leaves such entries, but a document that arrives as JSON can hold them. Moving, deleting, grouping and the edits of paint change it once, through the ancestor. **Copying, scaling, rotating, shearing, Lock, Hide and the edits of masks go over every entry**, so a covered element gets a copy of its own inside its group besides the copy of the group, and is scaled by itself and once more through its ancestor.
- An entry whose element is gone is passed over.

The selection is part of the document: Undo brings it back as it was.

## Control points

| type | control points, in order |
|---|---|
| `line` | 0 = (`x1`,`y1`), 1 = (`x2`,`y2`) |
| `rect` | top left, top right, bottom right, bottom left (of the square rectangle, whatever its radii) |
| `ellipse` | top, right, bottom, left |
| `polyline`, `polygon` | their points |
| `path`, `text_path` | the end point of every command except `Z`, in order; these are its anchors |
| `text`, `group`, `layer`, `live` | the corners of the painted box: top left, top right, bottom right, bottom left |

A live element that comes out empty has none.

**Twins.** When the last anchor of a subpath lies exactly on the subpath's `M` and a `Z` follows, both are one point for the person: choosing one of the two numbers and moving it moves both. A subpath closed by `Z` alone, its last anchor elsewhere, has no twin; nor has an open one.

### Moving chosen control points

The move given in the page's coordinates is first turned back into the element's own: the linear part of the element's whole frame (its transform and all above it) is inverted and applied to (dx, dy). A frame without inverse leaves the move as it is. Then:

- **No point chosen:** nothing changes, and there is no undo step. **Every point chosen:** the element is moved whole (*Moving an element*).
- **Line, polyline, polygon:** the chosen points move.
- **Rect:** it becomes a **polygon** with the same common fields, paint and gradients. With square corners the polygon has the four corners, and the selection keeps its numbers. With `rx` or `ry` above 0 each corner becomes 21 points (below), and choosing corner *i* means points 21*i* to 21*i* + 20, which move together; the selection afterwards names those points.
- **Ellipse:** it stays an ellipse. The four points are moved, then `cx` = (right.x + left.x)/2, `cy` = (top.y + bottom.y)/2, `rx` = |right.x − `cx`|, `ry` = |top.y − `cy`|.
- **Path, text on a path:** the anchor moves, and with it the handles that belong to it: the second control point of its own `C` or `S`, and the first control point of the next command if that is a `C`. The control point of a `Q` moves only when both ends of the curve move. A `T` or `A` moves its end; the arc keeps radii and flags.
- **Text:** it is scaled. Of the chosen corners the one with the lowest number counts; the opposite corner stays. The factor is the new distance between the two divided by the old one, held within 0.1 to 50. `x`, `y`, `width`, `height` and `font_size` follow it. A box without a diagonal changes nothing.
- **Group, layer, live element:** nothing changes, and there is no undo step.

A move of some control points does not move the element's mask.

**The 21 points of a round corner.** With `rx` held to at most half the width and `ry` to at most half the height, the corner is the cubic curve that stands for a quarter of the ellipse, taken at t = 0, 1/20, …, 1. Its control points lie at 0.5522847498307933 of the radius from its ends towards the corner. The corners follow in the order above, clockwise, so the first runs from (`x`, `y`+`ry`) to (`x`+`rx`, `y`).

*Example.* The rect 10, 20, 30 by 40 with control point 2 chosen, moved by (5, 6), becomes the polygon (10,20) (40,20) (45,66) (10,60).

### Handles

Only elements of type `path` have handles that a person can drag. The **in-handle** of an anchor is the second control point of its own `C` or `S`. Its **out-handle** is the first control point of the next command, if that is a `C`. Of twins, the first takes its in-handle from the closing `C`, the last its out-handle from the first segment. A handle that lies within 0.01 of its anchor both in x and in y does not exist.

When a handle is moved, the anchor stays, and the opposite handle, if there is one, is turned so that it points exactly away from the moved one, keeping its own distance from the anchor. If the moved handle comes nearer than 0.000001 to the anchor, the opposite one stays. A move that breaks the anchor (see TOOLS_DRAWING.md) leaves the opposite handle alone. The page's move is turned back through the whole frame, as for control points.

## Transforms

A transform {a, b, c, d, e, f} maps (x, y) to (a·x + c·y + e, b·x + d·y + f). The transform written outside is applied last. A positive angle in `rotate` turns clockwise on the screen. A transform about a point r is: move r to the origin, transform, move back.

An element is drawn under its own transform, then its parent's, and so on, the layer's last. For the child of a transformed element the wrapper's `matrix` comes between the child's own transform and the wrapper's.

A transform has no inverse when |ad − bc| is below 10⁻¹². Where a rule turns a point or a move of the page back into an element and there is no inverse, the point or move is used unchanged.

A transform that comes to nothing is stored as null where a rule below says so; an identity that a file wrote may stay. How Scale, Rotate and Shear change transforms is in EDITING.md.

## Moving an element

To move an element by (dx, dy), given in its parent's coordinates, (Move, arrow keys, dragging, Align), jas changes its numbers, not its transform:

- **Shapes and text:** the move is turned back through the linear part of the element's own transform, then added to every point (for an arc only to its end; radii stay). The transform keeps its numbers, so the element still travels by (dx, dy).
- **Group, layer:** the move is turned back through its own transform, and each child is moved by the result, by this same rule.
- **Compound shape:** as a group, over its operands.
- **Reference, recorded, generated, transformed element:** (dx, dy) is added to e and f of its own transform; an element without one gets {1, 0, 0, 1, dx, dy}. This is done for a move by 0 too, which so writes {1, 0, 0, 1, 0, 0} where there was no transform.

**A move of the page** (every operation gives its moves so) is turned back once, through the product of the transforms above the selected element and, for the kinds that do not move through their transform, its own. When this product has no inverse, the page's numbers are added as they are. Children of a group or layer are then moved by what came out, each turned back through its own transform.

*Example.* In a layer with {1, 0, 0, 0, 0, 0}, which has no inverse, a rect with a quarter turn as its transform is moved by (4, 5): `x` grows by 4, `y` by 5.

**What goes along.** A linked mask's subtree moves by the amount that is added to the element's own points (for a group, handed to its children), by this same rule, so turned back through the subtree's own transform. An unlinked mask stays where it is on the page. For the kinds that move through their transform, the linked mask moves because it is drawn under that transform. Gradients are placed on the element's box, so they go along without any number changing.

*Example.* A rect at 0, 0 with the transform {0, 1, −1, 0, 0, 0} (a quarter turn), moved by (10, 0), gets `x` 0, `y` −10.

When an original and its live copies are moved together, the copies follow the original once, not twice: see LIVE.md, *Moving an original and its copies*.

## The three boxes

A box is [x, y, width, height]. None of the three looks at visibility, lock, opacity, gradient, brush or mask.

### The geometric box

| type | box |
|---|---|
| `line` | the smallest box around both ends |
| `rect` | `x`, `y`, `width`, `height` as they stand; radii do not matter |
| `ellipse` | `cx` − `rx`, `cy` − `ry`, 2·`rx`, 2·`ry` |
| `polyline`, `polygon` | the smallest box around the points; no points: 0, 0, 0, 0 |
| `path` | the exact box of the curve, next section |
| `text`, `text_path` | the same as the painted box |
| `group`, `layer` | the smallest box around the children's boxes, each taken through the child's own transform (its four corners mapped, then boxed); without children 0, 0, 0, 0 |
| `live` | see *The boxes of live elements* |

### The box of a path

Begin with the current point (0, 0). A path without any end point has the box 0, 0, 0, 0.

- **M, L:** the end point. **Z:** nothing, and the current point is the subpath's start again.
- **C, S:** both ends, and the curve's points where its derivative is zero, for x and y each. For p0…p3 let a = −3p0 + 9p1 − 9p2 + 3p3, b = 6p0 − 12p1 + 6p2, c = 3p1 − 3p0, and solve a·t² + b·t + c = 0 for 0 < t < 1 (as a linear equation when |a| < 10⁻¹²). The first control point of an `S` is the reflection of the previous second control point if the previous command was `C` or `S`, else the current point.
- **Q:** both ends, and for x and y each t = (p0 − p1)/(p0 − 2p1 + p2), when 0 < t < 1.
- **T:** its end point only. The bulge of the curve does not count.
- **A:** both ends, and those extremes of the ellipse that lie on the arc. Centre and angles are found by SVG's rules (radii too small are enlarged; a radius of 0 makes a straight line). With φ the x rotation, the extremes in x are at the angle atan2(−`ry`·sin φ, `rx`·cos φ), those in y at atan2(`ry`·cos φ, `rx`·sin φ), and each half a turn further.

*Examples.* M 0,0 C 0,40 60,40 60,0 has the box 0, 0, 60, 30. M 0,0 S 60,40 60,0 has a height of 17.777778. M 0,0 followed by an arc of radii 30 and 20, x rotation 30, large and sweeping, to 40,10 has the box −8.572189, −33.087678, 55.677644, 43.087678.

### The painted box

This is the geometric box enlarged on all four sides by a **margin** that depends on the stroke's width w and its `align`:

| | `center` | `inside` | `outside` |
|---|---|---|---|
| closed (rect, ellipse, polygon, closed path, text on a path) | w/2 | 0 | w |
| open (line, polyline, any other path) | w/2 | w/2 | w/2 |

No stroke, no margin. A path is closed when each of its subpaths ends where it began, by a `Z` or by its last point; if one of them is open, the whole path counts as open. A path without commands but with a stroke has the box −w/2, −w/2, w, w.

**Mitres, arrowheads, dashes, width points and brushes do not enlarge the box**, however far they reach.

- **Group, layer:** the smallest box around the children's painted boxes, each taken through the child's own transform. A child whose box is 0, 0, 0, 0 still counts, as the point 0, 0 under its transform.
- **Text:** the text box below. Its stroke adds nothing.
- **Text on a path:** the path's box with the margin. The letters do not count.

The element's own transform is not in it.

*Examples.* A line from 30,5 to 10,25 with a 4 pt stroke: 8, 3, 24, 24, whatever its `align` and arrowheads. A rect 10, 20, 30 by 40 with a 4 pt stroke outside: 6, 16, 38, 48.

### The text box

**Area text:** its `x`, `y`, `width`, `height`.

**Point text:** the lines are the text split at line ends; an empty text is one line of width 0. Then

- width = that of the widest line; left = `x`, minus half the width for `middle`, minus the whole for `end`;
- top = `y`; height = size + (number of lines − 1) · leading, where the leading is `line_height` in points, or 120 % of the size when it is not set.

On the page letters have the widths of the real font. **In jas without a browser (its tests) every character is 0.55 of the size wide.**

Letter spacing, kerning, baseline shift, scaling, capitals, paragraph settings and pieces of their own look change the box, because it is taken from the lines as they are laid out: see TEXT_LAYOUT.md. For a text of one look: letter spacing adds its amount after every letter; `horizontal_scale` h % multiplies the width and `vertical_scale` v % the height; `super` makes the size 0.7 and lifts the baseline by 0.35 of the full size, `sub` makes it 0.7 and lowers it by 0.2. The top is then `y` + 0.8 · size · (1 − 0.7) minus the lift, and the height still that of the full size.

*Examples*, size 20, at 10, 20, without a browser: `abc` / `de` is 10, 20, 33, 44; `abc` with `middle` is −6.5, 20, 33, 20; with `letter_spacing` `0.1em` 39 wide; with `super` 10, 17.8, 23.1, 20.

### The boxes of live elements

The painted box looks at the element alone, not at the document around it:

- **compound_shape:** the box of its result (see LIVE.md). Its stroke adds nothing.
- **transformed:** the child's painted box, through the child's own transform and then `matrix`.
- **reference, recorded, generated:** 0, 0, 0, 0, since they need the document.

Everywhere a person sees a box (selection, Properties, Align, Fit in Window), and in the evaluated box, a live element has the box of what it really shows. Which artwork goes along with an artboard is judged by the painted box: there a reference, a recorded and a generated element count as the one point where their transforms put the origin (ARTBOARDS_PRINT.md, TOOLS.md).

### The evaluated box

This is the geometric box as it lies on the page. Take the geometric box, map its four corners through the element's own transform, and the result through each transform above, then take the smallest box around the four points. It is the box of a turned box, so for a turned ellipse it is larger than the drawing. The stroke does not count.

Inside a container each child's box is mapped and boxed on its own way up, as in the geometric box, and live elements are followed to their targets:

- **reference:** the original's geometric box through the original's own transform, then `instance_transform`;
- **transformed:** the child's through its own transform, then `matrix`;
- **compound, recorded, generated:** the box of the result's outline (LIVE.md), its curves as in *The box of a path*.

Here a child that shows nothing (an empty group, a reference without a target) does **not** count. An element that itself shows nothing has the box 0, 0, 0, 0 before its transforms, so it lies as a point where its transforms put the origin.

*Examples.* The rect 0, 0, 10 by 20 with the transform {0.6, 0.8, −0.8, 0.6, 0, 0} in a layer with {2, 0, 0, 2, 10, 0}: −22, 0, 44, 40. A group holding a rect 50, 50, 10 by 10 and a dangling reference: evaluated box 50, 50, 10, 10, but painted box 0, 0, 60, 60.

The box of the **selection** is the smallest box around the evaluated boxes of its entries. The box of the **document** (Fit in Window) is the smallest box around the painted boxes of all layers, live elements followed, each through its layer's transform; hidden elements count. Zoom to Selection frames the painted boxes of the selected elements; those that show nothing do not count there.

## Length and places along a path

Text on a path, width points and the nearest point of a path all measure along the same line of points. `L` gives one straight piece, `C` and `Q` give 20, at equal steps of t; `S`, `T` and `A` count as straight pieces to their ends. `Z` adds the straight piece back to the subpath's start.

- The **length** is the sum of the straight pieces. The jump of a second `M` has no length.
- The **place** at a share s (0–1) is the point after s · length, taken in proportion on its piece; a share outside 0–1 gives an end. A path without length gives its first point.
- The **direction** there on a curve follows the curve's own derivative, taken at both ends of the small piece and mixed in proportion; on a straight piece it is the piece's.
- The **nearest share** to a point is that of the nearest point on any piece; of two equally near the earlier one counts. Without length it is 0.

## Colours

A colour is stored in one of three spaces, all parts 0–1 but the hue, which is 0–360: `rgb` {r, g, b, a}, `hsb` {h, s, b, a}, `cmyk` {c, m, y, k, a}. Paint chosen by a person is stored as rgb.

- **As text:** `#rrggbb`, each part round(255 · part), in lower case. Reading takes exactly six hex digits, with or without `#`; anything else is not a colour. Alpha is not in it.
- **HSB to RGB:** with h brought into 0–360, i = floor(h/60) mod 6, f = h/60 − floor(h/60), p = b(1 − s), q = b(1 − s·f), t = b(1 − s(1 − f)): the result is (b,t,p), (q,b,p), (p,b,t), (p,q,b), (t,p,b), (b,p,q) for i = 0 … 5. With s = 0 it is (b, b, b).
- **RGB to HSB:** b is the largest part, δ the largest less the smallest, s = δ/b (0 for black). h is 0 when δ = 0; else 60·(((g − b)/δ) mod 6) if red is largest, 60·((b − r)/δ + 2) if green, 60·((r − g)/δ + 4) if blue; red wins a tie, then green.
- **CMYK to RGB:** r = (1 − c)(1 − k), and so for g with m, b with y.
- **RGB to CMYK:** k = 1 − largest part; c = (1 − r − k)/(1 − k), and so on; black is 0, 0, 0, 1.

**Alpha and opacity.** When a file is opened, a colour's alpha is multiplied into the opacity of its fill or stroke, and the alpha becomes 1. This covers pieces of text, live elements, masks and masters.

## Fills and strokes

A **fill** has a `color` and an `opacity` 0–1 (1). A **stroke** has the fields listed in DATA.md, *Paint*; one that jas must make up is black, 1 pt wide, `butt`, `miter` with limit 10, `center`, opacity 1, no dashes, no arrowheads. `fill` or `stroke` null means none, which is not the same as white or transparent.

**Containers have no paint.** Giving a fill or a stroke to a selected group or layer gives it to every leaf below it, at any depth. The panels show the paint of the first leaf (undermost, going down first). Paint given to a transformed element goes to its child when that is a leaf; EDITING.md, *Fill and stroke*, has what else reaches it. Paint given to a whole text also takes the pieces' own value of that fill or stroke away. A line takes no fill.

A **width point** is {`t`, `width_left`, `width_right`}: t is the place along the path 0–1, and the widths are the half widths on each side. See STROKES.md.

## Gradients

A gradient stands beside the solid paint, not in its place: `fill_gradient` is painted when it is there, and `fill` stays underneath, unseen. The plain gradient is `linear`, `angle` 0, `aspect_ratio` 100, `method` `classic`, `dither` false, `stroke_sub_mode` `within` (others: `along`, `across`), `spread_method` `pad` (others: `reflect`, `repeat`). `method` can also be `smooth`, and `points` or `lines` for a freeform one. A type `freeform` with `nodes` {x, y, color, opacity, spread} can be stored; x and y are parts of the box 0–1, opacity (100) and spread (25) are 0–100.

Stops have `location`, `opacity` and `midpoint_to_next` 0–100; the midpoint is a part of the way to the next stop, 50 being the middle.

**Where a radial gradient lies.** On a box x, y, w, h of the element, which is the geometric box for rect, ellipse, polyline and polygon and the painted box for path and line: the centre is (x + w·`center_x`, y + h·`center_y`). The focus uses `focus_x`, `focus_y` in the same way; for each of the two that is missing, `center_x` or `center_y` takes its place, the other still counts. The first half axis is max(w, h)/2 · `radius`/100, turned by `angle` degrees **counter-clockwise** on the screen; the second is the first times `aspect_ratio`/100. Both factors are at least 0.0001. How gradients are painted is in CANVAS.md.

**An older form.** A radial gradient whose `aspect_ratio` is not 100 and which has no `radius` means: `radius` = that `aspect_ratio`, `aspect_ratio` 100, `angle` 0.

**From solid to gradient** (`promote_to_gradient`): an element that can carry a gradient and has none on that side gets the plain one with two stops: its own solid colour at 0 (black if it has none) and white at 100. The solid paint stays. Elements that already have a gradient, or cannot carry one, stay as they are.

**From gradient to solid** (`demote_to_solid`): the gradient goes, and the solid paint takes the colour of the first stop, keeping its other settings; where there was no solid paint, a new fill or a 1 pt stroke is made. A gradient without stops just goes.

## Deleting elements

`delete_at` removes the element at a path, with everything in it. Deleting the child of a transformed element deletes the wrapper too, the outermost one if several stand directly in one another.

Deleting the selection removes every selected element; what the selection covers goes with its ancestor. Afterwards the selection is empty. Groups and layers that become empty stay.

When a top layer goes, `selected_layer` goes down by one for each removed layer below it, and is held to the last layer there is (0 when none is left). A document without layers is allowed.

**What stays valid.** Tree paths behind a deleted element shift down by one; ids do not change. An instance or recorded element whose original was deleted stays in the document, shows nothing, and shows again when Undo brings the original back. Elements that depend on what is being deleted are counted first, and the person is asked: see LIVE.md, *What depends on what*. Masters are not touched by deleting elements.
