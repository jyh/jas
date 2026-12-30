# Boolean operations

This page says what the nine operations of the Boolean panel make of the selected elements, whose paint the results wear, what the options change, how compound shapes come in, and how the arithmetic on polygons arrives at its points. It leans on LIVE.md, which owns *From an element to rings* and everything about compound shapes once they exist, and on DOCUMENT.md.

## Which elements take part

An operation needs **at least two selected elements that are children of one and the same group or layer**. Else nothing happens: with one element, with elements of different parents, with layers at the top of the document, or when an entry of the selection leads nowhere. **Covered entries do not fall out here:** a group selected together with one of its own members is a case of different parents. No command should leave such entries (not so yet: SELECTION.md, *The order and the tidying of the selection*).

The **operands** are the selected elements in the order of the document, whatever the order of the selection. An element selected only by some points takes part whole. Visibility is not looked at: a hidden operand is used and consumed like any other. A locked element is neither changed nor consumed (not so yet: EDITING.md, *Locked elements*).

**When an operation takes an original away** whose instances stay, jas asks first, as Delete does (not so yet: LIVE.md, *What depends on what*).

Each operand is turned into rings (LIVE.md). For these operations:

- Rounded corners are ignored; curves become straight pieces and stay so in the result.
- A line, a text and an **instance** give an empty area. They are consumed all the same, and jas does not say so: after Union, Divide or Crop a text among the operands is gone, and so is one behind the topmost operand in Trim or Merge.
- A group gives the union of its leaves, a compound shape its result.

An operand's mask and opacity do not change its area.

## What each operation makes

| operation | results |
|---|---|
| `boolean_union` | one: the area of all operands together |
| `boolean_intersection` | one: what all of them cover |
| `boolean_exclude` | one: what an odd number of them covers |
| `boolean_subtract_front` | each operand but the topmost, less the topmost, which is gone |
| `boolean_crop` | each operand but the topmost, only where the topmost covers it; the topmost is gone |
| `boolean_subtract_back` | each operand but the undermost, less the undermost, which is gone |
| `boolean_divide` | one for each region with a different set of covering operands |
| `boolean_trim` | each operand less all operands above it; the topmost stays the element it is |
| `boolean_merge` | as Trim, then those with the same fill colour are united |

**The results replace the operands.** They stand side by side in the operands' parent, beginning at the place of the undermost operand, and are all selected, whole. A result without area is left out. When no result is left the operands are gone, and nothing is selected. It is one undo step.

**The topmost operand of Trim and Merge** is not worked on, as nothing lies above it. It stands above the other results, selected with them, and is the element it was: a circle a circle, a group a group, a text or a line still there, with its gradient, name, id and transform. In Merge this ends when it is united with another.

The operation `boolean_union` (OP_LOG.md) always works with the plain options (below); the nine buttons of the panel use the options that are set.

**In which order it is computed** matters for the exact points. Union, Intersection and Exclude start with the undermost operand and join the next ones one by one. Trim takes from each operand the ones above it, one by one, from the nearest up.

### Divide in steps

A list of regions, empty at first, is built operand by operand, the undermost first. For a new operand N:

1. Each region R of the list is replaced by R ∩ N, which now belongs to N, followed by R − N, which belongs to whom it did. Empty ones are left out.
2. What is left of N outside all regions is put at the end, belonging to N.

The results stand in the order of this list. A region in several parts is one result. Each wears the paint of the operand it belongs to, so of the topmost one that covers it.

*Example.* A and B above it overlap: the results are A ∩ B with B's paint, A − B with A's, B − A with B's.

### Merge in steps

After trimming, the undermost result takes in every later one with the same fill, then the next that is left does so, and so on.

- "Same fill" means the same colour. The opacity is not compared, and **the results need not touch**.
- A result without a fill joins nothing. Neither does a topmost operand without an area, such as a text, whatever its fill.
- The united one stands in the place of the undermost. It has the undermost's fill with its opacity, and the stroke of the topmost one that joined.

## What the results wear

**Paint** is that of the operand as the drawing shows it: a group's is that of its first leaf, a transformed element's that of its child. An empty group has no paint, and its own opacity and mode.

**A gradient is part of the paint:** a result that wears an operand's fill or stroke wears its gradient too.

> **Not so yet (ruled 2026-07-27).** Gradients are lost in every result that is worked out; the solid paint beneath them comes to light. So an operand with only a gradient gives a result without that paint.

**A result of a single operand** (Subtract Front, Subtract Back, Crop, Divide, Trim, an unmerged one of Merge) wears that operand's name, id, opacity, mode, lock, visibility, mask, `tool_origin` and transform.

- In Divide an operand with one region passes on its id. **When it has several, each region gets a new id, also when the operand had none**, and also when it is a group with several leaves.
- In Subtract Front, Subtract Back, Crop and Trim a path that has width points or a brush keeps them, with the brush's overrides, and its result is an `evenodd` path even with a single ring. For a group its first leaf decides, when that is a path. The child of a transformed element loses them, and in the other operations they are always lost.
- For a group with a single leaf these fields are the leaf's own, but the opacity is the product of the opacities from the group down to the leaf, and the mode is the group's. For a group with several leaves, see next.

