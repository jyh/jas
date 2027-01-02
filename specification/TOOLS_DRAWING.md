# The drawing tools

This page gives the rules of every tool that makes or reshapes an element: rectangle, rounded rectangle, ellipse, polygon, star, line, pen, pencil, paintbrush, blob brush, smooth, path eraser, and the three anchor tools. The handlers stand in `workspace/tools/`; this page says what their effects do, exactly, and where the YAML's own comments are wrong. It leans on TOOLS.md (events, gestures, undo, overlays, cursors), DOCUMENT.md (anchors, handles, frames), BOOLEAN.md, *The arithmetic on polygons* (union and subtraction) and STROKES.md (how a stroke is drawn).

Two measures recur. **px** are pixels of the canvas, `event.x`; **pt** are points of the document, `event.doc_x`. At a zoom of 2, 8 px are 4 pt. How near a click must be and how far a drag must go is counted in px, the sizes of tips and of the eraser in pt. Coordinates are written x, y and y grows downward.

## What all making tools share

This holds for the rectangle, rounded rectangle, ellipse, polygon, star, line, pen, pencil and paintbrush. The blob brush has its own rules.

**Where it goes.** The new element becomes the topmost child of the layer `selected_layer` (a number beyond the last layer means the last one). A container that is isolated, or a selected group, does not matter. Without any layer nothing happens.

**A locked or hidden layer takes no new drawing.** When the layer `selected_layer` is locked or hidden, the press does nothing: there is no outline, no element and no undo step, and jas says that the layer is locked or hidden, with the notice `drawing_refused_notice` (DIALOGS.md, *Notices*). An Alt+press of the blob brush, which erases, and one of the paintbrush that takes hold of a selected path are no new drawing. The type tools make no new text there either. If the layer is locked while a path of the pen is half made, it can be gone on with; when it is finished, by whatever ends it, jas says so too and does not add it. The press asks `active_document.drawing_refused`; while a mask is being edited whose subtree is a container that is false, for the mask takes the element.

**The element lies under the pointer,** also in a layer that has a transform: its coordinates are then those of the layer, the page's taken back through that transform. So sizes that are no coordinates, the width of the stroke and the size of the letters, are the layer's: 1 pt in a layer enlarged twice is seen as 2 pt. A rectangle, an ellipse and a text have no numbers for standing aslant. In a layer that turns, shears or mirrors they get a transform that undoes this, but not the layer's enlargement: k = √|determinant| of the layer's transform L; the coordinates are the page's divided by k, and the transform is L⁻¹ · (scale by k). A layer whose transform cannot be turned back shows nothing; an element drawn there keeps the page's coordinates.

*Example.* The layer is enlarged twice and moved 75 to the right. A rectangle from 95, 40 to 135, 80 gets x 10, y 20 and is 20 by 20.

**While a mask is being edited** the element goes to the end of the mask's subtree, if that is a container, and the masked element is selected in place of the new one. It is seen where it was drawn, also when the masked element or a group round it has a transform. That holds for the mask's isolated view as well, which leaves these transforms out (CANVAS.md, *A mask isolated*). If the subtree is no container, the layer gets it as usual. This holds for the blob brush too, but not for the type tools: their text goes into the drawing (TYPING.md).

**What it looks like.** Fill and stroke are the document's paint for new elements, the stroke with all its settings: dashes, arrowheads, caps, `align`. At first that is a white fill and a black stroke of 1 pt. A line has no fill. The pencil and the paintbrush differ, see there. The profile of the Stroke panel is *not* taken: a new element has no width points. Nor has it an id, a name or a gradient, and a transform only where the layer's makes it necessary (above). Its opacity is 1, its mode normal.

**What is selected.** The new element alone, whole. The paintbrush and the blob brush have an option for it, Keep Selected.

**Undo.** One finished element is one undo step. A gesture that makes nothing leaves no step.

**Breaking off.** Escape during the drag, or taking another tool, makes nothing (the pen is the exception). Enter does the same as Escape.

**Shift and Alt.** TOOLS.md, *Shift and Alt in a drag*, has the rule for the steps of 45° and the table of what the keys do in which tool. **Alt held at the release draws a shape from its middle:** the press is the middle, and the shape reaches as far on the other side as it does to the pointer. Shift has done its work before that. **How far a drag must go is measured from the press, not on the doubled shape,** so a click with Alt makes nothing either. Alt has no effect on the pen and the pencil.

## Rectangle, ellipse, rounded rectangle

The drag runs from the press P to the release Q. They span the box: x and y the smaller ones, width and height the differences. The ellipse gets the box's middle and half its width and height as `rx`, `ry`.

An element is made only when the box is **more than 1 px wide and more than 1 px high**, measured in pixels, after Shift has done its work. Exactly 1 px is too little. A click makes nothing.

**Shift** (as held at the release) makes a square, or a circle: the side is s = max(|dx|, |dy|), and the box runs from P by s to the right if dx ≥ 0, else to the left, and by s down if dy ≥ 0, else up. So P stays a corner, and with Shift a drag straight to the right makes a square below it.

