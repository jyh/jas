# Boolean operations

This page says what the nine operations of the Boolean panel make of the selected elements, where the new outlines run and which anchors they have, whose paint the results wear, what the options change, and how compound shapes come in. It leans on LIVE.md, which owns *From an element to its outline* and everything about compound shapes once they exist, and on DOCUMENT.md.

**The curves stay.** jas cuts the outlines where they cross, keeps the pieces that the operation wants, and joins them. No curve is made into corners, and none is drawn anew.

> **Not so yet (bug 70).** Where a curve that crosses itself comes back along itself within a thousandth of a point, but not exactly, its small loop is filled in about one of 200 such shapes, or a thin strip beside it is wrong.

## The words of this page

- An **outline** is one closed line or several, its **rings**. A ring is a chain of **sides**; each side is straight or one cubic curve. Where two sides meet is an **anchor**. LIVE.md gives the outline of every type of element.
- A **shape** has an area. A **line** has none and is cut like a line. A **text** takes no part. The next section says which element is which.
- The **operands** are the shapes and lines that take part, in the order of the document, whatever the order of the selection.
- The **cutter** is the element that takes away or keeps: the topmost selected one in Subtract Front and Crop, the undermost selected one in Subtract Back. The other operations have none.
- All lengths and places are those **of the operands' common parent**: each operand under its own transforms, but without those of the parent and above.

## Which elements take part

An operation needs **at least two selected elements that are children of one and the same group or layer**. Else nothing happens: with one element, with elements of different parents, with layers at the top of the document, or when an entry of the selection leads nowhere. **Covered entries do not fall out here:** a group selected together with one of its own members is a case of different parents. No command should leave such entries.

An element selected only by some points takes part whole. Visibility is not looked at: a hidden operand is used like any other.

| what is selected | counts as |
|---|---|
| `rect`, `ellipse`, `polygon` | a shape, with or without a fill |
| `polyline` or `path` with a fill | a shape, open or not: what is seen filled. An open piece is closed by a straight side |
| `path` without a fill, every piece closed | a shape |
| `path` without a fill, at least one piece open; also one whose pieces have no area at all | a line, with all its pieces, the closed ones too |
| `polyline` without a fill | a line; a shape if its last point lies nearer than 0.01 pt to its first |
| `line` | a line |
| `text`, `text_path` | a text |
| compound shape, generated, recorded element | a shape, as it is shown |
| instance | what `detach` would put in its place (LIVE.md, *Detaching*), but with the instance's own id: *What the results wear* |
| transformed element | what Release Transform would put in its place (LIVE.md); if the wrapper would stay, a shape, as it is shown |
| group | its members, see *Groups* |

- **A fill** is a `fill` or a `fill_gradient`, whatever its opacity.
- **A piece is closed** when it has a `Z` or when its end lies nearer than 0.01 pt to its beginning. An end that lies beside the beginning stays an anchor of its own, joined to it by a short straight side.

**Some things take no part and stay as they are,** at their place, as if they were not selected:

- a text;
- an element that is locked, itself or by what it stands in;
- a shape that has no area, such as a rect of width 0 or a generated element of two points, and a live element that shows nothing, for example an instance whose original is missing;
- a shape or a line that somewhere reaches farther than a million points from the origin, to the side or up or down, the handles of its curves included: 350 metres. The numbers below, such as the 0.01 of touching, mean nothing on a curve of that size;
- in Union every line.

**When there is too little left, nothing happens.** Union, Intersection and Exclude need two shapes. Divide, Trim and Merge need two operands, one of them a shape. Subtract Front, Subtract Back and Crop need the cutter and one other operand.

**When the cutter cannot cut, nothing happens:** when it is a text, a line, locked, shows nothing, has no area or reaches too far. The next element does not take its place.

**jas says it** when a text was left out, one in a group too, also when nothing happened because too little was left; when, without a text among them, something was left out that reaches too far; and when the cutter cannot cut: DIALOGS.md, *Notices*. A line left alone by Union is not told, however far it reaches. For the notice a locked text counts as a text and a locked line as a line; a locked group is a locked element, and jas does not look into it.

**When an operation takes an original away** whose instances stay, jas asks first, as Delete does (not so yet: LIVE.md, *What depends on what*).

An operand's mask, opacity and stroke do not change its area.

### Groups

A group counts as one operand.

- **Its shapes** are one shape: the union of their areas, at any depth.
- **Its lines** are each cut by themselves, as operands that stand where the group stands. The shapes of their own group do not cut them and do not count for them: where a table says what all shapes cover, or how many, the other shapes are meant.
- **Its texts, its locked members, what has no area or shows nothing and what reaches too far** take no part.
- A group that holds no shape cannot cut. One that is empty, or holds only things that take no part, takes no part itself.
- When the cutter is a group, its shapes cut and are gone. Its lines stay whole in it.

**What takes no part is never lost with its group.** When the operation uses up the shapes of a group that also holds lines or texts, the group stays, with all it wears, and holds what is left: its texts, its locked members and all else that took no part, its lines as far as they were not cut away. Groups in it that the operation empties go. If nothing is left the group goes too. Whether a group in it that was empty before goes as well, or stays and so keeps the group around it, is free. The result of its shapes stands outside the group. **A result that stands at the place of a group that stays lies directly below the group, so that a text that lay on a shape still lies on it;** directly above it only when everything that is left in the group lay below the undermost of its shapes.

