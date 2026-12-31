# Writing an SVG file

This page says which SVG file jas writes for a document, attribute by attribute, and how each attribute of jas's own is read back. Another program sees a plain SVG drawing; jas itself finds in the same file everything that plain SVG cannot say. The page leans on DOCUMENT.md (the fields), SVG_READING.md (how plain SVG is read), LIVE.md (live elements) and ARTBOARDS_PRINT.md (the page settings and their plain values). Texts have a page of their own, SVG_TEXT.md, *How a text is written*.

## What counts

What counts in a saved file is the document that comes out when it is opened again. Much of what jas writes serves other programs only. This page marks it **for others**: a file without it gives the same document.

Saving never changes the open document and never refuses.

## Numbers

| kind | how it is written |
|---|---|
| lengths and coordinates | points × 4/3, so pixels, rounded to four decimals |
| numbers without a unit (opacity, mitre limit, percentages, width points) and everything in the page settings | as they are, rounded to four decimals |
| the first four numbers of a transform | with as many digits as it takes to read back the very same number |
| the last two numbers of a transform | a length: pixels, four decimals |

Zeros at the end and a point at the end are dropped: `13.3333`, `40`, `0.5`. A minus zero is `0`. The first four numbers of a transform always have a point: `1.0`.

A transform is `matrix(a,b,c,d,e,f)` with commas. Example: a, b, c, d = 0.8660254037844387, 0.5, −0.5, 0.8660254037844387 and e = 10, f = 3 give `matrix(0.8660254037844387,0.5,-0.5,0.8660254037844387,13.3333,4)`.

A length therefore comes back at most 0.0000375 pt off: 10 pt is written `13.3333` and read as 9.999975.

**Text in attributes and content.** `&`, `<`, `>`, `"` become `&amp;`, `&lt;`, `&gt;`, `&quot;`, a carriage return becomes `&#13;`. Characters that XML cannot hold are dropped. A tab or a line end in an attribute (a name, for example) is written as it is and so comes back as a space.

**Links** are `#` and the id. In a link a `%` before two hexadecimal digits is written `%25`, a carriage return `%0D`, and a space, tab or line end at the very end of the id `%20`. The `id` attribute itself is written without this.

## The file from top to bottom

```
<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg"
     xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"
     xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd"
     xmlns:jas="urn:jas:1"
     viewBox="X Y W H" width="W" height="H">
  <sodipodi:namedview id="namedview1"> … </sodipodi:namedview>
  <defs> masters </defs>
  <defs> gradients, filters, masks </defs>
  layers
</svg>
```

- `xmlns:sodipodi` is there only with a `namedview`; `xmlns:jas` with a `namedview`, or if some attribute in the file begins with `jas:`. A document with an artboard has both. Always declaring both does no harm.
- The prefixes must be written exactly like this. jas knows its own attributes and those of Inkscape by the letters `jas:`, `inkscape:` and `sodipodi:`, not by the address behind another prefix.
- `viewBox` is the painted box of everything in the layers, in pixels, `width` and `height` its size without a unit. It is the box of what the file holds, not of the artboards; an empty document gives `0 0 0 0`. One pixel of the `viewBox` is one pixel of the size, so the user unit is 1 px. jas takes no document field from it; but a file without pages gets its artboard from it in the app (SVG_READING.md, *The size of the drawing and the user unit*).
- The `namedview` is written only when it has something to say (*Artboards and page settings*). Each `defs` is written only if it is not empty.
- Masters are written sorted by id. A master is written like any other element.
- The selection and the number of the selected layer are not written.

## What every element carries

These follow the element's own attributes. Their order does not matter.

| field | written as | when |
|---|---|---|
| `id` | `id` | it has one |
| `name` | `inkscape:label` | it has one that is not empty |
| `locked` | `jas:locked="true"` | locked |
| `opacity` | `opacity`, four decimals | below 1, after rounding |
| `transform` | `transform="matrix(…)"` | it is not null, even if it changes nothing |
| `visibility` invisible | `display="none"` | |
| `visibility` outline | `jas:visibility="outline"` | |
| `mode` | `mix-blend-mode: color-dodge` in `style`, `-` for `_` | not `normal` |
| `mask` | `mask="url(#jas-m1)"` or `jas:mask` | see *Masks* |
| `tool_origin` | `jas:tool-origin` | on a path only |