*Example.* Rectangle, press 50, 50, release 20, 60 with Shift: x 20, y 50, 30 by 30.

**Alt** makes P the middle: the box is twice as wide and twice as high as the one from P to Q, and with Shift a square whose half side is s. *Example.* Press 100, 80, release 140, 100: x 60, y 60, 80 by 40. With Shift too: x 60, y 40, 80 by 80.

**Rounded rectangle:** as the rectangle, with Shift and Alt too, but `rx` and `ry` are 10, also when the box is smaller than that.

## Polygon

Element type `polygon` with n corners: **5 when the tool is taken. While the shape is being drawn, the up arrow gives it one corner more and the down arrow one less,** from 3 to 100, each time the key goes down and at its repeats; the shape follows at once, with the pointer at rest. The number stays for the shapes that are drawn next, until another tool is taken. The drag must be longer than 2 px (√(dx²+dy²) > 2). **The drag is the first side**, not the radius:

- s = |PQ|, d = s / (2·tan(180°/n)), r = s / (2·sin(180°/n));
- centre c = ( (Px+Qx)/2 − d·(Qy−Py)/s, (Py+Qy)/2 + d·(Qx−Px)/s );
- θ₀ = atan2(Py − cy, Px − cx);
- corner k = c + r·(cos(θ₀ + 360°/n·k), sin(θ₀ + 360°/n·k)), k = 0 … n − 1.

The first corner is P, the second Q. A drag to the right makes a polygon that hangs below it. *Example.* With five corners, 0, 0 to 40, 0: the corners 0,0 – 40,0 – 52.36068,38.042261 – 20,61.553671 – −12.36068,38.042261.

**Shift** holds this side to steps of 45° about P. **With Alt** P is the middle and Q the first corner: r = |PQ|, θ₀ is the direction from P to Q, and corner k is as above about c = P. With both, Q is held about P first; so a drag straight up makes a pentagon that stands upright. *Example.* With five corners, 100, 80 to 100, 40 with Alt begins 100,40 – 138.042261,67.63932 – 123.51141,112.36068.

## Star

Element type `polygon` with 2n corners, for n points: 5 when the tool is taken, more and fewer by the arrow keys as for the polygon. The box of the drag must be more than 1 px wide and high. Shift has no effect: a star always stands upright. With Alt the box has its middle at the press, as that of a rectangle. With c the box's middle and rx, ry half its width and height, corner k (0 … 2n − 1) lies at the angle −90° + 180°/n·k:

(cx + f·rx·cos, cy + f·ry·sin), with f = 1 for even k and f = 0.4 for odd k.

The first corner is the point at the top. *Example.* With five points, 0, 0 to 100, 50 begins 50,0 – 61.755705,16.90983 – 97.552826,17.274575.

## Line

From P to Q, element type `line`, when the drag is longer than 2 px. **Shift** holds Q to steps of 45° about P. **Alt** makes P the middle: the line runs from 2P − Q to Q. *Example.* Press 10, 20, release 110, 50 with Shift: to 110, 20. Release 110, 70 with Shift: to 85, 95.

## Pen

A press places an **anchor** at the pointer, in pt, or takes hold of one that was placed earlier. Nothing is in the document until the path is finished; Undo during it does not take an anchor back.

| what the person does | what happens |
|---|---|
| press | an anchor a, both its handles on it |
| move with the button down | the outgoing handle is at the pointer h, the incoming one at 2a − h. **There is no least distance**: any move while the button is down does this |
| release | the anchor is done. The next press places the next one |
| press within 8 px of the first anchor (≤ 8), with two or more anchors placed | the path is closed and finished. A drag after this press does nothing |
| else, press within 8 px of a handle or an anchor placed earlier (≤ 8) | no new anchor: that one is held |
| move by more than 3 px with it held | it moves with the pointer, by as much as the pointer has gone since the press; from then on every move counts, also one back to the press |
| double click | if its second press placed an anchor, which happens only when nothing placed earlier is within 8 px of it, that anchor is dropped; then the path is finished open if two or more are left, else thrown away |
| Escape, Enter | finished open with two or more anchors, else thrown away |
| another tool | the same |

**What is held.** Of all handles and anchors within reach the nearest; of equally near ones a handle before an anchor, and the one placed later before the earlier; of one anchor the outgoing handle before the incoming. A handle within 0.01 of its anchor is none.
- An anchor takes both its handles along.
- A handle turns the one opposite: it stays on the line through the anchor, on the other side, and keeps its own length, as in a finished path (DOCUMENT.md).
- **Shift** holds the way of an anchor to steps of 45°, and a handle to steps of 45° about its anchor. A later anchor placed with Shift is held about the last one where it is now.
- So two anchors nearer than 8 px to each other cannot be placed; nearer ones come by a drag, or at a greater zoom.