**When the operation does not change its shapes, the group itself is their result:** it stays at its place, with the shapes still in it, also when lines of it were cut. A group that holds lines but no shape always counts as a group that stays, cut or not.

*Example.* A group of a rect and a text on it, a disc above the group, Subtract Front: what comes out is, from below, the rect with the bite of the disc, and the group, which now holds the text alone. Had the text lain below the rect in the group, the group would come first.

## What each operation makes of the shapes

| operation | results |
|---|---|
| `boolean_union` | one: the area of all operands together |
| `boolean_intersection` | one: what all of them cover |
| `boolean_exclude` | one: what an odd number of them covers |
| `boolean_subtract_front` | each operand but the cutter, less the cutter, which is gone |
| `boolean_crop` | each operand but the cutter, only where the cutter covers it; the cutter is gone |
| `boolean_subtract_back` | each operand but the cutter, less the cutter, which is gone |
| `boolean_divide` | one for each region with a different set of covering operands |
| `boolean_trim` | each operand less all operands above it |
| `boolean_merge` | as Trim, then those with the same fill are united |

**The results replace the operands, and nothing jumps.** All stands in the operands' parent.

- **What comes out of one operand stands where that operand stood:** what is left of a shape or of a line, and in Divide everything that belongs to it, side by side in the order of the list.
- **A result of several operands** (Union, Intersection, Exclude, a united one of Merge) stands where the undermost operand in it stood; lines are not in it.
- **All else that is still there keeps its place:** operands that did not change, groups that stay, and whatever lay between the operands, selected or not.

*Examples.* A rect, a text, a disc, Trim: from below the rect less the disc, the text, the disc. A rect A, a text, a rect B that covers a part of A, Divide: A − B, the text, A ∩ B, B − A. A rect, a text, a rect, Union: the union, the text.

An empty result is left out. A result in several parts is one element. It is one undo step. When no element is changed, added or taken away, nothing has happened: there is no undo step, and the selection stays as it was, whatever its order. So Trim over shapes that do not overlap does nothing, whatever lies between them.

**Afterwards selected** are, each whole and in the order of the document: the results, the groups that stay, and what was selected and took no part.

**With several operands the result is that of all at once.** No anchor comes from a step in between. *Example.* Three discs united, the third over the place where the first two cross: there is no anchor at that place.

The nine buttons of the panel use the options that are set (below). OP_LOG.md has an operation that is called `boolean_union` too, for programs; that one always works with the plain options.

### Divide in steps

A list of regions, empty at first, is built operand by operand, the undermost first. For a new shape N:

1. Each region R of the list is replaced by R ∩ N, which now belongs to N, followed by R − N, which belongs to whom it did. Empty ones are left out. Of a line in the list only what N does not cover stays.
2. What is left of N outside all regions is put at the end, belonging to N.

A new line is cut where it comes from one region into another or out of all of them. Its parts in one region together are one entry, those outside all regions one more; they are put at the end, in the order in which the line first meets them. A stretch along a border counts to the region beside it that comes first in the list, and as outside only when no region is beside it. The regions do not change. The lines of a group come before the group's shape, which does not cover them; their entries stay in the group, at the line's place.

Each result stands at the place of the operand it belongs to, those of one operand in the order of this list. A region in several parts is one result. Each wears the paint of the operand it belongs to, so of the topmost one that covers it.

*Example.* A and B above it overlap: the list is A ∩ B with B's paint, A − B with A's, B − A with B's. From below stand A − B, A ∩ B, B − A.

### Merge in steps

After trimming, the undermost result takes in every later one with the same fill, then the next that is left does so, and so on. A shape of which trimming leaves nothing is no result and has not joined: its place and what it wears do not count, only its anchors on a common line do, like those of any shape.

- "Same fill" means the same colour exactly as it is stored, in the same colour space with the same numbers, its alpha among them, and the same gradient at the same place, or no gradient on both. Two gradients are the same when all their fields were equal before the operation and the boxes on which they lay (*Gradients*) have their corners at the same places of the common parent, corner for corner, within 0.01 pt. So two rects side by side with the same gradient are not united, for the colours of one would have to move; two shapes with the same box are. The opacity is not compared, and **the results need not touch**.
- A result with neither colour nor gradient joins nothing, and a line joins nothing.
- The united one stands in the place of the undermost. It has the undermost's fill with its opacity, and the stroke of the topmost one that joined, each with its gradient at the place where it lay on that one.

## What each operation makes of a line

A line is cut where it crosses the outline of a shape. No side is added, and it cuts nothing itself.

| operation | what stays of the line |
|---|---|
| `boolean_union` | the whole line, untouched, at its place |
| `boolean_intersection` | what all shapes cover |
| `boolean_exclude` | what an even number of shapes covers, none included |
| `boolean_subtract_front`, `boolean_subtract_back` | what the cutter does not cover |
| `boolean_crop` | what the cutter covers |
| `boolean_divide` | what no shape above it covers, in parts as told above |
| `boolean_trim`, `boolean_merge` | what no shape above it covers |

