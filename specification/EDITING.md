# Editing the selection

This page says in depth what the edits do to elements: moving, copying, hiding, grouping, changing parents, scaling, painting, simplifying, masking, symbols, and the drop in the Layers panel. OP_LOG.md owns the verbs' parameters and refusals, DOCUMENT.md how an element or a control point is moved, LIVE.md live elements, SELECTION.md what is selected afterwards.

## What holds for all edits

**An edit works on what is selected.** A selected element that is invisible is moved, painted, grouped and deleted like any other; one that is locked is not (not so yet: *Locked elements*, below). An empty selection does nothing. (`move_by_ids` and `copy_by_ids` name their elements by id and pass over what is locked: SELECTION.md, *The verbs that name an element*.)

**Covered entries**, elements selected together with an ancestor, are never left by a command (not so yet: SELECTION.md, *The order and the tidying of the selection*). A document that arrives as JSON can hold them. Then:

- Moving, deleting, grouping, ungrouping and the edits of paint count them once, through their ancestor.
- **Scale, rotate, shear, Lock, Hide and the edits of masks act on every entry**, so a covered element is scaled by itself and once more through its ancestor.
- `copy_selection` copies every entry too: the covered element gets a copy beside it inside its group, and the group a copy above it, which holds the members as they were before.
- The boolean operations do nothing (BOOLEAN.md).

An entry whose element is gone is passed over, except where told below.

**There is an undo step exactly when the document is different afterwards, the selection included.** Moving by 0 makes none, unless an instance, a transformed, recorded or generated element without a transform is moved, also one in a selected group: it gets {1, 0, 0, 1, 0, 0}. None comes from turning a gray to grayscale, or unlocking when nothing was locked. Locking an element that is locked already makes one, because the selection becomes empty; so does Show All when nothing was hidden but something was selected.

## Locked elements

**A locked element is not changed.** The maintainer ruled on 2026-07-28 that locked means immutable: no operation changes an element that is locked, itself or by what it stands in, even when it has come into the selection. The ruling names deleting; moving, by drag and by the arrow keys too; grouping and ungrouping; the boolean operations; giving a fill, a stroke or a brush; dragging an anchor; and Align.

> **Not so yet (ruled 2026-07-28).** Clicks, marquees and Select All pass over what is locked, but most edits do not ask for the lock. A locked element that is chosen by its square in the Layers panel is painted and deleted like any other, also in a locked layer. The boolean operations do ask (BOOLEAN.md).

**What the ruling leaves open.** It does not say where the lock is asked: in each edit by itself, or once, at the place through which every change of the document goes. It does not say what an edit does when only some of the selected elements are locked (the boolean operations go on without them), nor what becomes of a locked member of a group that is itself free. And it does not name taking a lock off, showing and hiding, renaming, choosing in the Layers panel, or dragging and duplicating rows there. These work on locked elements too, as LAYERS.md tells. An artboard that is dragged takes the locked elements on it along (TOOLS.md, *Dragging*).

## Moving

Each selected element is moved by (dx, dy) of the page. The move is turned back through the linear parts of all transforms above it, then done as DOCUMENT.md tells under *Moving an element*; partly selected elements move their points. In a layer with the transform {2, 0, 0, 2, 0, 0} a move by 5 adds 2.5 to `x`.

- A selected layer moves its children.
- A partial entry without points moves nothing.
- An original and its instances selected together travel once, not twice (LIVE.md).

## Copying

`copy_selection` puts a copy of each selected element **directly above its original**, moved as above.

- An element selected only by some points is copied whole.
- The child of a transformed element cannot have a neighbour: the whole transformed element is copied, once.
- The copy has no id, and nothing in it or in its masks has one. Its name, lock, visibility and all else stay.
- A copied instance refers to the same original as before, even when that original is copied in the same go: the new pair is not tied together. *Example.* A rect and its plain instance, both copied by (6, 0): the new instance shows the old rect, moved by 6.
- A selected layer is copied to a new layer above it. **`selected_layer` keeps its number**: when layer 0 is copied while layer 1 was active, the copy, now layer 1, is the active one.

## Deleting, locking, hiding and back

Deleting is told in DOCUMENT.md. Lock and Hide write the flag on the selected elements themselves, never on what is in them.