*Example.* The anchor 100, 100 has its handles at 150, 100 and 50, 100. The first is pressed and dragged to 100, 130: the handles are at 100, 130 and 100, 50.

**What is seen.** Every handle of the unfinished path, all the time. While no button is down, a ring marks the handle or anchor that a press would take, or the first anchor when a press would close the path; when a press would take something, no next curve is drawn.

**The path.** `M a₀`, then for each next anchor always a `C` with the outgoing handle of the one before, the incoming handle of this one, and the anchor; also between two corners, where the handles lie on the anchors. Closing adds one `C` from the last anchor to the first, and `Z`.

*Example.* Press 0, 0, drag to 20, 0; click 100, 0; press 100, 80, drag to 80, 80; click 5, 5. Written as x1 y1, x2 y2, x y:
`M 0 0  C 20 0, 100 0, 100 0  C 100 0, 120 80, 100 80  C 80 80, −20 0, 0 0  Z`.

- **Shift at the press** holds the new anchor to steps of 45° about the anchor before it. The path closes when either the pointer or the held place is within 8 px of the first anchor; the closing side then ends on that anchor, whatever its angle. The dashed line that shows the next side is held too.
- **Shift while a handle is pulled** holds the handle about its anchor. The anchor may stand beside the pointer when it was held itself, so the handle is as far from the anchor as the pointer is from its press. Shift let go after the press frees the handle, and the anchor stays. *Example.* The anchor before is 10, 10; pressed at 90, 20 with Shift: the anchor is 90, 10. Pulled to 120, 24, still with Shift: the handle goes to 120, 10, without it to 120, 14.
- Each finished path is one step. A person can draw path after path; the old selection stays until the first new path is finished, and then that path is selected.
- **The pen never continues or changes a path that is there.** A press on another path's anchor starts a new path.
- The path gets fill and stroke of the paint for new elements, also when it is open.

## Pencil

**The points** are the press, every move with the button down, and the release, in pt. None is left out: the last move and the release usually give the same point twice, which matters for the end (below). A point's distance from the one before is not looked at.

At the release they are fitted (*Curve fitting*, e = 4), and the path is `M` and a `C` for each curve. The pencil's path **never has a fill** and never closes. Its stroke is the one for new elements; no stroke there makes a path without paint. Shift and Alt do nothing. The pencil never changes a path that is there.

A click makes a path too: two equal points p, `M p C p, p, p`. A double click makes two.

*Examples* (the release repeats the last move):

| moves | path |
|---|---|
| 0,0 – 30,0 | `M 0 0  C 10 0, 30 0, 30 0` |
| 0,0 – 10,8 – 20,0 | `M 0 0  C 3.333333 2.666667, 5.731251 8, 10 8  C 14.268749 8, 20 0, 20 0` |
| 0,0 – 10,18 – 30,30 – 50,30 – 70,18 – 80,0 | `M 0 0  C 10.425402 18.765723, 24.630718 37.610784, 50 30  C 57.446719 27.765984, 64.502526 23.497474, 70 18  C 74.853407 13.146593, 80 0, 80 0` |

## Curve fitting

The pencil, the paintbrush and the smooth tool turn a row of points d₀ … dₙ into cubic curves with one allowed error e. The method is the well-known one of least squares with splitting; all that is free in it is fixed here. unit(v) is v divided by its length; **a vector of length 0 stays 0**.

**Start.** fit(0, n, unit(d₁ − d₀), unit(dₙ₋₁ − dₙ), e). Fewer than two points give nothing. When the last point stands there twice, the end direction is 0, and the last handle then lies on the end point.

**fit(a, b, t₁, t₂, e)** makes the curves from d_a to d_b, t₁ being the direction out of d_a and t₂ the one out of d_b, back into the curve:

1. **Two points** (b = a + 1): one curve with the control points d_a, d_a + t₁·s/3, d_b + t₂·s/3, d_b, where s = |d_b − d_a|. Call this the *third rule*. Done.
2. **Parameters.** u_a = 0, u_i = u_{i−1} + |d_i − d_{i−1}|, and all divided by u_b if that is greater than 0.
3. **Least squares.** For each i from a to b, with u = u_i: B₀ = (1−u)³, B₁ = 3u(1−u)², B₂ = 3u²(1−u), B₃ = u³; A₁ = t₁·B₁, A₂ = t₂·B₂; r = d_i − (d_a·(B₀+B₁) + d_b·(B₂+B₃)). Sum up over i: c₀₀ = ΣA₁·A₁, c₀₁ = ΣA₁·A₂, c₁₁ = ΣA₂·A₂, x₀ = ΣA₁·r, x₁ = ΣA₂·r. With D = c₀₀c₁₁ − c₀₁²: α₁ = (x₀c₁₁ − x₁c₀₁)/D and α₂ = (c₀₀x₁ − c₀₁x₀)/D; both are 0 when D = 0 exactly.
   If α₁ or α₂ is less than 10⁻⁶·s, the curve is that of the third rule, with s = |d_b − d_a|. Else it is d_a, d_a + t₁α₁, d_b + t₂α₂, d_b.