- **For a stretch that runs along the outline of a shape, this shape counts as covering it or as not covering it, whichever lets the stretch stay.** The other shapes count as always. *Example.* A line from 10,−5 to 10,15, above it the rect 0,0 10 by 10, above that the rect 5,5 20 by 20. Trim leaves the line from 10,−5 to 10,5: beside the first rect it stays, under the second it goes.
- Where the line only touches an outline it is not cut.
- A stretch shorter than 0.01 pt is left out.
- What is left stands where the line stood, that of a line of a group in its group (*Groups*). Nothing left: no element.

**What is left is one element,** and every stretch runs in the direction of the old line. A `line` of which one stretch is left stays a `line`, a `polyline` a `polyline`. Everything else becomes or stays a `path`, for each stretch one open piece, in the order along the line. A `path` keeps its `fill_rule`; which one a `line` or `polyline` gets that becomes a `path` is free. The stretches of a closed piece go on over its old beginning, whose anchor stays, and with which of them the order begins is free there; a closed piece that is not cut stays closed and is written with a `Z`.

*Example.* A line from 0,50 to 100,50, above it a disc of radius 20 about 50,50. Subtract Front gives the path `M0,50 L30,50 M70,50 L100,50` with the line's stroke and no fill. Crop gives the line from 30,50 to 70,50. If the line is the path `M0,60 C30,0 70,120 100,60`, Subtract Front gives `M0,60 C9.391821,41.216359 19.763711,40.073976 30.502029,45.527284 M59.283656,67.719379 C73.619953,78.901546 87.656440,84.687119 100,60`.

## Where the new outline runs

1. **Every piece of it lies on the outline of an operand.** The outlines are cut where they cross, and nowhere else.
2. **A crossing on the new outline is a new anchor.** On each side it has the handle of the curve that goes on there.
3. **An anchor of an operand that lies on the new outline stays,** also when it no longer does anything (*The options* has the way to be rid of such anchors).
4. **A curve that is not cut keeps both its handles.** A curve that is cut at t becomes the part of the same curve that is left, with the handles that De Casteljau's cut gives: the handle at the anchor that stays keeps its direction and gets shorter.
5. **Straight sides stay straight.** A `Q` becomes the cubic curve that is the same curve.
6. **A curve that crosses itself** has an anchor there, if the place is on the new outline. A loop of it that is too thin (*How near is touching*, 4) goes, and this anchor stays. The shape's own fill rule says what is inside.
7. **A ring never crosses itself or another ring.** It may touch itself or another one in single places. Where the two parts are nearer than 0.01 and so count as touching, they stay as drawn, and it is no fault when they cross there by less than that.

*Example.* Two discs of radius 40 about 100,100 and 150,100, united: one ring of eight curves. Its anchors are 100,60, 60,100 and 100,140 of the left disc, 150,60, 190,100 and 150,140 of the right one, and the crossings 125,68.773145 and 125,131.226855. From 100,60 the outline goes to the upper crossing by the curve with the handles 109.459467,60 and 118.152010,63.283592: the disc's own handle there was at 122.091390,60.

### Where outlines run together

Sides of two operands that lie on each other for a stretch are **one line** there.

- **Is the area of the result on both sides of it, or on none, it goes.** So the seam between two shapes side by side goes when they are united.
- **Else it stays,** once. In a result of several operands (Union, Intersection, Exclude, united ones of Merge) the anchors stay that any shape of the operation has on it, in Merge also a shape that was not united into this result. In a result of one operand (Subtract Front and Back, Crop, Divide, Trim, an unmerged one of Merge) only that operand's own anchors stay there; if the line is not its own, those that any other shape of the operation has on it.
- Where the new outline passes from the line of one operand to that of another there is always an anchor.

*Examples.* The rects 0,0 10 by 10 and 10,0 10 by 10, united: `0,0 10,0 20,0 20,10 10,10 0,10`. The rects 0,0 10 by 10 and 5,0 15 by 5, united: `0,0 5,0 10,0 20,0 20,5 10,5 10,10 0,10`. The rect 0,0 10 by 10 less the rect 10,2 10 by 6, which only lies beside it: the first rect, unchanged, with four anchors.

### Touching

**Where outlines touch without crossing nothing is cut,** and there is no new anchor. Two shapes that touch in a point and are united are one element of two rings, each as it was. A side that is touched stays whole, from outside and from inside, also when the ring then touches itself there. An anchor that only touches a side puts none on it, whether it belongs to another operand or to the same one. *Example.* The rect 0,−10 60 by 20 less the disc of radius 20 about 20,0, which touches its left side in 0,0: the left ring has five anchors, 0,−10 2.675644,−10 0,0 2.675644,10 0,10, and the straight side from 0,10 to 0,−10 has none in its middle.

## How near is touching

**Nearer than 0.01 pt is touching.** What is further apart is taken as it is drawn: jas closes no gap and moves no side.