**Show All** makes `preview` of every element in layers and groups whose own visibility is `invisible`, at any depth, layers included. `outline` stays. **Unlock All** takes every lock off, in the same reach. Neither reaches inside live elements, masks or masters.

## Grouping

**Group** needs two or more selected elements after covered ones have fallen out, and every entry must lead to an element; else it does nothing.

- The elements may stand in different containers, and may be hidden or layers. Locked ones are not grouped (not so yet: *Locked elements*, above).
- The new group stands in **the container of the topmost one**, the last in the order of the document, at the place that one leaves.
- The children stand in the group in the order of the document. The group has no name, no id and no transform.
- Each element keeps its place on the page (*Keeping the place on the page*).
- The child of a transformed element cannot leave it: the whole wrapper goes into the group.
- Containers that become empty stay. `selected_layer` is not corrected when layers are grouped.

*Example.* Layer 0 has the transform {2, 0, 0, 2, 0, 0} and three rects; layer 1 has none and three rects. Selected are `[0,0]`, `[0,2]` and `[1,1]`. The group stands at `[1,1]`; its first two children get the transform {2, 0, 0, 2, 0, 0}.

`wrap_in_group` differs: one element is enough. Its group, too, stands at the place of the topmost one.

## Ungrouping

**Ungroup** replaces each selected group by its children, in its place. It goes one level deep.

- The group's transform is composed outside each child's own (*Keeping the place on the page*). Its name, id, lock and visibility end with it. For its opacity, mode and mask see below.
- An empty group disappears. A locked group stays (not so yet: *Locked elements*, above). A child that is itself locked stays locked and is selected all the same.
- Selected elements that are no groups stay as they are. When no group is selected, nothing happens.
- A group that stands directly among the layers cannot be ungrouped.
- The group that is the child of a transformed element, selected as `[…, 0]`, is dissolved together with the wrapper: the children take the wrapper's place, with its transform and its matrix composed into theirs, and for the rest of its look the same holds as for a group's. The wrapper itself is no group: selected, it stays.

**The group's opacity is handed on** where that leaves the picture as it was: when the group's mode is `normal` and its members do not overlap, each child's opacity is multiplied by it.

> **Not so yet (ruled 2026-07-27).** It is never handed on. Of a group with opacity 0.5 whose two members lie apart, both come out with opacity 1.

**What cannot be handed on exactly is lost, and jas says so.** That can be a mask, isolated blending, a knockout, a mode, or the opacity over members that overlap. The command goes ahead all the same; it is neither refused nor silent. In what form jas says it is not decided.

> **Not so yet (ruled 2026-07-27).** Nothing is said. Opacity, mode and mask of the group are gone, the picture changes, and the person is not told why.

Both hold for Ungroup All, for Flatten Artwork in the Layers panel (LAYERS.md) and for Release of a compound shape (LIVE.md) too.

**Ungroup All** (`ungroup_all`) dissolves every group of the document at every depth, nested layers included, selected or not. A group that stands directly among the layers stays, and the groups in it are dissolved. A group that is locked, or lies in something locked, stays with all groups inside it. Groups in live elements stay. Each element that is left goes from its old containers to its new one in a single step, so instances are corrected once, and one whose original was a dissolved group is not corrected.

## Keeping the place on the page

Whatever gives an element a new parent leaves it where it is seen: grouping, ungrouping, wrapping, moving in the tree, dropping in the Layers panel, copying to the clipboard, pasting. OP_LOG.md gives the formula. The steps that decide the numbers are:

1. Write down the transforms of the ancestors before (outermost first) and after. A missing one is the identity.
2. As long as the first of both lists are equal, drop both. Two numbers are equal here when they differ by at most 10⁻⁹ · max(1, |x|, |y|).
3. B is the product of what is left of the old list, C that of the new one. m = C⁻¹ · B.
4. When C has no inverse, when a number of m is not finite, or when m is the identity within 10⁻⁹, the element's transform stays untouched.
5. Else T′ = m · T, stored as null when it is the identity within 10⁻⁹.

An unlinked mask's `unlink_transform` becomes m · itself (null when that is the identity). A linked mask needs nothing.

