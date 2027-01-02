# Strokes: dashes, arrowheads, profiles, brushes

This page says how a stroke is drawn when it is more than a plain line: dashes and their alignment to the anchors, arrowheads, width profiles, the four kinds of brush, and what an edit of the stroke writes into the document, and Outline Stroke, which makes a shape of a stroke. At the end it says what becomes of a gradient when an element is cut in parts. The fields of a stroke are in DATA.md and DOCUMENT.md; the Stroke and Brushes panels are in PANELS.md; how the picture is put together, with the painting of gradients, is in CANVAS.md.

Widths and lengths are points, y grows downward. **The normal** used here is (−sin θ, cos θ) for the direction θ. It points to the right hand of one who walks along the path: below a line that runs to the right.

## In which order a stroke is drawn

1. If the element is a path with a brush that is found, the brush draws the stroke, and **nothing else of this list happens**: no arrowheads, no dashes, no profile, no caps, no `align`.
2. The line is shortened at the ends that carry an arrowhead.
3. If the element has width points, the area of the profile is filled. **Dashes, `align` and the join are then ignored.** Otherwise the line is stroked, with its dashes.
4. The arrowheads are drawn over it.

**Alignment.** `align` `inside` and `outside` count only on closed outlines: rect, ellipse, polygon, live elements, a polyline whose last point is its first, and a path each of whose subpaths ends where it began (by a `Z`, or by coming back to exactly its start). An open one is stroked in the middle. Inside and outside are drawn with **twice the width**, cut off along the outline (for `inside` by the element's own fill rule).

**Where an outline starts** matters for dashes:

| element | the path that is stroked |
|---|---|
| rect without corners | from the top left corner, clockwise: right, down, left, `Z` |
| rect with corners | from (x + rx, y) to the right, clockwise, four sides and four quarter curves, `Z`. rx and ry are held to 0 … half the width and height; one that is 0 beside a greater one stays 0 |
| ellipse | from its right end, clockwise (first down), four quarter curves, `Z`. Without aligned dashes it is stroked as a line that comes back to its start and is not joined there: with projecting caps, two of them stick out at the right end |
| line, polyline | through its points, open |
| polygon | through its points, `Z` |

Quarter curves are cubic with the factor 0.5522847498. The width points and arrowheads of this page apply to lines, polylines (arrowheads only) and paths.

## Dashes

`dash_pattern` is dash, gap, dash, gap … in points. A pattern of an odd count is written twice in a row: 7 means 7, 7. No numbers, or nothing but zeros, means no dashes. Each dash is a line of its own, with the stroke's caps at both ends.

### How a path is measured

- A path is taken in **pieces**: one begins at each `M`, and also at a command that follows a `Z` without an `M` (it starts from the `M` before). **The pattern begins anew on every piece.**
- Its segments: `L` a line; `C` and `Q` curves; `S`, `T`, `A` straight lines to their end; `Z` a line back to the start, only if that is longer than 10⁻⁹.
- A line's length is exact. A curve's length is that of 20 chords between t = 0, 1/20 … 1. A place s along it lies at t = (i + share)/20, where i chords lie wholly before it and share is the part of the next chord.
- A cut in a curve is made exactly at that t (De Casteljau), so **a dash on a curve is a curve**: first cut at the start t₀, then at (t₁ − t₀)/(1 − t₀) of what is left.
- Lengths closer than 10⁻⁹ count as equal.

### Not aligned (`dash_align_anchors` false)

The pattern runs from the start of the piece to its end, over the corners, the closing side of a `Z` included. The last dash is cut off at the end. A closed piece does not join its last dash to its first.

When painted, the pattern is shifted by `dash_offset`: the piece begins that far inside the pattern. On a closed piece that begins and ends in a dash, the browser paints these two as one, with the stroke's join at the start. Apple's canvas and most PDF readers paint two with their caps.

### Aligned (`dash_align_anchors` true)

Each segment gets a pattern that is stretched so that **a dash lies with its middle on every corner, and a whole dash begins and ends an open path**. `dash_offset` does not count. A piece is **closed here only by a `Z`**; one that merely comes back to its start is an open one.

Segments of length ≤ 10⁻⁹ are left out first. Let L be a segment's length, P the sum of the pattern, d its first number, and round to the nearest whole number, halves away from 0.

| segment | whole patterns m | scale f | the pattern begins |
|---|---|---|---|
| of a closed piece; or an inner one | max(1, round(L/P)) | L / (m·P) | in the middle of the first dash |
| the only one of an open piece | max(0, round((L − d)/P)) | L / (m·P + d) | at the first dash |
| the first of an open piece | max(1, round((L − d/2)/P)) | L / (m·P + d/2) | at the first dash |
| the last of an open piece | the same | the same | in the middle of the first dash |

The whole pattern is multiplied by f and laid along the segment to its end. Then a dash that ends at an anchor and one that begins there are **made one**, going over the corner. In a closed piece the last dash and the first are joined likewise; in the list that comes out this dash stands first.

In a pattern without gaps all dashes touch: they are one line, which begins at the start of the piece.

### Each dash as a path

Aligned dashes are worked out by jas, and each is stroked as a path of its own. Dashes that are not aligned are the canvas's own; worked out by the same rules, as jas's tests do, they are the lines below. A dash is one list of commands. It starts with `M`; the parts of segments follow, whole segments in between as they are; never a `Z`. The dashes come in order along the path. Without dashes the path stays as it is, its `Z` too; a path of nothing but `M` has no dash. A leading `Z` is ignored.

*Examples* with the pattern 12, 6:

| path | aligned | dashes |
|---|---|---|
| `M 0 0 L 30 0 L 30 20` | no | 0,0 – 12,0; 18,0 – 30,0; 30,6 – 30,18 |
| the same | yes | 0,0 – 15,0; 22.5,0 – 30,0 – 30,5; 30,10 – 30,20 |
| `M 0 0 L 50 0 L 50 40` | yes | 0,0 – 14.286,0; 21.429,0 – 35.714,0; 42.857,0 – 50,0 – 50,5.714; 50,11.429 – 50,22.857; 50,28.571 – 50,40 |
| the closed square 0,0 – 40,0 – 40,40 – 0,40 | yes | 0,6.667 – 0,0 – 6.667,0; 13.333,0 – 26.667,0; 33.333,0 – 40,0 – 40,6.667; and so on around, 8 dashes |

In the first one the second dash ends exactly at the corner. A dash that begins or ends on an anchor has no command of length 0 there.

**A dash of length 0** is a dot when the caps are round or projecting and the dashes are not aligned; aligned, it is not drawn.

## Arrowheads

`start_arrow` and `end_arrow` name a shape, or `none`; an unknown name is none. They stand on lines, polylines and paths, on closed paths too. They do not enlarge the element's painted box.

**Size.** One unit of the shapes below is the stroke's width times `start_arrow_scale` (or `end_arrow_scale`) / 100. If that is 0 or less there is no arrowhead. The tip is at 0, 0, and the arrow points along +x.

| name | outline | drawn | b |
|---|---|---|---|
| `simple_arrow` | 0,0 – −4,−2 – −4,2, closed | full | 4 |
| `open_arrow` | −4,−2 – 0,0 – −4,2, open | open | 4 |
| `closed_arrow` | as `simple_arrow`, and a separate line −4.5,−2 – −4.5,2 that shows nothing, being filled | full | 4 |
| `stealth_arrow` | 0,0 – −4.5,−1.8 – −3,0 – −4.5,1.8, closed | full | 3 |
| `barbed_arrow` | 0,0, curve −2,−0.5  −3.5,−1.5  to −4.5,−2; −3,0; −4.5,2; curve −3.5,1.5  −2,0.5  to 0,0, closed | full | 3 |
| `half_arrow_upper` | 0,0 – −4,−2 – −4,0, closed | full | 4 |
| `half_arrow_lower` | 0,0 – −4,0 – −4,2, closed | full | 4 |
| `circle`, `open_circle` | circle of radius 2 around −2,0, four quarter curves | full, open | 4 |
| `square`, `open_square` | 0,−2 – −4,−2 – −4,2 – 0,2, closed | full, open | 4 |
| `diamond`, `open_diamond` | 0,0 – −2.5,−2 – −5,0 – −2.5,2, closed | full, open | 2.5 |
| `slash` | 0.5,−2 – −0.5,2, open | open | 0.5 |

**Full** ones are filled with the stroke's paint. **Open** ones are filled white, then their outline is drawn with a line of 1 pt, butt caps and mitred joins, in the stroke's paint. That line is 1 pt thick whatever the stroke's width. Both take the stroke's opacity. An open arrow's area is filled white as well, as if it were closed.

**Where they stand.** With `arrow_align` `tip_at_end` the tip is on the end of the path. With `center_at_end` the shape is moved outwards by p units, half its length, so that its middle is on the end:

| shape | p | shortening at the tip | shortening at the centre |
|---|---|---|---|
| `simple_arrow`, `open_arrow`, both half arrows, circles, squares | 2 | 4 | 2 |
| `closed_arrow` | 2.25 | 4 | 1.75 |
| `stealth_arrow`, `barbed_arrow` | 2.25 | 3 | 0.75 |
| diamonds | 2.5 | 2.5 | 0 |
| `slash` | 0 | 0.5 | 0.5 |

**Shortening the line.** The shortening is b units, less p when centred, never under 0. The line is cut at that length along the path from its start, and likewise from its end. It is measured as under *Dashes*, but all pieces together, and a `Z` counts as its closing side and is a plain line afterwards; curves are split exactly. If the two together reach the whole length, no line is drawn, only the heads. The cut end is **square and flat on the cut**, even if the stroke has round or projecting caps; an end without an arrowhead keeps its cap. Dashes and the profile then run along the shortened line from its new start.

**Direction.** The end's arrowhead points from the place of the cut to the path's end, in a straight line; so on a curve it does not follow the last tangent. The start's points from its cut to the path's start. If nothing is cut at that end, or no line is left, the direction is that from the path's start to its end (turned round for the start). If start and end are the same point, the end's points there from the last control or anchor point before it that is more than 0.1 pt away, and the start's from the first such point after it; without one the end's points right, the start's left.

The start is the first `M`, the end the last command's end; a `Z` does not count. So a path closed by a bare `Z` has the end's head on its last anchor, although the line is cut at the other end of the closing side. Subpaths between have no heads.

`swap_selection_arrowheads` is in OP_LOG.md.

## Width profiles

A profile is stored as `width_points` {`t`, `width_left`, `width_right`} on a line or path; the widths are half widths, so the line is as thick as their sum. **`width_left` lies on the side of the normal, on the right hand of one who walks along the path**; `width_right` lies on the other side. With h = half the stroke's width:

| `stroke_profile` | t: half width on both sides |
|---|---|
| `uniform`, or an unknown word | no width points |
| `taper_both` | 0: 0; 0.5: h; 1: 0 |
| `taper_start` | 0: 0; 1: h |
| `taper_end` | 0: h; 1: 0 |
| `bulge` | 0: h; 0.5: 1.5h; 1: h |
| `pinch` | 0: h; 0.5: 0.5h; 1: h |

`stroke_profile_flipped` turns the row round, t becoming 1 − t.

*Example.* `taper_both` on a line 3 pt wide: 0, 1.5, 0 at t = 0, 0.5, 1.

**When they are written.** An edit of the profile, of its flip, **or of the weight** in the Stroke panel writes the width points anew on every selected line and path, also inside groups, each from its own stroke width (after the edit) and the profile the panel holds. With the panel at `uniform` a change of the weight therefore removes a profile.

**When a path is cut** by the path eraser, each part keeps its own share of the profile: the width points are fitted to it, so that the line is as wide at every place as it was in the whole. (The ruling speaks of every edit that changes the line of a path. How the points are fitted when nothing is cut away it does not say.) How the boolean operations share them out is in BOOLEAN.md, *Width points and brushes*.

> **Not so yet (ruled 2026-07-27).** Every part gets the whole row of width points anew. A line that is thin at both ends becomes two lines that are each thin at both ends.

**How it is drawn.** Each piece of the path gives one area.
1. *Points.* A line, or a path of exactly `M L`: 33 points, evenly. Another path: `L` one point, `C` and `Q` 20, `S`, `T`, `A` one at their end, `Z` one at the start of the piece, even when the path is there already; and each part longer than 1/32 of the total length ℓ is divided evenly into ⌈32·part/ℓ − 10⁻¹²⌉.
2. *t* of a point is its length along the piece over the whole length.
3. *Direction* at a point: from the one before to the one after; at the ends, to or from the neighbour. Where those two are the same place, the normal is (0, 1), straight down, whatever the line does. This happens at the last point of a path that comes back to its start and then has a `Z`: that point is there twice.
4. *Width* between two width points: with s the share of the way in t, a + (b − a)·s²(3 − 2s). Before the first and after the last it is constant.
5. The area runs along point + normal · `width_left`, over the end cap, back along point − normal · `width_right`, over the start cap. With butt caps, or where left and right width together are not more than 0.1, there is no cap. A round cap is half a circle of radius (left + right)/2 in 32 parts around the end point; a projecting one goes that much further.
6. All areas of the path are filled together, by the nonzero rule, with the stroke's paint and opacity.

## Brushes

A path's `stroke_brush` is `library/brush`: the id of a library and the `slug` of a brush in it (EFFECTS.md). A brush put on a line or polyline makes a path of it (EDITING.md, *Fill and stroke*).

**The brush that counts** is the library's entry with `stroke_brush_overrides` laid over it: a JSON object as text, whose keys replace those of the brush one by one, not deeper. Text that is empty, broken or no object is ignored. The entry is read afresh at each drawing, so an edit of the library changes the picture at once.

**If the brush is not found** (deleted, unknown library, no `/`), or its `type` is none of the four below, or an art or pattern brush lacks its artwork, **the stroke is drawn as if it had no brush**, with everything the element holds: dashes, arrowheads, profile. The attribute stays. A path without a stroke shows no brush. An artwork whose width or height is 0 paints nothing, and then the plain stroke is not drawn either.

A brush draws each piece of the path for itself, the closing side of a `Z` too; at an `S`, `T` or `A` the piece breaks off. Its paint is the stroke's gradient, if there is one, or its colour. A brushed path keeps the painted box of its plain stroke.

### Calligraphic

`angle` 0°, `roundness` 100 %, `size` 5 pt (the plain values if a key is missing). **The stroke's width has no effect.** The tip is an oval that keeps its angle on the page.

- Places: a line is divided into ⌈length⌉ equal parts (at least 1), a `C` into 32, a `Q` into 24, even in t. The first place of a segment is left out if there are places before it.
- With the direction θ at a place (that of the curve; where that vanishes, from the segment's start to its end) let φ = angle − (θ + 90°), and

  w = √( (size/2 · cos φ)² + (size·roundness/200 · sin φ)² ).
- The outline is the edge of what the oval sweeps over: at each place the point of the oval that lies furthest to the side of the normal (−sin θ, cos θ), w away from the line through the place in the direction θ, and then all those of the other side backwards. For an oval that lies askew these points are not straight across from each other.
- **The tip itself is laid down at the first and at the last place** of an open piece: the whole oval, in 32 parts that begin where the outline touches it and go round the way the outline does (else the two would cut holes in each other). So a round brush ends round, and a click with the Pencil or the Paintbrush makes a dot, which is one oval: a piece whose places all lie within a millionth of a point of the first is one. A closed piece has no ends: its outline goes on to its first place again, as at any other corner.
- All outlines and tips are filled together, nonzero, with the stroke's opacity.

An `angle` is measured in the page's x to y sense, so a positive one turns clockwise on the screen. At a corner no join is made: the outline goes straight from the last place before it to the first after it.

### Art

`artwork` has `width`, `height` and `polygons` (lists of points); `scale` 100 %, `flip_along`, `flip_across` false. The artwork is stretched once over the whole piece; a point (ax, ay) goes to

- the place t = ax/width along the piece, held to 0–1, as a share of its length; 1 − t with `flip_along`;
- the distance (ay − height/2)/height · stroke width · scale/100 to the normal's side; the other side with `flip_across`.

Here the path is a row of chords, a `C` being 16 and a `Q` 12, equal neighbours dropped; place and normal are those of the chord (at a corner that of the one before). Only the corners of the polygons are moved: their sides stay straight. Each polygon is filled for itself.

### Pattern

Only the tile `tiles.side` is drawn, an artwork as above; corner, start and end tiles are not. `scale` 100 %, `spacing` 0 % and the two flips.

- Height of the ribbon r = stroke width · scale/100; length of a tile l = r · width/height; step g = l · (1 + spacing/100).
- n = max(1, ⌊length/g⌋) tiles, tile i beginning at i·g. **They are not stretched to fill the path**: what is left over at the end stays bare.
- A tile is bent like art, along l instead of the whole length. Places past the end are held to the end.

### Bristle

`size` 3, `density` 50 %, `thickness` 30 %, `opacity` 30 %.

- n = density/12.5, rounded, held to 2 … 12 bristles; the brush is B = size · stroke width wide.
- Bristle i runs beside the path at (i/(n − 1) − 0.5)·B along the normal, through the same points as art; the normal at a point is that of the chord that follows it, at the last point of the one before.
- Each is a line of its own, with round caps and mitred joins, max(0.5, thickness/100 · B/n) wide, with the opacity `opacity`/100 held to 0–1. Where they cross they grow darker. **The stroke's own opacity does not count**, only the element's.

### What the brush files hold and jas leaves out

`variation` entries other than fixed ones, `colorization`, `overlap`, `fit`, corner tiles, and a bristle's `shape`, `length` and `stiffness` are kept and shown, but change no picture.

## What an edit of the stroke writes

A field of the Stroke panel, and the effects that set `state.stroke_…` (EFFECTS.md), change the strokes of the selection. Each edit writes **only its own group** on every leaf in the selection, also inside groups, and leaves the rest of each stroke as it was:

| edited | written |
|---|---|
| weight | `width`, and the width points as told above |
| cap, join, mitre limit, align, one arrowhead, one arrowhead's scale, `arrow_align`, `dash_align_anchors` | that field alone; an unknown word counts as `butt`, `miter`, `center`, `none`, `tip_at_end` |
| dashed, or any dash or gap | the whole `dash_pattern` from the panel's fields: the first dash and gap, then the second pair and the third. **A pair with an empty field ends the pattern.** Not dashed: an empty pattern. Where the selected strokes differ, a field in which they differ is blank: for a blank first dash or gap the panel's own last value is written, plain 12, and any other blank field is an empty one |
| profile, flip | the width points |

**An element without a stroke gets one by any of these edits**, also by a change of the profile: a copy of the stroke of the first selected element, with the edit in it; if that has none, of the first stroke found among the selected leaves; else of the stroke for new elements. The stroke for new elements gets the same edit in its own group.

*Example.* A path without dashes is selected. Dashed is ticked: the pattern is 12, 12. The second dash is set to 5: no change, for its gap is empty. The second gap is set to 6: 12, 12, 5, 6.

*Example.* A line of 3 pt, a path of 6 pt and a rect without a stroke are selected, and the profile is set to `taper_both`. The line gets 0, 1.5, 0, the path 0, 3, 0, and the rect a stroke of 3 pt without width points. If the weight is then set to 10, the points become 0, 5, 0.

*Example.* Of two selected paths one has the pattern 12, 6, the other 6, 6, 3, 3. The panel shows the first gap, 6, and five blank fields. The first gap is set to 9: both have 12, 9.

## Outline Stroke

**Outline Stroke of the Object menu** makes of every stroke in the selection a shape of its own, filled as the stroke was painted. **The picture stays as it was;** from then on the stroke's edge is an outline like any other. It can be chosen when `active_document.selection_has_stroke_to_outline` is true: a stroke is drawn on a selected element, or on something in a selected group or instance, that is no text and is not locked. It opens no dialog and is one undo step, and none when nothing changes. The operation is `outline_stroke` (OP_LOG.md).

**What it goes through.** Each selected element, and in a group all that is in it, each in its own coordinates, so a stroke in a scaled group stays as thick as it looks. Texts, locked elements and what is in a locked group stay as they are, wherever they stand.

**What a shape becomes:**

| the element | becomes |
|---|---|
| with a stroke and no fill | the stroke's shape, in its place |
| with a fill and a stroke | a group of two: the element without its stroke, and above it the stroke's shape |
| with a hollow arrowhead (`open_…`) | a group: the line with what else is filled with its colour, then each head's white middle with its edge above it |
| painted by a bristle brush | a group of the bristles' shapes, for they are seen through each other |
| a compound shape or another live shape with a fill and a stroke | a group of two: the live shape, still live, without its stroke, and the stroke's shape. Without a fill only the stroke's shape stays, as in the first row, and it is no longer live |
| an instance | a group of what it shows, with the strokes outlined, in its place and no longer tied to its original. The original keeps its stroke. An instance that shows no stroke stays an instance |

What takes the element's place also takes its id, name, lock, visibility, opacity, blend mode, transform and mask. It stays selected, whole.

**The stroke's shape** is exactly the area that is painted, by the rules of this page: weight, caps, joins, mitre limit, `align`, dashes with their alignment and offset, arrowheads, width profile and brush. The curves of the edge are curves, at most 0.01 pt beside the true line, and straight edges are straight. Dashes that meet at the start of a closed piece are one, as the browser paints them. It is a polygon when it is one ring of straight sides, else a path. Parts that lie over each other are one: where a faded stroke's arrowhead lay over its line, or two stamps of a pattern brush over each other, it is no longer darker there.

**What it is filled with.** The stroke's colour and opacity; of a brush, the colour it paints in. A stroke's gradient is fitted to the new shape's box by the formulas of BOOLEAN.md, *Gradients*, so that it lies where it did.

**Nothing to outline.** A stroke of no weight and without width points, dashes that cover nothing, and a shape that reaches farther than 1 000 000 pt from the start of its coordinates stay as they are. So does a stroke of more than 5 000 dashes (its length over that of the pattern, times the dashes in the pattern) or stamps of a pattern brush: to join them would take too long. The same holds for dashes much finer than the line is wide round many corners, when more than 300 000 pairs of their edges would have to be looked at in one step. A brush that is not found leaves the plain stroke, as when it is painted.

*Example.* A rect at 12, 12, 48 × 36, yellow with a blue stroke of 6 pt and the opacity 0.5, becomes a group with the rect's id, name and opacity 0.5. In it lie the yellow rect and the blue path `M9,9 L63,9 L63,51 L9,51 Z M15,15 L57,15 L57,45 L15,45 Z`.

*Example.* A line from 90, 30 to 150, 30 of 6 pt with a simple arrow at its end becomes one polygon of seven corners: 90,27 126,27 126,18 150,30 126,42 126,33 90,33.

## Gradients on a part of an element

When the path eraser makes **two or more** elements of one (TOOLS_DRAWING.md), fill and stroke gradients are changed so that each part looks as it did in the whole. Both boxes are painted boxes without the element's transform: of the old path and of the part, half the stroke's width on every side included. If one part is left, its gradient stays as it was and now lies over the smaller box. **The Boolean operations take the same formulas,** also for one part and for a larger box; what they add for other boxes, transforms, `repeat` and `reflect` is in BOOLEAN.md, *Gradients*, and is not done by the eraser.

**Linear.** Along the direction u = (cos `angle`, −sin `angle`), a box has the middle c (its centre · u) and the half length k = half its diagonal. The old box has c₀, k₀, the part c₁, k₁. A stop at L goes to

L′ = 50 · ( (c₀ + (2L/100 − 1)·k₀ − c₁)/k₁ + 1 ).

Then the row is cut to 0–100: first a stop at 0, then those with 0 < L′ < 100, then one at 100. The two new ones have the colour and opacity that the moved row has there: straight between its two neighbours, each of red, green and blue rounded to a multiple of 1/255, opacity unrounded, midpoints not considered; beyond the row, the first or last stop's. They carry the first and the last stop's `midpoint_to_next`. With fewer than two stops, or k₁ = 0, nothing changes.

*Example.* The line 0 to 100, stroke width 0, red to blue (blue with opacity 50), is cut at 30. The part 0–28 ends at 100 with (0.721569, 0, 0.278431), opacity 86; the part 32–100 begins with (0.678431, 0, 0.321569), opacity 84.

**Radial.** `center_x` becomes (x₀ + w₀·`center_x` − x₁)/w₁, the same for y and the focus; `radius` is multiplied by max(w₀, h₀)/max(w₁, h₁). The stops stay. A coordinate whose side in the part is 0 stays. With fewer than two stops nothing changes.

*Example.* The same line with centre 0.5, focus 0.25, radius 100. Part 0–28: centre 1.785714, focus 0.892857, radius 357.142857. Part 32–100: 0.264706, −0.102941, 147.058824.

**Freeform** gradients stay as they are.

`stroke_sub_mode` (`within`, `along`, `across`) is stored, shown and saved, but a stroke's gradient is always painted as `within`: over the element's box, never along the line.