1. **Places.** Two anchors of different operands nearer than this are one place. An anchor nearer than this to a side of another operand lies on that side, and the place is where the anchor is. A crossing nearer than this to an anchor is at that anchor. Where two anchors are one place, that place is the anchor of the undermost of these operands.
2. **Sides.** Two sides that begin and end their common stretch in such places, and are nowhere on it further apart than this, run together there. The line is that of the undermost of these operands, led through the anchors that stay on it.
3. **Crossings.** Two outlines that cross twice, and between the two crossings are nowhere further apart than this, only touch there.
4. **Thin pieces.** A piece of a result, a gap or a hole into which no circle of 0.01 pt diameter fits does not exist: the piece is left out, the gap or hole is closed. The pieces are looked at first: a ring-shaped piece as thin as this is left out however large its hole is. (Whether one whose hole is as thin too goes or becomes full is free.)
5. **A ring that is neither cut nor joined to another keeps its own numbers,** also when it touches something.

**An operand that is as thin as this all over** is not cut in a result of its own: it stays as it is where the points on it stay, and goes where they go. When only some of them stay, either is right.

All this is asked between operands, and where one outline meets itself. **The neighbouring anchors of one operand stay apart, however near they are.** All other small pieces stay.

Worked examples, on both sides of the limit. A is always the undermost.

| | nearer: touching | further: as drawn |
|---|---|---|
| **A gap.** A is the rect 0,0 10 by 10; B, 10 by 10, stands at its right, united | B at x = 10.005: one ring `0,0 10,0 20.005,0 20.005,10 10,10 0,10` | B at x = 10.02: two rings of four anchors |
| **An overlap.** The same, intersected | B at x = 9.995: nothing is left | B at x = 9.98: the strip from 9.98 to 10, four anchors |
| The same, divided | 9.995: A and B, both unchanged | 9.98: three elements, from below: A less it, the strip, B less it |
| **Two curves.** A is the disc of radius 50 about 0,0, B one of the same size, united | B about 99.995,0: two rings, each the four curves of its disc | B about 99.98,0: one ring with eight anchors: A's but 50,0, B's but 49.98,0, and two new ones, 49.99,−1.010107 and 49.99,1.010107 |
| **A corner on a side.** A as above, B the polygon x,5 15,0 20,5 15,10, united | x = 9.995: two rings of four anchors; no anchor on A's side | x = 9.98: one ring with nine anchors, two of them new: 10,4.98008 and 10,5.01992 |
| **A crossing beside an anchor.** A as above, B the triangle x+5,−5 x−5,5 20,5, whose first side crosses A's upper side in x,0, united | x = 9.995: `0,0 10,0 14.995,−5 20,5 10,5 10,10 0,10` | x = 9.98: `0,0 9.98,0 14.98,−5 20,5 10,5 10,10 0,10` |
| **A line.** From −5,5 to x,5, above it the rect 0,0 10 by 10, Subtract Front | x = 0.005: the line stays as it is | x = 0.02: the line from −5,5 to 0,5 |
| **An open or a closed piece.** `M0,0 L20,0 L20,20 L0,y` without a fill, above it the disc of radius 5 about 20,0, Subtract Front | y = 0.005: a shape with a bite, closed | y = 0.02: a line in two stretches |
| **A thin rest.** A, above it a rect that covers it from the left as far as x, Subtract Front | x = 9.995: nothing is left | x = 9.98: a strip 0.02 wide |

## The type of a result

- **An operand that the operation does not change stays the element it is:** a circle a circle, a rect with round corners such a rect, a group a group, an instance an instance, a line a line, with everything it wears, its id too. (One exception: `divide_remove_unpainted`, *The options*.) It is unchanged when the operation takes nothing of its area away, does not divide it into several regions and unites it with nothing, whether or not it touches others. So stay the topmost operand of Trim and Merge, a shape beside the cutter in Subtract Front, a shape inside the cutter in Crop.
- **A result of several operands whose outline is exactly that of one of their leaves,** with the same anchors and no others, has the type and the numbers of that leaf, when the transform that the result wears is all that lies between the leaf's own numbers and the common parent. (For an expanded compound shape: when neither the leaf nor a group around it in the compound has a transform.) What else it wears is told below. A leaf is here what counts in the operand's place (*Which elements take part*), so also the shape for which an instance stands. *Example.* Two equal circles, two equal instances of a circle, or a small circle in a large one, united are an `ellipse`. Of several such leaves the undermost counts. An open one is closed: a `path` gets a `Z`, a `polyline` stays one and repeats its first point at the end, if it does not already. A `path` keeps its `fill_rule`. In a result of a single operand this does not count: a disc cropped by a smaller one inside it is a path of four curves.
- **Every other result with one ring and only straight sides** is a `polygon`. But a result that keeps width points or a brush is a `path`.
- **Every other result of shapes** is one `path` with `fill_rule` `evenodd`, each ring `M … Z`. A last side that is straight is drawn by the `Z` alone.

A circle, an ellipse or a rounded rect that is cut thus becomes a path, with the anchors that LIVE.md gives it: the four of a circle are the four that jas shows on it.

## What the results wear

**Paint** is that of the operand as the drawing shows it: a group's is that of its first shape, a transformed element's that of its child, an instance's its own where it has one, else its original's.