4. **Error.** For each inner point (a < i < b) the *square* of the distance between d_i and the curve at u_i. E is the greatest, starting from 0, and k its index; **of equal ones the last** (≥).
5. If E < e, the curve is taken. Done.
6. **Improve**, only if E < e²: up to four times, change every u_i (also the first and the last) by one Newton step, u ← u − ((q−d_i)·q′) / (q′·q′ + (q−d_i)·q″), where q, q′, q″ are the present curve and its derivatives at u. A divisor of 0 leaves u as it is; u is not held to 0–1. Then steps 3 and 4 with the new u's. If E < e now, the curve is taken. Done.
7. **Split** at the k that step 4 found last: t = unit( ((d_{k−1} − d_k) + (d_k − d_{k+1})) / 2 ). The curves of fit(a, k, t₁, t, e), then those of fit(k, b, −t, t₂, e).

e is compared with a squared distance: an error of 4 allows 2 pt.

## Paintbrush

It takes its points as the pencil does, the repeated last one included, but a move that goes nowhere adds none, and fits them with an e that comes from the option Fidelity f: **0.5 for f = 1, else 2.5·(f − 1)**. The usual 3 gives 5.

**Its paint is not that of the other tools:**

| part | value |
|---|---|
| fill | `state.fill_color` with opacity 1 if `paintbrush_fill_new_strokes` is on, else none |
| stroke | colour `state.stroke_color`, black if that is null; opacity 1, butt caps, mitred joins, no dashes, no arrowheads |
| stroke width | the number `size` in `state.stroke_brush_overrides`, if a brush is set and the overrides are JSON with such a number; else the Weight of the Stroke panel, as for every new element |
| `stroke_brush` | `state.stroke_brush`, if not empty |
| `stroke_brush_overrides` | `state.stroke_brush_overrides`, if not empty |

**Alt at the release** closes the path with a bare `Z`, without a further curve. The overlay shows this with a dashed line, as soon as the key goes down and until it goes up. A click leaves a dot, as with the pencil.

**Keep Selected** (`paintbrush_keep_selected`, on at first): with it the new path alone is selected; without it the selection stays what it was.

### Redrawing a part of a selected path

This happens when **Alt is held at the press** and `paintbrush_edit_selected_paths` is on.

*Which path.* All elements of type `path` that have an entry of their own in the selection, whole or partial, are looked at in the order of the selection. That the active layer is locked or hidden does not matter here, for nothing new is drawn. Left out are: one that is locked, itself or by what it stands in (for the latter not so yet: EDITING.md, *Locked elements*), one with fewer than two commands, one whose frame cannot be turned back. Whether it is hidden does not matter. A path in a selected group does not count, nor does a rectangle.

*Its flat points.* A path is taken in pieces (below, *Pieces*). In each piece `M` and `L` give one point, their end; `C` and `Q` give 20 points, at t = 1/20, 2/20 … 1; `S`, `T` and `A` give their end; `Z` gives none. All are mapped to the document, through every transform above them. **A straight side therefore has no points but its ends.**

*The press* takes the nearest flat point of all; of equal ones the first. If it is at most `paintbrush_edit_within` px away (12), the gesture redraws that path. If not, a new path is drawn as if Alt had not been held at the press, or none when the active layer is locked or hidden.

*The release* takes the point nearest to the last pointer, now only in the piece that was pressed. If it is further away than `paintbrush_edit_within`, or if both points belong to the same command, nothing changes and there is no step.

*The change.* Let the earlier of the two points belong to command i and the later to command j; if i would be the `M`, it is the command after it, so the `M` is never replaced. In a closed piece the change may go over the start instead (below, *Over the start*, where i may be the `M`). If the person went against the path, the drawn points are turned round. Then:
1. the points to fit are: where command i starts (mapped to the document), then all drawn points, with the last one twice as always (after turning round, the first twice);
2. they are fitted with the e above;
3. the curves are mapped back by the inverse of the path's frame, and stand in place of the commands i to j.

*Over the start.* In a piece that ends with a `Z` there are two ways from the one point to the other: the one that does not cross the start, and the one over it. **The person redraws the way that they draw along:** for each way the distances of all drawn points (without the repeated last one) from the straight lines between its flat points are added up, and the way with the smaller sum is replaced; when they are equal, the one that does not cross the start. When it is the way over the start, the commands from j to the end, the `Z` and the commands up to i are replaced, by one run of curves fitted as above from where command j starts to the last drawn point (when command i is the `M`, nothing after it is replaced). **The piece then begins where command j started,** with its new curves first and what stayed after them, and it is closed as before.

*Example.* A circle of four curves begins at its top. A line drawn from its upper left over the top to its upper right replaces the upper left and the upper right quarter, and the path then begins at the left. A line drawn the other way, round the bottom, replaces all four, though that is the longer way.