**A result of several operands** (Union, Intersection, Exclude, merged ones), and of a group with several leaves, looks at all leaves of these operands:

| field | value |
|---|---|
| fill, stroke | the topmost operand's (Merge: see above) |
| opacity | the topmost operand's; for a group the product of the opacities from the group down to its first leaf |
| mode | the topmost operand's |
| transform, lock, visibility, mask, `tool_origin` | the common value, if all leaves have the same; else the plain value |
| name | the common name, if all leaves that have a name have the same; else none |
| id | a new one if any operand or leaf had an id, not counting groups inside an operand; else none. For a single group with several leaves: none, but see Divide above |

*Examples.* An unnamed rect and one named "B" unite to "B"; "A" and "B" to a result without a name. A group of opacity 0.5 whose first leaf has 0.5 gives 0.25.

A line or text as the topmost operand of a Union adds no area, but its paint counts: rect, line and text united give the rect's area in the text's fill.

### One ring or more

A result with one ring becomes a **polygon**. With more rings (holes, separate parts) it becomes one **path** with `fill_rule` `evenodd`, for each ring `M L … Z`. Rings of fewer than three points are left out.

### Operands with transforms

- **All leaves of all operands wear the same transform, and no group among them has one:** the arithmetic runs on their own coordinates, and the results carry this transform.
- **Else** every operand is first put under its transforms, up to but without those of the common parent. A result whose fields, by the rules above, include a transform is brought back through its inverse, so that it lies in the right place while wearing it. If the transform has no inverse it is dropped.

*Example.* The rect 0, 0, 12 by 12 with {2, 0, 0, 2, 0, 0}; above it the rect 0, 0, 30 by 6 without transform. Subtract Front gives the polygon 0,3 12,3 12,12 0,12 with {2, 0, 0, 2, 0, 0}.

## The options

They belong to the state, not to the document's file, and are set in the Boolean Options dialog. One that is missing or of a wrong type counts as its plain value.

| state key | plain value | effect |
|---|---|---|
| `boolean_precision` | 0.0283 pt | how fine an **ellipse** is cut (LIVE.md), and the tolerance of the next option. Curves of paths always have 20 pieces |
| `boolean_remove_redundant_points` | false | leaves out points that lie on a straight side |
| `boolean_divide_remove_unpainted` | false | Divide leaves out results with neither fill nor stroke |
| `boolean_apply_simplify_after_op` | false | simplifies the results (EDITING.md, *Simplify*); they become paths, and curves become curves again. The topmost of Trim and Merge is simplified too when it is a polygon or a path |
| `boolean_simplify_precision` | 0.5 pt | the precision for that |

All five hold in the Mac app as in the web app.

> **Not so yet (bug 45).** The Mac app does not simplify: the box can be ticked there, but nothing reads it. The web app does as said here.

**Removing redundant points** comes before a result is brought back through its transform, simplifying after it. In each ring a point is dropped when it is nearer than the precision to the straight line through its two neighbours, or when these two neighbours coincide. All points are judged once, by the ring as it was before. If fewer than three would remain, the ring stays as it was. The untouched topmost of Trim and Merge keeps all its points. Without this option **points stay on straight sides wherever sides of the operands met or crossed**.

*Example.* The rects 0, 0, 30 by 20 and 10, 5, 20 by 15 united: `0,0 30,0 30,5 30,20 10,20 0,20`. With the option: `0,0 30,0 30,20 0,20`.

The precision has no say in the arithmetic itself; its grid is far finer.

## Repeat and Reset

**Repeat Boolean Operation** does the last of the nine operations, or of the four compound ones, again on the present selection, with the present options. Make, Release and Expand are not remembered. Without a remembered one, it does nothing. **Reset Panel** forgets it, so that Repeat does nothing until the next operation; it leaves the options as they are.

## Compound shapes from the panel

Alt+click on one of the four shape modes makes a compound shape with that operation; Make Compound Shape makes one with `union`. LIVE.md says what it holds and shows, and how Release and Expand take it apart. For the panel:

- The operands must have the same parent, as above. **Layers at the top of the document are allowed here** and become operands.
- Paint, opacity and mode come from the topmost operand. **The compound stands where the undermost stood**; the YAML speaks of the frontmost one's place.
- The operands go in as they are, with their gradients, ids, names, locks and transforms.
- Expand makes **one** element of each compound shape, a polygon or a path as under *One ring or more*, so a hole stays a hole, and the name and the id stay. It always cuts ellipses with the plain precision 0.0283. The Expand button works on compound shapes only.

## The arithmetic on polygons

All operations, compound shapes too, are put together from four functions of two areas a and b: union, intersect, subtract (a less b) and exclude. b is read by the even-odd rule, a by that or by the nonzero rule. Results are read by the even-odd rule.

A plain and exact way to get the same rings in the same order:

**1. The grid.** Let D be the diagonal of the smallest box around all points of a and b. Without points, or with D = 0, the result is empty. The grid step is g = 2^⌈log₂(10⁻⁹ · D)⌉. Every coordinate is rounded to the nearest multiple of g, halves away from zero. Equal neighbours are dropped, a last point equal to the first too, then rings of fewer than three points.

**2. Making the sides meet.** This is done for a alone, for b alone, and after step 3 for both together. Count in grid steps from the top left corner (smallest x and y) of the box of what is treated, so that all numbers are whole.

- An edge from p to q **passes a point** c when c lies in the box of p and q and |t| < w, where d = q − p, t = 2·(d.x·(c.y − p.y) − d.y·(c.x − p.x)) and w = |d.x| + |d.y|; also when |t| = w and t = d.x − d.y. Every edge that passes a known point gets it as a new point between its ends. The known points are all points of all rings, and later the crossings.
- Where two edges cross or touch, the crossing, rounded to the grid (halves upward, counted from the edge's end with the smaller x, then y), becomes a known point.
- Both are repeated until nothing changes, at most 16 times.

After that, edges meet only in common ends or are equal.

**3. The fill rules.** Under **even-odd** each ring of a side is cleaned by itself, by its own even-odd area. Under **nonzero** all rings of a are taken together. In both cases only the edges stay that have the area on exactly one side, each once. When every edge stays and no point occurs twice, the rings remain as they were given. Else they are chained anew:

- Number the points in the order in which the rings name them for the first time. Order the edges by the smaller number of their two ends, then by the greater. Turn each edge from p to q so that the area lies on the side (p.y − q.y, q.x − p.x) of it, which is the right-hand side on the screen.
- Begin a ring with the first unused edge in this order. At its end, w being the angle atan2(dy, dx) of the way back, go on with that edge leaving the point whose angle is the greatest one smaller than w; if none is smaller, with the greatest of all. Stop when that is the edge the ring began with.

Two equal rings of one side that are read even-odd cancel out in step 4.

**4. Which edges stay.** Take each edge once, whichever ring and direction it comes from. It stays when the result covers exactly one of its two sides.

**5. Chaining.** Each edge that stays has a left end (smaller x, for equal x smaller y) and a right end. List all ends, sorted by x, then y, then right ends before left ends, then the slope dy/dx of their edge, the vertical last.

- Begin with the first end in the list that is not used, and write down its point.
- Go along the edge to its other end. Both are used now.
- Among the ends at that same point, go on with the next unused one further down the list; if there is none, with the nearest unused one before it. Write down the point and repeat.
- When the point has no unused end left, the ring is done. Begin the next one, until all ends are used.

**6. Rings that touch themselves.** Go through the ring's points; at the first one that was there before, the points from its first place up to here form a ring of their own and are taken out. Both parts are treated in the same way. The part taken out comes first in the result.

**7. Tidying.** Along each ring a point is dropped when it is within 4 grid steps, in x and in y, of the last one kept, and at the end those that near to the first one. Rings of fewer than three points go.

So a ring begins at its leftmost point (of several the one with the smallest y), and as a rule goes clockwise on the screen. When one of the two areas is empty there is nothing to chain: union and exclude give the other area, subtract gives a, intersect nothing. The rings then stand as step 3 leaves them, so with a simple shape the points stay in the order in which they were given, and only step 7 follows. This happens often: a line, a text or an instance among the operands is an empty area.

*Examples.*

| a | b | function | rings |
|---|---|---|---|
| square 0,0 to 10,10 | square 5,5 to 15,15 | union | 0,0 10,0 10,5 15,5 15,15 5,15 5,10 0,10 |
| square 0,0 to 10,10 | square 10,0 to 20,10 | union | one: 0,0 10,0 20,0 20,10 10,10 0,10 |
| the same two | | intersect | none |
| square 0,0 to 10,10 | the same square | exclude | none |
| square 0,0 to 10,10 | square 10,10 to 20,20 | union | two: the second square, then the first |
| square 0,0 to 30,30 | square 10,10 to 20,20 | subtract | two: the outer, then the hole 10,10 20,10 20,20 10,20 |
| 0,0 20,20 20,0 0,20 (crosses itself) | none | union | two triangles that touch in 10,10, by either rule |
| squares 0,0 to 10,10 and 5,0 to 15,10 | none | union, `nonzero` | one, from 0,0 to 15,10, with points at 5 and 10 on both long sides |
| squares 0,0 to 30,30 and 10,10 to 20,20, both the same way round | none | union, `nonzero` | the outer square only; if the inner goes the other way round, it stays as a hole |

## What the YAML says otherwise

- The dialog's text says the precision also governs the cutting of Bézier curves. It does not: see *The options*.
- Exclude is described as the region covered by exactly one operand; with three or more it is an odd number of them.
- Merge is described as uniting touching results in the frontmost one's paint: see *Merge in steps*.
- The option's name speaks of Divide and Outline. There is no Outline operation.