**A gradient is part of the paint:** a result that wears an operand's fill or stroke wears its gradient too, and the colours stay where they were on the page: *Gradients*, below.

**A stroke** runs round the whole new outline, along the cut too.

**A result of a single operand** (Subtract Front, Subtract Back, Crop, Divide, Trim, an unmerged one of Merge) wears that operand's name, id, opacity, mode, visibility, mask, `tool_origin` and transform. Where leaves of a group are spoken of here, only its shapes are meant: a rect and a text make a group with a single leaf.

- In Divide an operand with one region passes on its id. But a group with several leaves that stays (*Groups*) keeps its id itself, and its one region has none. **When it has several, each region gets a new id, also when the operand had none**, and also when it is a group with several leaves.
- For a group with a single leaf these fields are the leaf's own, but the opacity is the product of the opacities from the group down to the leaf, and the mode is the group's. The group's own name, id and mask are lost. For a group with several leaves, see next. A group that stays keeps its own fields.
- **An instance that is changed** becomes one element, which wears what Detaching would have given it (LIVE.md). Where Detaching makes a group, the rules for a group hold, so a mask of the instance is lost then. The id is the instance's own, never one of the original's; in Divide by the rule above. When a group stays of it (*Groups*), that is the group of Detaching with all that it wears there, a mask too, and with the instance's id; a result then has no id, or in Divide, when there are several, each a new one.
- What is left of a line keeps everything the line wore, with the same rule for the id in Divide.

**A result of several operands** (Union, Intersection, Exclude, merged ones), and of a group with several leaves, looks at all leaves of these operands that are shapes:

| field | value |
|---|---|
| fill, stroke, their gradients | the topmost operand's (Merge: see above) |
| opacity | the topmost operand's; for a group the product of the opacities from the group down to its first shape |
| mode | the topmost operand's |
| transform, visibility, mask, `tool_origin` | the common value, if all leaves have the same; else the plain value |
| name | the common name, if all leaves that have a name have the same; else none |
| id | a new one if any operand or leaf had an id, not counting groups inside an operand; else none. For a single group with several leaves: none, but see Divide above |

*Examples.* An unnamed rect and one named "B" unite to "B"; "A" and "B" to a result without a name. A group of opacity 0.5 whose first shape has 0.5 gives 0.25. A text above two rects changes neither the paint nor the name of their union.

### Width points and brushes

In Subtract Front, Subtract Back, Crop, Trim, an unmerged one of Merge and an operand with one region in Divide, a path that has a brush keeps it with its overrides, and one that has width points keeps its share of them. For a group its first shape decides, when that is a path. In a result of several operands, in a region of several in Divide, and for the child of a transformed element they are lost. What is left of a line keeps them in every operation.

**A share of the width points** makes the new line as wide at every place as the old one was there (STROKES.md, *Width profiles*).

- There is a width point at each end of every stretch that is left, with the width the old line had there, and at each old width point on it. A stretch in a new ring that comes from the cutter has none between its ends, so the width runs from one end to the other. Further points are free. The width may differ from the old one by at most a twentieth of the greatest.
- Each piece of a path takes the whole row of its width points. **So a line with width points of which several stretches are left becomes one element for each,** side by side in the order along the line, a `line` staying a `line`: each a copy with its own share. The first keeps the line's id; each further one gets a new id, also when the line had none. (In Divide this is done with each entry of the list that has several stretches, and all get new ids.) And a closed result with several rings, which cannot be told so, loses its width points and keeps its stroke.

*Example.* The path `M0,50 L100,50` with half widths 0, 2, 0 at t = 0, 0.5, 1, cut by the disc of radius 20 about 50,50: two paths. The first goes from 0,50 to 30,50; its width points begin with 0 and end with 1.296.

### Operands with transforms

Everything is worked out in the coordinates of the common parent. A result whose fields, by the rules above, include a transform is brought back through its inverse, so that it lies in the right place while wearing it. If the transform has no inverse it is dropped.

*Example.* The rect 0, 0, 12 by 12 with {2, 0, 0, 2, 0, 0}; above it the rect 0, 0, 30 by 6 without transform. Subtract Front gives the polygon 0,3 12,3 12,12 0,12 with {2, 0, 0, 2, 0, 0}.

### Gradients

**The colours stay where they were on the page.** A gradient lies over the box of the element that wears it (CANVAS.md, *The box a gradient lies on*). A result has another box than the element its paint comes from, so the numbers of the gradient are changed until every place of the result has the colour that the gradient had there before. This holds for `fill_gradient` and `stroke_gradient`, for shapes and lines, also when one part is left.

- **The old place** is that on the leaf whose paint it is: on its own box, under every transform between it and the common parent. An instance and a transformed element are taken as what counts in their place (*Which elements take part*), for so jas draws them: the leaf is the one that Detaching or Release Transform would give, with its type, its box and its transform. So with `scale_strokes` true the matrix is one of the transforms; with false it is in the numbers, a slanted rect is a path, whose box has the stroke's margin, and a turned ellipse is an ellipse with a rotation, which the gradient follows.
- **A result of several operands,** or of a group with several leaves, keeps the gradient where it lay on the leaf it comes from. It is not stretched over the new box. Outside the old box it goes on as CANVAS.md says; with `pad` that is at last the colour of the first or last stop.
- **Its numbers stay as they are** on an operand that the operation does not change; when the old box and the new are the same within 0.00001 and the result wears all the transforms that lay over the leaf (a hole in the middle of a rect); with fewer than two stops; with the type `freeform`; and when one of those transforms has no inverse.