Layers and groups have in addition:

| field | written as | when |
|---|---|---|
| `isolated_blending` | `jas:isolated-blending="true"`, and `isolation: isolate` in `style` for others | true |
| `knockout_group` | `jas:knockout-group="true"` | true |
| `color` of a layer | `jas:layer-color="#ff8800"`, in small letters | it has one of this form, `#` and six hexadecimal digits; any other string is dropped |
| `print` of a layer | `jas:layer-print="false"` | false |

An element has one `style` attribute at most; its declarations are joined with `; `.

**Reading them back.**

- `jas:locked`, `jas:knockout-group` count only as exactly `true`. `1` or `yes` is not locked.
- `jas:visibility` counts only as `outline`. With `display="none"` beside it the element is invisible.
- `isolated_blending` is true if either `jas:isolated-blending` is `true` or the style says `isolate`.
- These attributes, and `jas:tool-origin`, are read on an element of any kind, also in a file that jas did not write.
- `jas:layer-color` counts only on a `g` that is marked as a layer, and only in the form above: `#f80`, `red` and `#ff880080` are no colour. `jas:layer-print` counts only there too, and only as exactly `false`.
- An empty name, id or `jas:stroke-brush` is null; an empty `jas:tool-origin` stays an empty string.
- None of jas's own attributes is inherited, and none counts in a style.

## Layers and groups

A layer is `<g inkscape:groupmode="layer" …>` with its children inside, a group a `<g …>`. An empty layer is written too.

Everything at the top of a document is a layer. If a document holds something else there, a group comes back as a layer without a colour, and a leaf is written in a layer of its own, without a name, and comes back in it. A document without any layer comes back with one empty layer named `Layer`.

## Shapes

| type | written as |
|---|---|
| `rect` | `<rect x y width height>`, and both `rx` and `ry` when at least one of them is not written as `0` |
| `ellipse` | `<circle cx cy r>` when both radii are written with the same digits, else `<ellipse cx cy rx ry>` |
| `line` | `<line x1 y1 x2 y2>`, with a stroke and no fill |
| `polyline`, `polygon` | `points="x,y x,y"` |
| `path` | `<path d>` |

A path has besides:

| field | written as | when |
|---|---|---|
| `fill_rule` | `fill-rule="evenodd"` | even-odd |
| `width_points` | `jas:width-points="t,left,right t,left,right"` | there are any; a line has it too |
| `stroke_brush` | `jas:stroke-brush`, the string as it is, `library/brush` (STROKES.md) | it has one |
| `stroke_brush_overrides` | `jas:stroke-brush-overrides`, the string as it is | it has one |

**The numbers of width points stay in points**, although everything around them is in pixels. When they are read, the groups are parted by white space of any kind, and a group that is not exactly three numbers with two commas is dropped, while the others stay in their order: `0,1,2 0.5,3 1,2,3` gives two points, `0, 1, 2` none. No number is held to a limit. Width points are read on `line` and `path`, brushes on `path` only.

**Path data.** Each command is a letter with its numbers, all absolute, and commands are parted by a space. A comma stands between x and y, a space between points.

| command | written |
|---|---|
| `M`, `L`, `T` | `M0,0`, `L40,53.3333`, `T4,8` |
| `C` | `C1.3333,2.6667 4,5.3333 6.6667,8` |
| `S`, `Q` | `S4,5.3333 6.6667,8`: two points |
| `A` | `Arx,ry rotation large,sweep x,y`; the rotation in degrees, the two flags 0 or 1 |
| `Z` | `Z` |