Everything else stays, also a `Z`, the paint, the id, the selection with its entry as it was. Alt at the release does not close a redrawn path. One step.

### Pieces

A new piece begins at every `M`, and at whatever command follows a `Z` without an `M`; such a piece starts at the point of the `M` before. **When the paintbrush, the smooth tool or the path eraser has changed a path, a piece of the second sort is written with an `M` of its own.**

## Blob brush

It paints an area, not a stroke: a filled path marked with `tool_origin` `blob_brush`.

**The mark stays.** It decides which paths later strokes join and the eraser reaches. No menu, panel or tool takes it off.

**The tip** is an oval: `blob_brush_size` (10 pt at first), `blob_brush_angle` (0°) and `blob_brush_roundness` (100 %). Half its length is rx = size/2, half its width ry = size·roundness/200, and it is turned by the angle, positive clockwise on the screen. A tip with rx or ry under 0.005 pt covers nothing: nothing is painted or erased. Nor is anything by a stroke that reaches farther than an operation does (BOOLEAN.md: a million points from the origin; with a roundness under 3 %, somewhat less far).

The brush chosen in the Brushes panel changes nothing here, whatever the YAML says.

**The sweep** is the area that the tip covers on its way along the line: every point that lies in the tip at some place of the line.
1. The press gives the first point. A move gives one only if it is at least g from the last one kept, g being half the smaller of size and size·roundness/100, but at least 0.5 pt. The release always gives one. Points that repeat the one before are left out.
2. When painting, the line through these points is smoothed, as told next. When erasing it is straight from point to point.
3. The outline of the sweep is made of curves and straight sides. It lies nowhere further from the true one than 0.03 pt, and with a tip of ry under 1 pt than 0.03·ry; an arc round an end or a corner is made of curves of a quarter turn or less, as an ellipse is, which stray by 0.0003·rx.

So a stroke has round ends and round outer corners, by the shape of the tip, and its width between them. Where it runs over itself the area is one, and what it runs round stays free: a hole. Where it turns more sharply than the tip is wide, the inner side has a corner.

**The outline has few anchors.** They stand where an end or a corner begins and ends, and between, in equal parts, where it is more than a quarter turn; where the outline crosses itself; and along a curved side as many as the curves need to stay within that distance. A straight stretch has none between its ends, however many points the pointer gave. Where exactly the anchors of a curved side stand is free.

**Fidelity** (`blob_brush_fidelity`, 1 to 5, at first 3) says how much a painted drag is smoothed. If three or more points remain, they are fitted (*Curve fitting*) with the same e as the paintbrush's: 0.5 for 1, else 2.5·(f − 1). One thing differs, as in Simplify (EDITING.md, *Fitting cubics to a stretch*): D counts as 0 when it is at most 10⁻¹²·c₀₀·c₁₁, for three points in one line have such a D, and dividing by it can throw the line far beyond its ends. The line is then these curves. So the middle of the stroke strays from the pointer's way by at most √e at the points: 0.7 pt at 1, 2.2 at 3, 3.2 at 5. The outline itself is not smoothed: the stroke keeps its width and a dot stays round.

**Painting.** The new fill is `state.fill_color` with opacity 1, or none if that is null. While a mask is being edited whose subtree is a container, the sweep goes to the end of that subtree as a new path, and nothing is joined. Otherwise the sweep is joined with blobs that are there. Every direct child of every layer that is neither locked nor hidden is looked at, layer by layer, from the undermost up. A child joins if:
- it is a `path` with `tool_origin` `blob_brush`;
- it has a fill, and so has the new one, with the same colour (as `#rrggbb`) and the same opacity (to 10⁻⁹; so only opaque fills join);
- with `blob_brush_merge_only_with_selection`, it has an entry of its own in the selection;
- the area so far and the child's area have something in common, more than a touch (BOOLEAN.md, *How near is touching*). The child's area is taken by its own `fill_rule` and where it is seen, through its own transform and its layer's.

The area then grows by the child, as Union does it (BOOLEAN.md) with the child as the lower operand, **and the next child is compared with the grown area**. But no child is looked at twice: a blob that only touches a later one is not joined. A child that is locked itself is not joined (not so yet: EDITING.md, *Locked elements*); whether it is hidden is not asked. Blobs in groups never join.