**With the same transforms** STROKES.md, *Gradients on a part of an element*, says how, whether the new box is smaller or larger than the old one. Both boxes are those of CANVAS.md's table: of a rect, ellipse, polyline or polygon without the stroke, of a path or line with its margin. So a rect with a stroke that becomes a path has another box even where its sides stay. Where a hard edge falls just on 0 or 100, the new stop there has the colour of the inner side.

*Example.* The rect 0, 0, 60 by 80, linear at angle 0 from red at 0 to blue at 100, loses its right half. The polygon 0, 0, 30 by 80 has red at 0 and at 9.035598, and (0.223529, 0, 0.776471) at 100. In the place 30,40 both have half red, half blue. A plain radial on the rect 0, 0, 40 by 20 of which the left half is left: `center_x` 1, `center_y` 0.5, `radius` 200.

*Example.* The rects 0, 0, 100 by 60, green, and above it 20, 20, 30 by 40 with the same red and blue, united. The union has red at 0 and 15.700283, blue at 58.574929 and 100. Where the small rect was it looks as before; right of it all is blue.

**`repeat` and `reflect`.** A radial needs nothing more. In a linear one the length from the first stop to the last goes on over and over, so these stops must not be cut off. (Only when first and last stop have the same place there is no such length: then the row is cut as for `pad`, and `spread_method` becomes `pad`.)

1. All stops are moved to L′ as told there, and not cut.
2. If the first and the last both lie in 0–100, that is the row.
3. Else the length is moved by n whole lengths, so that its beginning is at or above 0 and less than one length from it. For `reflect` and an odd n the stops are turned round in it. If its end is now at or below 100, that is the row.
4. Else at most two lengths are seen. The one before and this one are written as one row, which is cut to 0–100 as for `pad`, and `spread_method` becomes `pad`.

*Example.* `repeat`, red at 40, blue at 60, angle 0. On the rect 0, 0, 60 by 80, of which the left half is left: red at 55.852057, blue at 79.260287, `repeat`. On the rect 0, 0, 120 by 160, of which 0, 0, 15 by 20 is left: (0.12549, 0, 0.87451) at 0, blue at 20, red at 20, (0.501961, 0, 0.501961) at 100, `pad`.

**With other transforms:** the result does not wear all the transforms that lay over the leaf, as in a union of a turned rect and one that is not. Let K be the map from the leaf's coordinates to the result's: out through all those transforms, and in through the inverse of the one that the result wears. **Every linear and every radial gradient has an exact answer under every K that has an inverse,** also one that stretches or slants.