`S`, `T` and `A` come back as `C`, `Q` and one or more `C` (SVG_READING.md, *Path data*). A path that does not begin with `M` comes back without the commands before the first `M`. An empty path keeps an empty `d`.

*Example.* A document with a layer named `L` and in it a rect 10, 20, 30 by 40 with rounded corners of 3, red, at half opacity, locked, named `Box`:

```
<g inkscape:groupmode="layer" inkscape:label="L">
  <rect x="13.3333" y="26.6667" width="40" height="53.3333" rx="4" ry="4"
        fill="rgb(255,0,0)" stroke="none" opacity="0.5" jas:locked="true" inkscape:label="Box"/>
</g>
```

## Paint

**Every shape and every text says both its fill and its stroke**, `none` included; a line says its stroke only. This matters: a `use` of an element stays a live reference only if the element says its own paint (SVG_READING.md, *A use that stays live*).

**Colours** are `rgb(r,g,b)`, each part times 255 and rounded to a whole number, a half upwards. (A percentage p in an `rgb()` that was read is p · 2.55 of 255, worked out in double precision, and so can lie a hair below the half: `rgb(50%,10%,70%)` is saved as `rgb(127,26,179)`.) A colour of HSB or CMYK is turned into RGB first. A colour with an alpha below 1 is `rgba(r,g,b,a)`; when it is read, alpha goes into the opacity of the fill or stroke and the colour is opaque.

**Fill:** `fill`, and `fill-opacity` when the opacity is below 1.

**Stroke:** `stroke="none"` alone, or

| field | written as | when |
|---|---|---|
| `color` | `stroke` | always |
| `width` | `stroke-width`, px | always |
| `miter_limit` | `stroke-miterlimit` | always |
| `linecap` | `stroke-linecap` | not `butt` |
| `linejoin` | `stroke-linejoin` | not `miter` |
| `opacity` | `stroke-opacity` | below 1 |
| `dash_pattern` | `stroke-dasharray="5.3333,2.6667"`, px | not empty |
| `dash_offset` | `stroke-dashoffset`, px | not 0 |
| `dash_align_anchors` | `data-jas-dash-align-anchors="true"` | true |
| `align` | `jas:stroke-align="inside"` or `outside` | not `center` |
| `start_arrow`, `end_arrow` | `jas:start-arrow`, `jas:end-arrow`, the arrow's name | not `none` |
| `start_arrow_scale`, `end_arrow_scale` | `jas:start-arrow-scale`, `jas:end-arrow-scale`, percent | not 100 |
| `arrow_align` | `jas:arrow-align="center_at_end"` | not `tip_at_end` |

The mitre limit has to be written even when it is 10, because an SVG file without one means 4. (Only an older file of jas means 10: *Older files*.)

An unknown word is read as the plain value: an unknown arrow is no arrow, an unknown align is `center`, a scale that is no number, such as `50%`, is 100, but `0` and `-5` stand. All these attributes need a stroke; without one they are nothing. `data-jas-dash-align-anchors` counts as `true` or `1`. Arrowheads, brushes, inside and outside strokes and varying widths are not drawn into the file, so another program shows an ordinary stroke in the middle of the outline.

## Gradients

A gradient is written twice.

**For jas**, the attribute `jas:fill-gradient` or `jas:stroke-gradient` on the element holds the whole gradient as JSON in the form of DATA.md, its quotation marks written `&quot;`. Numbers have at most six decimals. The fields that DATA.md marks as left out when they are plain are left out; but a radial gradient whose `aspect_ratio` is not 100 must say its `radius`, even 100.

**For others**, a `linearGradient` or `radialGradient` with the id `jas-g1`, `jas-g2`, … stands in the second `defs`, numbered in the order of writing, and the paint points at it:

| the element's solid paint | is written |
|---|---|
| a colour | `fill="url(#jas-g1) rgb(255,0,0)"`, and `fill-opacity` as usual |
| none | `fill="url(#jas-g1)"` |

The same goes for the stroke. A gradient of kind `freeform` or with fewer than two stops has only the JSON, and the paint stays plain.