**Instances of an element that moved in the tree must not jump.** An instance shows its original with the original's own transform, which has just changed. So for every reference in the document whose target is the moved element itself, in layers, masters, masks and compound operands: T′ = T · m⁻¹, and with an `instance_transform` I: T′ = T · I · m⁻¹ · I⁻¹. The transform of its linked mask's subtree gets I · m · I⁻¹ composed outside, to stay in place too. An instance that itself moved with its original gets its own m first and then this.

*Example.* A rect with an id is taken out of a layer with {2, 0, 0, 2, 0, 0} into a layer without transform. The rect gets {2, 0, 0, 2, 0, 0}. A plain instance of it gets {0.5, 0, 0, 0.5, 0, 0}. An instance with `instance_transform` {1, 0, 0, 1, 30, 0} and `transform` {3, 0, 0, 3, 1, 0} gets {1.5, 0, 0, 1.5, 46, 0}.

## Scaling, rotating, shearing

The edit is a matrix of the page, M = move(`rx`, `ry`) · L · move(−`rx`, −`ry`), where L is the linear part {a, b, c, d}:

| edit | L |
|---|---|
| scale | {`sx`, 0, 0, `sy`}, so e = `rx`·(1 − `sx`), f = `ry`·(1 − `sy`) |
| rotate by θ | {cos θ, −sin θ, sin θ, cos θ}: a positive angle turns **counter-clockwise** on the screen |
| shear horizontal, k = tan(angle) | {1, 0, −k, 1} |
| shear vertical | {1, −k, 0, 1} |
| shear custom, φ = `axis_angle` | R(−φ) · {1, 0, −k, 1} · R(φ), where R(φ) = {cos φ, sin φ, −sin φ, cos φ} |
| shear with an unknown axis | the identity |

**Each selected element is changed where it is seen.** `rx`, `ry` are a point of the page, and M acts on the page. With P the product of all transforms above the element, its own transform T becomes T′ = P⁻¹ · M · P · T. So under a turned or scaled group or layer, too, the element turns about the point of the page that was named. With nothing above it T′ is M · T, and so it is when P has no inverse.

The result is stored as it comes out: turning by 30 and back by 30 leaves {1, 0, 0, 1, 0, 0}, not null. A selected layer gets the transform itself.

*Examples*, on an element without a transform and with none above it, about 5, 5: rotated by 30 it gets {0.866025, −0.5, 0.5, 0.866025, −1.830127, 3.169873}. Sheared by 20 about 5, 6: `horizontal` {1, 0, −0.36397, 1, 2.183821, 0}; `vertical` {1, −0.36397, 0, 1, 0, 1.819851}; `custom` with 30 {0.842396, 0.090993, −0.272978, 1.157604, 2.425885, −1.400585}. The rect 10, 20, 100 by 50 in a group {0, 1, −1, 0, 300, 0} has its middle on the page at 255, 60; turned by 180 about it, it gets {−1, 0, 0, −1, 120, 90}, a half turn about its own middle.

### Strokes and corners

Written into the transform, a scale also scales what is painted. The two switches undo that, by changing the element's own numbers:

- **Scale Strokes off** (`scale_strokes` false): the `width` of every stroke on shapes and texts in the element, at any depth of groups, is divided by √|`sx`·`sy`|. A 3 pt stroke scaled by 2 and 8 becomes 0.75; by −2 and 2, 1.5. Dashes, the strokes of live elements (and inside them) and of text pieces stay.
- **Scale Corners off** (`scale_corners` false): `rx` of every rect in the element, not inside live elements, is divided by |`sx`|, `ry` by |`sy`|. Radii 4 and 4 under 2 and 8 become 2 and 0.5.
- When a factor is 0, neither is done.

With `wrap` true, as the Scale tool and its dialog do it, see LIVE.md, *How scaling makes them*, also for the corners under a wrapper: with Scale Corners off they are corrected only when the new scale is joined to the wrapper that is there. Rotating and shearing never make a wrapper.

## Fill and stroke

Paint reaches every leaf under a selected element through groups and layers (DOCUMENT.md, *Fills and strokes*). **How far it goes into a transformed element differs:**

| edit | in a transformed element |
|---|---|
| swap of fill and stroke, swap of arrowheads | every leaf in it |
| setting a fill, invert, complement, grayscale, opacity | its child when that is a leaf (or again a transformed element); a group in it is not reached |
| promote, demote, the brush | not reached: nothing changes |