- **Linear.** With u, c₀ and k₀ of STROKES.md, the colour of the stop at L goes through the point P = (the old box's centre) + (2L/100 − 1)·k₀·u. Turn u by a right angle and take it through K without its shift; the new direction v, of length 1, is square to that, on the side to which K takes u. The new `angle` is atan2(−v.y, v.x) in degrees. The stop goes to L′ = 50 · ( (K(P)·v − c₁)/k₁ + 1 ), with c₁ and k₁ of the new box along v. The rest is as above.
- **Radial.** Centre and focus go through K, and are then told as parts of the new box. The oval goes through K too: with a = `angle`, r its first half axis and q = `aspect_ratio`/100, let N be these three one after the other: first the stretch (r, 0, 0, q·r), then the turn (cos a, −sin a, sin a, cos a), then K without its shift, all written a, b, c, d as transforms are. With e = N.a² + N.c², f = N.a·N.b + N.c·N.d, g = N.b² + N.d² the new first half axis is r₁ = √( (e+g)/2 + √( ((e−g)/2)² + f² ) ), the second r₂ = |N.a·N.d − N.b·N.c|/r₁; `aspect_ratio` = 100·r₂/r₁, `angle` = −½·atan2(2f, e−g) in degrees, `radius` = 100·r₁ / (half the greater side of the new box).

*Examples.* The rect 0, 0, 60 by 20, and above it the rect 0, 0, 20 by 20 with {2, 0, 0, 1, 0, 0}, united: a polygon of six anchors with the box 0, 0, 60, 20 and without transform. The upper one's gradient was

- linear at angle 45, red at 0 and blue at 100: now angle 63.434949, red at 0 and 14.644661, blue at 71.213203 and 100;
- radial, plain, a circle: now an oval, `center_x` 0.333333, `center_y` 0.5, `radius` 66.666667, `aspect_ratio` 50, `angle` 0;
- radial with `aspect_ratio` 50 at angle 45: now `radius` 55.408441, `aspect_ratio` 36.191421, `angle` 19.329904, the centre as before.

**What cannot be kept:**

- **Freeform.** It is not painted, so nothing is seen; its nodes stay and lie on the new box.
- **A stroke outside the box.** The box of a polygon or rect is without the stroke, and a linear `pad` gradient cannot say more than from 0 to 100. Where the stroke reaches beyond those ends it has the colour of the end. *Example.* The rect 0, 0, 100 by 100 with a stroke of 10, its gradient linear at angle −45 from red to blue, cropped to 0, 0, 50 by 50: in the corner 55,55 the stroke has the colour that lay in 50,50, half red and half blue, and not that of 55,55, which was 0.45 red and 0.55 blue.
- **The last digit of a colour** at 0 and at 100, which STROKES.md rounds to a 255th.

## The options

They belong to the state, not to the document's file, and are set in the Boolean Options dialog. One that is missing or of a wrong type counts as its plain value.

| state key | plain value | effect |
|---|---|---|
| `boolean_remove_redundant_points` | false | takes idle anchors out of the results |
| `boolean_divide_remove_unpainted` | false | Divide leaves out results with neither fill nor stroke; a gradient counts as paint |

There is no setting for the precision, and no operation simplifies its results. Simplify is an item of the Object menu (EDITING.md).

**An idle anchor** is one without which the outline would be the same:

- **between two straight sides,** when it is nearer than 0.001 pt to the straight line from the anchor before it to the one after, and lies between them;
- **between two curves,** when both are parts of one cubic curve and both handles at the anchor have a length. With a the length of the handle before the anchor and b that of the handle after it, the anchor stands at s = a/(a + b) of that curve; from the outer handles h and k of the two curves and their outer ends p and q its handles are p + (h − p)/s and q + (k − q)/(1 − s). The anchor is idle when this curve, cut at s, gives both curves again with every handle and the anchor within 0.001 pt.

An anchor between a straight side and a curve is never idle. All anchors are judged once, by the outline as it is. Idle anchors that follow one another without another one between them go together, when one side can take the place of them all within the same 0.001 pt; else all of them stay. If fewer than three anchors would remain on a ring of straight sides, it stays as it was. In a line that was cut the two ends of a stretch are never idle.

An operand that the operation does not change keeps all its points. The type of a result is told before idle anchors are taken out: a result of several operands that has the type of a leaf loses its idle anchors like any other and keeps the type.

**`divide_remove_unpainted`** also takes away an operand that Divide did not change; a group only when everything in it is a shape that took part and has no paint, so one with a locked member stays whole, whether that member has paint or not. A line without paint goes too, but not one that lies in a group.

*Examples.* The rects 0, 0, 30 by 20 and 10, 5, 20 by 15 united: `0,0 30,0 30,5 30,20 10,20 0,20`. With the option: `0,0 30,0 30,20 0,20`. A side with an anchor 0.0005 pt beside the straight line loses it, one with an anchor 0.002 pt beside it does not. A disc of radius 50 about 0,0, united with the quarter disc `M0,0 L50,0 C50,13.807119 44.403559,26.307119 35.355339,35.355339 C26.307119,44.403559 13.807119,50 0,50 Z`, has five anchors, one of them 35.355339,35.355339. With the option it has the disc's four. They stay, because two quarters of a circle are not one cubic curve.

## Repeat and Reset

**Repeat Boolean Operation** does the last of the nine operations, or of the four compound ones, again on the present selection, with the present options. Make, Release and Expand are not remembered. Without a remembered one, it does nothing. **Reset Panel** forgets it, so that Repeat does nothing until the next operation; it leaves the options as they are.

## Compound shapes from the panel

Alt+click on one of the four shape modes makes a compound shape with that operation; Make Compound Shape makes one with `union`. LIVE.md says what it holds and shows, and how Release and Expand take it apart. For the panel:

- The selected elements must have the same parent, as above. **Layers at the top of the document are allowed here** and become operands.
- **Only shapes go in.** Lines, texts, locked elements, what has no area or shows nothing and what reaches too far stay where they are, by the rules above, and jas says so of texts, of what reaches too far, and of lines when the operation is not `union`. A group goes in whole when it holds a shape, with everything in it; of a text that goes in with its group jas says nothing. At least two must go in, else nothing happens. Afterwards the compound shape is selected, and what was selected and did not go in. When the topmost selected element cannot go in, `subtract_front` does nothing.
- Paint, opacity and mode come from the topmost operand, but no gradient, for a compound shape has none. **The compound stands where the undermost stood**; the YAML speaks of the frontmost one's place.
- The operands go in as they are, with their gradients, ids, names and transforms.
- **Expand makes what the operation itself would have made** of the same shapes: the same outline, the same anchors, and the type by *The type of a result*. It differs from the operation in this: with `subtract_front` the anchors of all operands stay on a common line (LIVE.md, *Compound shapes*), where Subtract Front keeps only the shape's own. *Example.* The rect 0,0 10 by 10 less the rect 10,2 10 by 6 expands to a polygon of six anchors; Subtract Front leaves the rect as it is, with four. Expand takes no idle anchors out, whatever the option says. A group that went in whole can make a difference too: in it all counts that has an outline by LIVE.md, so open pieces without a fill, which are closed there, texts on a path and locked members too. With `subtract_front` and several shapes under the topmost it makes one element, their union less the topmost. The name, the id and all else come from the compound. The Expand button works on compound shapes only.
- A compound shape that is locked is neither released nor expanded.

## What must hold of every result

These six can be checked by a machine. Everything is measured in the coordinates of the common parent, in points. "Shapes" are the shapes that take part, "the outline" is by LIVE.md. 0.02 is twice the limit of nearness; it leaves room for places that were joined.

- **P1, area.** Take any point that lies further than 0.02 from every outline of every shape. It lies in a result exactly when the table of the operations says so; a `path` is read by its `fill_rule`. In Divide it lies in at most one. For a line: a point of the old line further than 0.02 from every outline lies on what is left of it exactly when the table of the lines says so.
- **P2, no new line.** Every point of the outline of a result lies within 0.02 of the outline of an operand, and every point of what is left of a line within 0.0001 of the old line, but for 0.01 at its ends.
- **P3, anchors stay.** Take an anchor of an operand, and a result that has a point within 0.0001 of it on a side that comes from this operand. Then that result has an anchor there, within 0.00001. Three things are excepted: an anchor within 0.02 of a crossing or of an anchor of another operand, where one within 0.02 is enough; an anchor on a common line in a result of one other operand (*Where outlines run together*); and idle ones with the option on. A side that is the whole of an operand's curve has its two handles, within 0.00001, or within 0.01 when one of its ends was joined to another place. A side that is a part of it is the part between its two ends by De Casteljau's cut, handles within 0.01.
- **P4, new anchors only at crossings.** Every anchor of a result lies within 0.02 of an anchor of an operand, of a place where two outlines or one outline with itself cross (at less than one degree: of the stretch that *What is free* allows), or of a place where two outlines begin or cease to run together. For a line also of its ends.
- **P5, the rest is as it was.** Every element that took no part, and everything that a result wears and the rules above do not speak of, is unchanged. Of two elements that both stood in the operands' parent itself, whatever is left of the lower one lies below whatever is left of the upper one; results of several operands are excepted.

- **P6, the colours stay.** Take a result of the operation that wears a linear or radial gradient, and a place in its inside or on its stroke. The gradient there, by CANVAS.md, has the colour that the gradient of the leaf it comes from had at the same place of the page, each of red, green, blue and alpha within 1/255. Excepted are places within 0.01 of a hard edge between two colours, and for a linear `pad` gradient places beyond the ends of the new scale, 0 and 100. The colours of the stops count as having alpha 1.

**What is free:** which anchor of a ring comes first; the way round a ring goes; the order of the rings in a path; with which stretch of a closed piece of a line the order begins, and so which one keeps the id where each becomes an element; the `fill_rule` of a `line` or `polyline` that becomes a `path`; whether a ring-shaped piece whose hole is as thin as itself goes or becomes full, and whether an operand that is thin all over stays or goes when only some of its points stay; how sides are shared out to rings where more than two of them meet in one place, and with it, for such a result, how many rings it has and what hangs on their number: whether it is a `polygon` or a `path`, on which box its gradient is told, and whether it can keep width points; whether `d` ends a curve on its first anchor with or without the same place counted twice, which is one anchor in every count; further width points; whether a group that was empty before, inside a group whose shapes are used up, goes or stays; the numbers of a gradient that is told anew, its `angle`, axes and further stops, as long as P6 holds; whether a handle moves along when its anchor is joined to another place; new ids; the last digits: numbers may differ by 0.00001, and a crossing by 0.0001 along both sides that cross there. Where outlines cross at less than one degree the crossing, and its anchor with it, may lie anywhere on the stretch around it on which the two are nearer than 0.01 to one another; that can be a few points away. **Between 0.008 and 0.012 pt either side of the limit of nearness is right,** and where more than two places lie so near to one another in a row, it is free which of them are one.

**What is not free:** the same document, selection and options give the same result every time, but for new ids, whatever the order in which the elements were selected. But for what was just called free, the order of the elements, their types, their number and the number of anchors are as told here. An operation always comes to an end, and never leaves half a result: what holds a number that is not finite has no area, and so takes no part.

## The arithmetic on polygons

**Nothing that jas offers uses this any more.** The operations above, compound shapes and the Blob Brush keep their curves. Both apps still have it, and the shared cases in `test_fixtures/algorithms/boolean.json` hold them to it. One thing of it shows: a ring of straight sides that comes out of an operation begins and runs as its steps 5 and 6 tell. It knows straight sides only.

It has four functions of two areas a and b: union, intersect, subtract (a less b) and exclude. b is read by the even-odd rule, a by that or by the nonzero rule. Results are read by the even-odd rule. A path handed to it is first made straight: each piece is a ring, `C` and `Q` are cut into 20 equal steps of t, `S`, `T` and `A` count as straight lines to their ends, what follows a `Z` without an `M` begins where the closed piece began, and a piece of fewer than three points gives no ring.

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

- Exclude is described as the region covered by exactly one operand; with three or more it is an odd number of them.
- Merge is described as uniting touching results in the frontmost one's paint: see *Merge in steps*.
- Expand is described as making polygons: it keeps the curves.
- The option's name speaks of Divide and Outline. There is no Outline operation.