**Who wins.** If the JSON can be read, it alone is the gradient, and the solid `fill` is the colour after the `url`, or null if there is none. If the JSON is missing or cannot be read, the standard gradient is read by the rules of SVG_READING.md, *Gradients*. That gives the same picture but other numbers. For a file that only jas will open, the JSON and a plain `fill` or `stroke` without any `url` are enough.

**Odd JSON.** Readable is every valid JSON object, even `{}`; a list, `null`, an empty string or a comma too many is not. In it a missing field, a field of the wrong kind (`"angle":"30"`) and an unknown word are plain: angle 0, aspect ratio 100, stop opacity 100, midpoint 50, location 0, method `classic`, type `linear`, no stops, a node's `spread` 25. Unknown fields are passed over, stops keep their order, and numbers are not held to any limits. A colour is an object as in DATA.md; its missing parts are 0 and its alpha 1, an unknown `space` is `rgb`, and anything that is no object, also `"#ff0000"`, is black. A thing in the list of stops that is no object is a plain stop.

Two things are lost:

- A gradient on a text is not written at all, in neither form.
- A `stroke_gradient` on an element whose `stroke` is null: the bare `url` is read as a stroke that is black, 0.75 pt wide.

### The standard form

It lies on the box B of the element, before its transform: the painted box for a path and a line, the geometric box for the others. All coordinates are in pixels with all their digits; `gradientUnits` is `userSpaceOnUse`.

**Stops:** `offset` = location ÷ 100, `stop-color`, and `stop-opacity` when below 1. The opacity is the stop's `opacity` ÷ 100, or the colour's alpha if that opacity is 100. Midpoints, method, dithering and how a stroke's gradient runs are not said.

**Linear.** With the centre c of B, half its diagonal h, and the angle α: x1, y1 = c − h·(cos α, −sin α) and x2, y2 = c + h·(cos α, −sin α).

**Radial.** `cx`, `cy` are `center_x`, `center_y` as parts of B; `r` is `radius` ÷ 100 · half the longer side of B. `fx`, `fy` are written only if the gradient has a focus. If `aspect_ratio` is not 100, the gradient is written as a circle about the origin, with `gradientTransform` = the matrix {cos α, −sin α, k·sin α, k·cos α, x, y}, where k is the aspect ratio ÷ 100 and x, y the centre; the focus is given in that frame.

**Spreading.** `reflect` and `repeat` add `spreadMethod`. SVG then repeats the piece between two points, so the piece from the first stop to the last is written: with f and l their locations ÷ 100, a linear gradient starts at the point f of the way and ends at l, and `offset` = (location ÷ 100 − f) ÷ (l − f). For a radial one f is 0, `r` is multiplied by l, and the centre moves to focus + l·(centre − focus). If the piece has no length, `pad` is written.

*Example.* A rect 10, 20, 30 by 40 with a linear gradient at 30°: B is 13.3333, 26.6667, 40 by 53.3333 px, c = 33.3333, 53.3333 and h = 33.3333, so x1 = 4.4658, y1 = 70, x2 = 62.2008, y2 = 36.6667.

## Masks

A mask stands in the second `defs` as `<mask id="jas-m1" …>`, numbered in the order of writing. The masked element points at it with `mask="url(#jas-m1)"`; if the mask is disabled, with `jas:mask="url(#jas-m1)"` instead, which other programs do not see. A mask inside a mask has its own entry.

| setting | attribute on the `mask` | when |
|---|---|---|
| `clip` false | `jas:clip="false"` | |
| `invert` true | `jas:invert="true"` | |
| `disabled` true | `jas:disabled="true"` | |
| `linked` false | `jas:linked="false"` | |
| `unlink_transform` | `jas:unlink-transform="matrix(…)"` | not null |

**The least that jas needs** is this, with the subtree as the only child:

```
<mask id="jas-m1" jas:invert="true"><rect …/></mask>
```

**Reading.** A mask counts as one of jas's when its id begins with `jas-m` or when it has at least one of the five attributes. Then