**Setting a fill:** a line gets none; an instance or compound shape gets a fill of its own; pieces of a text lose theirs, and those that then say the same are joined (`ab`, `cd` in blue and `ef` bold and green become `abcd` and `ef`). A gradient on the fill stays and still covers it, so the change cannot be seen until the gradient goes.

**Swap** (Shift+X) works on each leaf by itself:

- **Fill and stroke both there:** the two colours change places. Each side keeps its opacity, and the stroke its width and form.
- **Only one there:** it changes sides with its colour and opacity. A new stroke is 1 pt, `butt`, `miter`, without dashes and arrowheads.
- **Gradients** change sides as well. A side with a gradient but no solid paint counts as having the colour of the gradient's first stop, with opacity 1 whatever the stop's is, and as a stroke 1 pt wide and plain. So such a shape can count as having both paints.
- **Only one there, on something that is not closed** (a polyline, a path with an open piece) or on an instance: unchanged. **A line:** always unchanged.
- **Text:** first the text's own paint, as above. Then each piece that has a fill or a stroke of its own swaps what it wears in the same way, `none` counting as no paint and what it does not say itself being the text's old paint. A piece whose stroke came from the text, or that had none, takes the width and form of the text's stroke before the swap (1 pt and plain if there is none), without arrowheads. What then equals the text's new paint is left out of the piece; pieces that have become alike are joined.

**Invert, Complement, Grayscale** and the opacity change only the solid paint, also when a gradient lies over it; the gradient stays. OP_LOG.md has the formulas. *Examples.* #336699 inverted is #cc9966, its complement is #996633. A text with a red fill and no stroke has a piece with a blue fill: afterwards the text has a red stroke of 1 pt and no fill, the piece a blue stroke of 1 pt.

**Gradients made and undone** (DOCUMENT.md, *Gradients*): a line has no fill to promote, texts and containers take no gradient. A shape without a stroke whose stroke is promoted gets a `stroke_gradient` while `stroke` stays null, so it is not painted yet; demoting it then makes a 1 pt stroke of the first stop's colour. Promoting a solid paint and demoting it again gives what was there before.

**Arrowheads swapped:** the start and end arrowhead and their two scales change places on every stroke. An element without a stroke stays.

**A brush given** (`stroke_brush`): a path without a stroke also gets a black one of 1 pt. **A line, and a polyline of two or more points, becomes a path** `M L …` with the same paint and common fields. Taking the brush away does not turn it back, and does nothing to a line. `stroke_brush_overrides` turns lines into paths too, but makes no stroke. Other types are passed over.

## Simplify

Simplify redraws straight pieces as few cubic curves, which turns an outline of many small corners into a smooth one. **It is the item Simplify of the Object menu** (APP.md) and works with a precision of 0.5 pt; the operation `simplify` takes any (OP_LOG.md). It is one undo step, and none when nothing changes. No other command simplifies by itself.

> **Not so yet (bug 57).** The Mac app does not show the item. The operation it has loses the beginning of a path that starts with a curve.

It works on **selected polygons and paths themselves**; what lies in a selected group, polylines and all else stay. `precision` is measured in the element's own coordinates, as *Fitting cubics to a stretch* tells.

**A polygon** becomes a path of one closed run, with `fill_rule` `nonzero`, its paint, gradients and common fields.

**A path** keeps its `fill_rule`, gradients, width points and brush, and **every curve in it stays as it is.** Only its straight stretches are redrawn:

- **A piece is closed here when it has a `Z`,** and only then, also when its last side comes back to the `M`.
- **A closed piece of straight sides only** is one closed run. When its last `L` comes back to the `M`, that point counts once.
- **In every other piece** the `M` stays where it is, a `Z` stays, and each stretch of straight sides between two curves, or between a curve and an end of the piece, is an open run. Its points are the anchor where it begins (the `M` or the end of a curve) and the ends of its `L`. In a closed piece the straight side from the last anchor back to the `M` belongs to the last run; a run never goes on over the `M`. When in a closed piece the last `L` comes back to the `M` already, that point counts once.
- Each run is fitted as below, and what comes out takes its place. A run of one side stays as it is. **A piece in which no run gives a curve keeps its commands as they are**; when that is so with all of them, nothing has changed.
- Whether a straight side back to the `M` is drawn by the `Z` alone or by an `L` before it is free.
- `C`, `Q`, `S`, `T` and `A` are copied as they are.
- An `M` with nothing after it, or only a `Z`, stays.