| children joined | result |
|---|---|
| none | a new path, topmost in the layer `selected_layer`. No stroke, no id |
| one | that element stays where it is with its id, stroke, transform and everything; only `d` is new (mapped back through its transform and its layer's), and `fill_rule` |
| two or more | all go. A new path with a fresh id stands in the place of the lowest one, without a stroke or a transform. Opacity, mode, visibility, lock and mask are kept where all of them agree, else plain; the name, if all that have one agree |

`d` is written with `M`, then `L` and `C`, and `Z` for each ring, `fill_rule` is `evenodd`. One step.

**What the stroke does not touch stays.** Every anchor and every side of a blob that lies outside the sweep keeps its place, and in the one that stays where it is, its numbers to the last digit. A side that the stroke crosses is cut there and is the same curve up to the cut. A stroke that lies all inside a blob leaves its outline as it was.

**Keep Selected** (`blob_brush_keep_selected`, off at first): with it the new path, or the blob that grew or came of the joining, alone is selected afterwards. Without it the selection stays what it was, except that entries of joined elements that are gone fall away. When instances lose their original by the joining, jas says so at the end of the stroke, and they are selected (not so yet: LIVE.md, *What depends on what*).

*Examples.* A click at 50, 50 with the plain tip is an ellipse of four curves: `M 55 50 C 55 52.761424 52.761424 55 50 55 C …`, its anchors 55,50 50,55 45,50 50,45, clockwise on the screen. A drag from 50, 50 to 100, 50 is a shape of six anchors: two straight sides from x = 50 to 100 at y = 45 and 55, and at each end a half circle of two curves.

**Erasing.** Alt at the press makes the whole gesture an erasing one, whatever happens to Alt later. The sweep is taken away from every blob path that it meets, at any depth of groups, **of any colour**, also from hidden ones and in a hidden layer, but not from what is locked, itself or by what it stands in (not so yet: EDITING.md, *Locked elements*). It is taken away where the blob is seen, through all its transforms, as Subtract Front does it (BOOLEAN.md), and the parts of `d` that it does not touch keep their numbers. A blob that it only touches is not met. A blob whose frame cannot be turned back is left alone. What is left stays one element with everything it had, however many rings it now has (`fill_rule` `evenodd`); with nothing left it is deleted. Paths that no blob brush made are untouched. If nothing is met, there is no step. The active layer does not matter. While a mask is being edited whose subtree is a container, all this holds for the blobs in that subtree, and those of the drawing are left alone.

Escape or another tool: nothing is painted or erased.

## Smooth

It works at the press and again at every move with the button down (not at the release), on the paths that have an entry of their own in the selection. Left out are paths that are locked, themselves or by what they stand in (for the latter not so yet: EDITING.md, *Locked elements*), those whose frame cannot be turned back, and paths inside a selected group. The radius is **100 pt**, whatever the zoom. A thin grey circle round the pointer shows it.

At each of these moments, for each path, for each piece:
1. Of its flat points (as above, *Redrawing*), mapped to the document, find the first and the last that are at most 100 pt from the pointer. None: the piece stays.
2. Let them belong to the commands i and j (i at least 1). The points to fit are: where command i starts, then *all* flat points of the commands i to j, also those outside the circle.
3. Fit with e = 8. The new curves, mapped back, take the place of the commands i to j, **but only if the piece has fewer commands then**; else it stays.

Paint, id, `Z` and selection stay. All of one drag is one step. Escape and another tool end the work and keep what was done.

*Example.* The zigzag `M 0 0 L 20 6 L 40 0 L 60 6 L 80 0 L 100 6 L 120 0 L 140 6`, selected, and a click at 200, 0. In reach are only 120, 0 and 140, 6 (100, 6 is 100.18 pt away), so the last two lines are fitted, starting at 100, 6. One curve is fewer than two lines, so they become `C 126.666667 −2, 113.333333 −2, 140 6`; the first five lines stay.

## Path eraser

**The box.** At the press it reaches 2 pt around the pointer to each side. At a move it is the box around the previous and the present pointer position, 2 pt larger on each side; so a long slanted move erases the whole rectangle. The release does nothing more. A thin grey square of 4 pt round the pointer shows what a press there reaches.

**What it reaches.** Every `path`, at any depth of groups, selected or not. Not: other types; what is in a transformed element; anything locked, or in a locked group or layer; anything hidden, or in a hidden group or layer; a path whose frame cannot be turned back. A path is met where it is drawn, with all transforms.

**Cutting.** Each piece of the path (`M` and at least one command) is dealt with alone.
1. In a closed piece the `Z` goes, and if its last end is not the start, an `L` to the start takes its place.
2. Each command is seen as flat parts: a line as one; a `C` or `Q` as 20, between t = i/20 and (i+1)/20; `S`, `T`, `A` as one line to their end.
3. Each part, as drawn, is clipped to the box. A part that only touches the box in a point is not met. A part met from share f to share g of its length covers t = (i+f)/20 to (i+g)/20 of its command.
4. All that is covered goes. The curves are split there exactly (De Casteljau), so what remains lies on the old curve: first cut off the end at t_b, then, of that first part, the start at t_a/t_b.
5. In a closed piece whose old start is not erased, the last remaining stretch and the first are joined to one, which goes over that start; it stands last. Every remaining stretch is open.
6. **Crumbs:** a stretch goes too when the box around its flat points, as drawn, is at most 4 pt wide and at most 4 pt high.

**What becomes of the element.** A path with *one* piece is replaced by one element for each remaining stretch, in its place and in order. A path with *several* pieces stays one element with all that remains; pieces not met keep their `Z`.

- Nothing remains: the element is deleted. Its group stays.
- One element remains: it keeps everything, its id too.
- Two or more: each is a copy of the old one with a fresh id. Gradients are fitted to the parts, see STROKES.md, *Gradients on a part of an element*.
- Width points are fitted to what remains (not so yet: STROKES.md, *Width profiles*).
- When instances lose their original by it, jas says so once, at the end of the drag (not so yet: LIVE.md, *What depends on what*).

**When anything was erased the selection is empty afterwards,** but for instances that have lost their original (not so yet: LIVE.md, *What depends on what*). If nothing was met it stays, and there is no step.

One drag is one step. Escape during it, or another tool, brings everything back, and there is no step.

*Examples,* all with a click. The line `M 0 0 L 100 0`:

| at | what remains |
|---|---|
| 50, 0 | `M 0 0 L 48 0` and `M 52 0 L 100 0` |
| 4, 0 | `M 6 0 L 100 0`, with the old id: 0 to 2 is a crumb |
| 6.1, 0 | 0 to 4.1 and 8.1 to 100 |

The closed square 0,0 – 100,0 – 100,100 – 0,100, clicked at 50, 0: one path `M 52 0 L 100 0 L 100 100 L 0 100 L 0 0 L 48 0`; clicked at 0, 0: `M 2 0 L 100 0 L 100 100 L 0 100 L 0 2`. The curve `M 0 0 C 0 40, 100 40, 100 0`, clicked at 50, 30: `C 0 19.464883, 23.680104 29.457724, 47.99379 29.978524` and, from 52.00621 29.978524, its mirror image.

## The three anchor tools

**What they reach.** All look through every `path` at any depth of groups, selected or not, *undermost first*. Not: other types; what is locked, or in a locked group or layer; what is hidden, or in a hidden group or layer; a path whose frame cannot be turned back; a path inside a transformed element, unless that wrapper is the innermost entered container. Something lying on top does not matter: they work through it. Distances are measured where the path is drawn, in **px** of the screen, so 8 px are 4 pt at a zoom of 2.

If nothing is within reach, nothing happens; the selection stays. Each change is one step and touches `d` only.

### Add anchor

At the press. The nearest place on any segment of any path, if it is **at most 8 px** away; of equal ones the first. Distance and place t on a segment, mapped to the document:
- line, and `Z` when it is longer than 10⁻¹²: the foot of the perpendicular, t held to 0–1;
- `C`, `Q`: the best of the 51 places t = 0, 1/50 … 1 (the first of equals); then, on the interval from 1/50 before it to 1/50 after it (held to 0–1), 20 rounds of thirds: m₁ = l + (h−l)/3, m₂ = h − (h−l)/3, and if the point at m₁ is nearer than that at m₂ then h = m₂, else l = m₁. t is the middle of what is left. The curve's points are the sums over the control points with the weights (1−t)³, 3(1−t)²t, 3(1−t)t², t³, or (1−t)², 2(1−t)t, t²;
- `S`, `T`, `A` are not found.

The segment is split there: `L` into two `L`, `C` into two `C` and `Q` into two `Q` by De Casteljau, `Z` into an `L` to the new anchor and the `Z`. The curve does not change its form. A press on an anchor adds a second one on top of it. The selection stays, and a partial one keeps its old numbers.

*Example.* `M 0 0 Q 50 50, 100 0`, pressed at 50, 25: `Q 25.000107 25.000107, 50.000214 25 Q 75.000107 24.999893, 100 0`. The digits come from the rounds of thirds.

### Delete anchor

At the press. The first path, from the undermost, that has an anchor **at most 8 px** away; in it the first such command end in the order of `d`, not the nearest.

Only the ends of `M`, `L`, `C` and `Q` can be found; those of `S`, `T` and `A` cannot. A subpath here begins at an `M` only: what follows a `Z` without an `M` still belongs to it. Count its anchors: one for each `M`, `L`, `C` and `Q`, less one when the subpath has a `Z` and its last end lies on the start (within 10⁻⁶).

- **Two or fewer:** the whole subpath goes. If the whole path then has fewer than two anchors, the element is deleted, and its entry in the selection falls away.
- **The start of an open subpath** (one without a `Z`, even if it comes back to its start), or of one closed by a bare `Z`: the end of the first segment becomes the new `M`, and the first segment goes.
- **The start of a subpath with a `Z` whose last segment returns to it** (or that last end): the end of the first segment becomes the new `M`; the first segment goes; the last segment and the first are merged into one, which ends at the new start.
- **The last anchor**, or the last before a `Z`: its command goes.
- **Any other:** its command and the next are merged.

**Merging** command A (from p to the deleted anchor) and command B (from it to the end q): two `L` give `L q`. Otherwise a `C` that ends at q; its first handle is A's first handle: x1 y1 of a `C`, p + ⅔(c − p) for a `Q` with the control point c, p itself for an `L`; its second is B's second: x2 y2 of a `C`, q + ⅔(c − q) for a `Q`, q for an `L`. No curve is fitted: handles keep their length, so the form changes. If B is an `S`, `T` or `A`, A goes and B stays as it is written; if such a command is the first segment and the start is deleted, the whole subpath goes.

Afterwards the path is selected whole; its entry goes to the end of the selection, and other entries stay. Where a layer or group that holds the path is selected, that entry stands for the path too, and none is added.

*Examples.* `M 0 0 Q 30 30, 60 0 Q 90 −30, 120 0` without 60, 0: `C 20 20, 100 −20, 120 0`. The closed triangle 0,0 – 100,0 – 0,100 `Z` without 0, 0: `M 100 0 L 0 100 Z`.

### Anchor point (convert)

The press looks for what is **less than 8 px** away: first handles, in all paths, undermost first, anchor by anchor, the incoming before the outgoing (a handle within 0.01 of its anchor is none); then, if there is none, anchors in the same order. The first one found is taken. **The path shows all the time what a release at the pointer would give**, always reckoned from the path at the press, so nothing adds up. While the button is down, the handles of the anchor that is held are drawn too. The release decides:

| taken | drag from press to release | result |
|---|---|---|
| a handle | more than 0.5 px in x or in y | the handle moves by the drag (turned back into the path's own coordinates). The opposite handle stays: the anchor becomes a cusp |
| a smooth anchor (it has a handle) | at most 3 px long, also a click | a corner: both handles go onto the anchor |
| a smooth anchor | more than 3 px long | new handles in the place of the old ones, as from a corner |
| a corner | more than 1 px long | smooth: the outgoing handle goes to the point of the release h, in the path's own coordinates, the incoming one to 2a − h, also if the press was beside the anchor a |
| a corner | less | nothing |

When a corner becomes smooth:
- an `L` before it or after it becomes a `C`, whose other handle lies on its own anchor;
- at the start of an open path only the outgoing handle is made, at its end only the incoming one;
- where the last segment before a `Z` returns to the start (exactly), both ends count as one anchor: its last segment gets the incoming handle, the first the outgoing one. The same when such an anchor becomes a corner;
- where a bare `Z` leads back to the start, a `C` for that side is put in before the `Z`, with its first handle on the last anchor. For the last anchor before a bare `Z` no such curve is made: it gets only the incoming handle;
- a `Q` beside the corner stays as it is, and the corner gets no handle on that side.

**Shift at the release** holds the handle to steps of 45° about its anchor, on the page: a handle that was taken as in the Partial Selection tool (TOOLS.md), one pulled out of an anchor with the pointer h itself held about a.

Escape or another tool before the release: the path is again what it was at the press, and there is no step. The selection stays.

*Examples.* `M 0 0 L 100 0 L 100 100`, from 100, 0 to 130, 10: `C 0 0, 70 −10, 100 0 C 130 10, 100 100, 100 100`. The closed square of 100, from 0, 0 to 10, −10: `M 0 0 C 10 −10, 100 0, 100 0 L 100 100 L 0 100 C 0 100, −10 10, 0 0 Z`.

## The buffers

The points of a drag and the pen's anchors are held in named buffers, which are not a part of the document.

| in the YAML | meaning |
|---|---|
| `buffer.push {buffer, x, y}`, `buffer.clear {buffer}`, `buffer_length(name)` | add a point, empty it, count (0 if unknown) |
| `anchor.push {buffer, x, y}`, `anchor.pop`, `anchor.clear`, `anchor_buffer_length(name)` | a corner is added, the last one goes, all go, count |
| `anchor.set_last_out {buffer, hx, hy}` | the last anchor's outgoing handle there, its incoming one opposite |
| `anchor_buffer_close_hit(name, x, y, r)` | true with two or more anchors and x, y at most r from the first |
| `anchor_buffer_hit(name, x, y, r)` | true with a handle or an anchor at most r from x, y |
| `anchor.take {buffer, x, y, radius}`, `anchor.move_taken {buffer, x, y, shift}` | what is there is held (*Pen*, *What is held*); it moves by as much as x, y is from there, and the place of the last anchor goes into `last_x`, `last_y` of the tool that the buffer is named for |
| `doc.add_path_from_buffer` | fits the points: `fit_error` (4 if missing), `close`, `keep_selected` (only false leaves the selection as it was); nothing with fewer than two points. Only when `stroke_brush` is given at all, even null, does the stroke follow the paintbrush's rules |

## Recognising shapes

jas does not turn a drawn line into a rectangle, circle or arrow. No tool, menu or panel offers it.

## Where jas and the words of the YAML differ

| the YAML says or hints | jas |
|---|---|
| a new brushed stroke has the brush's `size` | only a `size` in the overrides counts |
| the blob brush's Fidelity simplifies the finished outline | it smooths the drag |
| the blob brush's tip follows a calligraphic brush, on the canvas and in the cursor | only the three options count |