- `clip` is true unless the attribute is exactly `false`, `linked` likewise; `invert` and `disabled` are true only if it is exactly `true`;
- `jas:unlink-transform` counts only as one `matrix(…)` of six numbers; any other transform, such as `translate(4 0)`, is null;
- the region (`x`, `y`, `width`, `height`) is ignored and nothing is cropped;
- one child is the subtree, whatever its kind; several children, or none, become a group without a name.

`jas:mask` wins over `mask`, and always gives a disabled mask. If its address finds nothing, there is no mask, even if `mask` beside it is good; only an empty `jas:mask` counts as not there. The mask it names is read like any other: as one of jas's if it is one. Any other `mask` is read by SVG_READING.md, *mask*.

**For others** the mask has more in it:

- `maskUnits` and `maskContentUnits` are `userSpaceOnUse`, and `x`, `y`, `width`, `height` are the box around the element and the subtree.
- **Helpers** are marked with `data-jas-mask-helper`. `ground` (a white rect of the region) and `bbox` (a black polygon where the subtree's box lies) are skipped by jas with all they hold. `subtree` (a `g` with a filter) and `unlink` (a `g` with a transform) are looked through: their children count as if they stood directly in the mask.
- `invert` true: the `ground`, and over it the subtree in a `subtree` group with the filter whose matrix is `0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 1 0`, which makes it black. `clip` false without `invert`: the `ground`, the `bbox`, and the subtree made white with `0 0 0 0 1 0 0 0 0 1 0 0 0 0 1 0 0 0 1 0`. `clip` true without `invert`: the subtree alone. The filters have the ids `jas-mf1`, …, with the number of their mask.
- A mask that is not linked must not follow the element. The subtree then stands in an `unlink` group with the transform: inverse of the element's transform · `unlink_transform`. It is left out when that changes nothing.

## Live elements

A live element is a `<g data-jas-live="kind" …>` with the attributes that every element has. Except for the operands of a compound shape and the child of a transformed shape, **what is drawn inside is for others**: jas does not read it. An empty `<g …/>` is enough. A `g` whose needed attribute is missing, or whose kind is unknown, is read as an ordinary group with what is in it.

The element's own `fill` and `stroke`, for the kinds that write them as attributes, stand there only if the element has them; without them it has none. What such a `g` says of paint is not inherited by what is inside.

### Compound shapes

`data-jas-operation` is `union`, `subtract_front`, `intersection` or `exclude`; anything else is read as `union`. `data-jas-schema="2"` must be written (*Older files*). Then the own paint; inside, the operands in their order.

```
<g data-jas-live="compound_shape" data-jas-operation="subtract_front" data-jas-schema="2" fill="rgb(255,0,0)">
  <rect …/><rect …/>
</g>
```

### References

A reference is `<use href="#target" …/>` with the common attributes when all of this holds: it has no own fill, no own stroke, no instance transform, and its target is not itself invisible, wherever it stands: a top layer, an operand of a compound shape, the child of a transformed shape and a master count too (a target that does not exist, or that is found only inside a mask, does not count as invisible).

Every other reference is

```
<g data-jas-live="reference" data-jas-target="a" data-jas-own-fill="{…}" data-jas-own-stroke="{…}"
   data-jas-instance-transform="matrix(…)" transform="matrix(…)">a drawn copy without ids</g>
```

The own fill and stroke are JSON in the form of DATA.md, each only if it is there. `null` and JSON that cannot be read give none; missing fields are plain as in a gradient, but a stroke without `width` has the width 0. `fill` and `stroke` as attributes say nothing on this `g`. `data-jas-target` is needed; it is the bare id, without `#` and without `%25`.

A needed attribute may be empty here and in the other kinds: it is then an empty string. An instance transform, like M and W below, counts only as `matrix(…)`.

The `g` form can say every reference and always comes back as one. A `use` is read by the rules of SVG_READING.md, *use*. In what jas writes it stays live, except in two cases: its target stands only inside a mask, or the `use` leads back to itself, straight, through other references, or because the target contains it. Then a copy or nothing comes back; in the second case the notice on opening says so (LEFT_OUT.md, *Copies that lead back to themselves*). An instance transform is also taken from a `use` that has the attribute and stays live.

> **Not so yet (bug 53).** An instance of a group that stands among the layers comes back as a plain copy, or not at all when nothing in the group can be seen.

> **Not so yet (bug 67).** Inside a compound shape an instance of a hidden shape comes back hidden.

### Generated shapes

`data-jas-concept` (needed) is the concept's id, `data-jas-params` its parameters as JSON; if that cannot be read, there are none. Then the own paint. Inside, for others, the drawn outline as one even-odd `path`.

### Recorded shapes

`data-jas-inputs` holds the ids of the inputs, parted by commas alone; empty ones are dropped, spaces are kept. `data-jas-ops` (needed) is the list of operations as JSON, `[{"op":…,"params":{…},"targets":[…]}]`; if it cannot be read, the list is empty. In an operation a missing `op` is empty, missing `params` are null and missing `targets` an empty list. Then the own paint, and the drawn outline.

### Transformed shapes

M is the shape's `matrix`, W its own `transform`.

| attribute | value |
|---|---|
| `data-jas-scale-strokes` | `true` or `false` |
| `data-jas-matrix` | M |
| `data-jas-own-transform` | W, only if it is not null |

- **Strokes scale along:** the `g` has `transform` W · M (first M, then W), and inside is the child.
- **Strokes do not scale:** the `g` has `transform` W, if any. Inside is, for others, a copy of the child drawn with M already applied, without ids; and then the child itself in `<g display="none" data-jas-transformed-source="true">`.

**Reading.** M comes from `data-jas-matrix`, W from `data-jas-own-transform`; the `transform` attribute is ignored when `data-jas-matrix` can be read, and else is M; without either, M changes nothing. The child is the one in the hidden source, or, without one, the only child. With no child or several it is an ordinary group. `data-jas-scale-strokes` counts only as `true`.

A transformed shape without an id takes over its child's id when it is read, and the child then has none.

> **Not so yet (bug 59).** So an instance of the child comes back as one of the wrapper, and is `invisible` when the wrapper is.

## Artboards and page settings

All of it stands in the `namedview`, the first child of the root. It is written when there is an artboard, or when a switch, the document setup or the print settings differ from their plain values. On reading, only a `namedview` directly under the root counts, wherever it stands there.

**The two switches** are attributes of the `namedview`: `jas:fade-region-outside-artboard="false"` and `jas:update-while-dragging="false"`, each only when false. Anything but `false` is true. Of several `namedview` only the first is asked for the switches; pages are taken from all.

**An artboard** is a page of Inkscape:

```
<inkscape:page x="0" y="0" width="400" height="266.6667" id="abcd1234" inkscape:label="Page 1"/>
```

in pixels, in the order of the artboards. jas's own part is added only where it is not plain:

| field | attribute |
|---|---|
| `fill` | `jas:fill`, the string as it is; without it `transparent` |
| `show_center_mark` | `jas:center-mark="true"` |
| `show_cross_hairs` | `jas:cross-hairs="true"` |
| `show_video_safe_areas` | `jas:video-safe-areas="true"` |
| `video_ruler_pixel_aspect_ratio` | `jas:video-ruler-pixel-aspect-ratio`, if not 1 |

A page of Inkscape itself is read the same way. The name is `inkscape:label`, else `label`, else the id; so an artboard with an empty name comes back named by its id. Without an id, the id is an empty string. A number that is missing or has a unit is 0, and a negative size stands. The marks count only as `true`. Two pages with the same id both stay. The size is multiplied by the user unit like everything in the file.

**The document setup** is one element, written when any field differs from its plain value, and then with all fields, except that `page-isolated-blending="true"` and `page-knockout-group="true"` stand there only when true. **Its lengths are points, not pixels.**

```
<jas:document-setup bleed-top="9" bleed-right="3" bleed-bottom="3" bleed-left="3" bleed-uniform="false"
  show-images-outline="false" highlight-substituted-glyphs="false" grid-size="72" grid-color="#ff0000"
  paper-color="#ffffff" simulate-colored-paper="false" transparency-flattener-preset="medium_resolution"
  discard-white-overprint="false"/>
```

**The print settings** are one element with children, written when any field differs, again with all fields and in points:

| element | attributes |
|---|---|
| `jas:print-preferences` | all fields that are not objects; `printer-name` only if it is not null |
| in it `jas:marks-and-bleed` | the fields of `marks_and_bleed` |
| in it `jas:output` | the fields of `output` but `inks`; for each ink a child `<jas:ink name print frequency angle dot-shape/>` |
| in it `jas:graphics`, `jas:color-management`, `jas:advanced` | the fields of these |

In all of them the attribute's name is the field's name with `-` for `_`. The fields, their words and plain values are in ARTBOARDS_PRINT.md.

**Reading them back.** The order of attributes does not matter, and `jas:` may stand before each. A missing or unreadable field is plain. True is `true`, `1` or `yes`, false is `false`, `0` or `no`, in small letters only; any other word leaves the plain value. An unknown word in a field that has fixed words is plain; strings and colours are taken as they are. `copies` must be a whole number not below 0, else it is 1. Numbers are not held to any limits here. Without any `jas:ink` the four plain inks come back; an ink's missing fields are `name` empty, `print` true, `frequency` 75, `angle` 45, `dot-shape` `round`. If an element stands there twice, the last wins. Settings that are all plain leave the document without a setup or print settings of its own. Outside a `namedview` these elements do nothing.

*Example.* `<jas:document-setup bleed-top="abc" jas:bleed-left="7" bleed-uniform="0" show-images-outline="yes" simulate-colored-paper="on"/>` gives bleed 0, 0, 0 and 7 at the left, not uniform, images in outline, and the paper not simulated.

## Older files

jas still reads what its earlier versions wrote.

| in the file | is read as |
|---|---|
| a compound shape without `data-jas-schema`, or with a lower number than 2 | its `transform` repeated what the operands carry. If the topmost operand's transform is the same as the group's, the group's is dropped; else, if all operands have one and the same transform F, the group's becomes: group's · inverse of F; else it stays |
| a transformed shape without `data-jas-matrix` | its `transform` is the matrix M, and W is null |
| a radial gradient in JSON with no `radius` and an `aspect_ratio` other than 100 | that number is the `radius`; the aspect ratio becomes 100 and the angle 0 |
| an older jas file (SVG_READING.md, *Attributes that are no attributes*) with no `stroke-miterlimit` | 10 |
| `urn:jas:1:` for `jas:` before the name of an attribute | the same, but only on a `mask`, for `jas:mask`, and for everything that a text and its tspans carry |

*Example.* A compound shape with `transform="translate(4 0)"` and no schema, whose two operands both have `translate(4 0)`: the compound has no transform, the operands keep theirs.

## What does not come back

| in the document | after saving and opening |
|---|---|
| selection, selected layer | nothing selected, layer 0 |
| colours in HSB or CMYK, colours between the steps of 1/255 | RGB at whole steps; those inside a gradient's JSON stay exact |
| alpha in a colour | multiplied into the paint's opacity |
| `S`, `T`, `A` | `C`, `Q`, `C` |
| `tool_origin` on anything but a path | null |
| a gradient on a text | null |
| a master without an id | gone |
| a second element with the same id | without id |
| a reference that leads back to itself | a copy or nothing (*References*) |
| the order of masters | sorted by id |
| an empty name | null, or the id for an artboard |
| tab and line end in a name or id | a space |
| containers more than 64 deep | opened (SVG_READING.md, *Too deep*) |
| an area text without height or without width | a point text |
| some fields of a text | SVG_TEXT.md, *What a text loses* |

Everything else comes back within the rounding above.