*Examples.* `M0,0 C10,0 20,10 20,20 L20,40 L0,40 Z` stays as it is: the points of its run, 20,20 20,40 0,40 0,0, are all ends or corners. Of `M0,0 L10,0.1 L20,0 C30,0 40,10 40,20 L40,30 L40,50` the first two sides become `C`, all else stays: `M0,0 C… 20,0 C30,0 40,10 40,20 C40,30 40,40 40,50`. (The two sides from 40,20 lie in one line and become one curve that is straight.)

### Fitting one run

1. Two points: `M`, `L`, and `Z` if it is closed.
2. **Corners** are the points where the direction turns by more than 30° (the dot product of the unit directions in and out is below cos 30°). **A point whose neighbour lies nearer than 10⁻¹² is no corner**, whatever the direction does there. The ends of an open run are no corners.
3. The run is cut at its corners. An open run goes from its first point through the corners to its last; a closed one from its first corner round to that corner again; a closed one without corners from its first point round to it again.
4. Each stretch of two points becomes an `L`; a longer one is fitted with cubics as below. A closed run ends with `Z`, after it has come back to its first point. An open run is written without its first point where a curve or the `M` has brought the piece there already.

*Examples.* The square 0,0 10,0 10,10 0,10 becomes `M0,0 L10,0 L10,10 L0,10 L0,0 Z`. With one more point 5,0 in the first side, that side becomes `C3.333333,0 6.666667,0 10,0`. The same square as a path that repeats its first point, `M0,0 L10,0 L10,10 L0,10 L0,0 Z`, stays as it is, so a second Simplify does nothing.

### Fitting cubics to a stretch

Points d₀ … dₙ. The end tangents are t₁ = unit(d₁ − d₀) and t₂ = unit(dₙ₋₁ − dₙ).

1. **Two points:** one cubic with handles d₀ + t₁·s/3 and dₙ + t₂·s/3, s being the distance.
2. **Parameters:** uᵢ = length along the points up to dᵢ, divided by the whole length. If all points lie on one another, the stretch is one cubic with all its points there.
3. **Handles:** with B₀ = (1−u)³, B₁ = 3u(1−u)², B₂ = 3u²(1−u), B₃ = u³ for each point, A₁ = t₁B₁, A₂ = t₂B₂ and r = d − d₀(B₀+B₁) − dₙ(B₂+B₃), sum over all points c₀₀ = A₁·A₁, c₀₁ = A₁·A₂, c₁₁ = A₂·A₂, x₀ = A₁·r, x₁ = A₂·r. Then det = c₀₀c₁₁ − c₀₁², α₁ = (x₀c₁₁ − x₁c₀₁)/det, α₂ = (c₀₀x₁ − c₀₁x₀)/det; both 0 when |det| is not above 10⁻¹²·c₀₀c₁₁. (For three points in one line it would be 0 but for the last digits, and dividing by them can throw a handle far beyond the end. The drawing tools keep their own rule: TOOLS_DRAWING.md, *Curve fitting*.) If either is below 10⁻⁶·s, with s the distance from d₀ to dₙ, both are s/3. The handles are d₀ + t₁α₁ and dₙ + t₂α₂.
4. **Error:** the greatest **squared** distance between an inner point dᵢ and the curve at uᵢ. Of equal ones the last counts; where two differ by less than a billionth of the greater, either may be taken.
5. Error below `precision` (not squared): the cubic is taken.
6. Else, if the error is below `precision`²: up to four times, improve each u by u − ((q−d)·q′)/(q′·q′ + (q−d)·q″), where q is the curve at u; do steps 3 and 4 again; take the cubic as soon as the error is below `precision`.
7. Else cut at the worst point dₘ. The tangent there is t = unit((dₘ₋₁ − dₘ) + (dₘ − dₘ₊₁)). The left part is fitted with t₁ and t, the right part with −t and t₂.

With `precision` 0 there is one cubic between every two points.

*Example.* A regular polygon with 24 corners and radius 20 about the origin, the first at 20,0, with precision 0.5, begins `M20,0 C19.040883,7.285216 16.75123,13.422684 10,17.320508 C−3.0905,24.878312 −20,15.115607 −20,0`.

## Masks

What a mask holds is in DOCUMENT.md, how it is painted in CANVAS.md, the panel in PANELS.md.

- **Make** gives each selected element without a mask an empty group as its mask, linked. With `clip` true the element is then wholly hidden until something is drawn into the mask. Groups and layers can have one. Elements that have a mask keep it.
- **Release** takes the mask away; its drawing is gone. `toggle_mask` releases only when all selected elements have one; else those without get one.
- **Clip, Invert:** written on every selected mask.
- **Disable, Unlink:** the first entry of the selection whose element exists decides; its opposite is written on all masks of the selection. When it has no mask nothing happens.
- **Unlinked:** `unlink_transform` keeps the element's transform of that moment, and from then on the mask stays put when the element is moved, scaled or turned. **Linked again:** `unlink_transform` is null, and the mask is drawn under the element's present transform. It may jump.

The Opacity panel shows a mask only when **every** selected element has one. Its Clip, Invert and Link show the first element's mask.

**Editing a mask.** While a mask is being edited, new drawings go on top into the mask's subtree (when that is a group or layer) and not into the active layer; the masked element stays selected. (Not yet those of the Blob Brush: TOOLS_DRAWING.md, *What all making tools share*. A new text goes into the active layer.) Escape first ends the mask's isolated view, then the editing. If the element or its mask goes, editing ends.

## Symbols and references as edits

LIVE.md says what each does. As edits they have these traits:

- New Symbol and Make Instance need exactly one element, selected whole; a partial entry does not do.
- `make_symbol` can take a group or a layer. An id that is there stays, and `master_id` is then not used.
- **Making a symbol, `redefine` and `detach` do not touch the selection.** The entry at the path stays, of the same kind, and now names the reference or the copy.
- New references go on top of the active layer, even if the master does not exist. Without a layer nothing happens. For a locked layer see LIVE.md, *Symbols and masters*.
- They are placed by their own transform alone: the layer's transform acts on them as on everything in it.

Newly drawn or placed elements in general go on top of the layer `selected_layer`, a number too great meaning the last layer. A locked or hidden layer takes no new drawing (TOOLS_DRAWING.md).

## Dropping rows in the Layers panel

Rows (tree paths) are dragged and dropped on a row, at a height from 0 (its top edge) to 1. **The panel shows the topmost element first, so "before" a row in the panel means above it in the drawing**, at a higher index.

| the height is | zone | new parent | index in it |
|---|---|---|---|
| less than the edge | `before` | the row's parent | the row's place + 1 |
| from the edge to less than 1 − edge | `into` | the row | the number of its children: on top |
| else | `after` | the row's parent | the row's place |

The edge is 0.25 for a group or a layer, and 0.5 for every other row, so that those have no `into`. Heights below 0 and above 1 count like the edges. **The index counts only those children of the parent that are not being dragged**: each child of this parent that is itself a dragged row and stands below the place makes it one less. A child that only goes along with a dragged row above it does not.

The drop is refused when one of these holds:

1. The new parent is a dragged row or lies in one.
2. The new parent is locked, itself or from above.
3. The new parent is of the wrong kind: a layer may only go among the layers or into a layer; anything else only into a layer or a group. So a rect dropped above a layer's row is refused, and so is a drop beside the child of a transformed element.
4. A search or a type filter is on.

Dragged rows inside other dragged ones do not count for the kind.

*Examples.* A layer holds four elements, the second a group of two. The undermost is dropped at 0.49 on the third: `before`, parent `[0]`, index 2. At 0.5: `after`, index 1. On the group at 0.25: `into`, parent `[0, 1]`, index 2; at 0.75: `after`, index 0.

A drop that is not refused does what `move_elements` does with the same parent and index: the elements stand side by side in the order of the document and keep their place on the page. A row anywhere inside a transformed element stands for the whole of it. **Into a group inside a transformed element nothing can be moved:** the drop is not refused, but nothing happens. Locked elements can be dragged, also out of a locked parent.

## What the YAML says otherwise

Of a group selected together with a group in it, the description of Ungroup says that both are dissolved: jas dissolves the outer one only.
