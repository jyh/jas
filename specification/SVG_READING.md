# Reading an SVG file

This page says which document comes out of the text of any SVG file. It covers the XML, the size and units, what becomes a layer, a group, a leaf or nothing, `use`, shapes, path data, transforms, paint, gradients, clip paths and masks. It leans on DOCUMENT.md for elements and boxes, on CSS.md for style sheets, the cascade, colours and which value is valid, on SVG_TEXT.md for texts, on SVG_WRITING.md for the attributes that jas itself writes, and on LEFT_OUT.md for the notice about what was not read.

All numbers in the examples are points unless they stand inside a file. "The viewport" is the rectangle that percentages refer to. "Drawn elements" are `rect`, `circle`, `ellipse`, `line`, `polyline`, `polygon`, `path`, `text`, `g`, `a`, `switch`, `svg`, `symbol`, `use`, `image`, `foreignObject`, and inside texts `tspan` and `textPath`.

## The order of the steps

The order decides the outcome wherever two rules meet.

1. The text becomes a tree of XML elements. Only here can a file be refused.
2. Attributes that count only when a style says them are taken away (*Attributes that are no attributes*).
3. Style sheets and `style` are written into the attributes. From here on "attribute" means the value after the cascade (CSS.md).
4. Elements of foreign namespaces and elements whose conditions fail are set aside.
5. Groups nested deeper than 64 are opened (*Too deep*).
6. The user unit is fixed from the root.
7. Every `use` is either kept as a live reference or opened, and opened symbols get their viewport.
8. From the root down: lengths, percentages, inherited paint, transforms, nested `svg`, `switch`, `a`, texts, and the splitting for `paint-order`.
9. Transforms that need an element's own box, the innermost element first.
10. Groups nested deeper than 64 are opened once more, because step 7 may have made new ones.
11. Elements are built, then get their gradients, then their clip paths and masks.
12. The top level is sorted into layers, the root's opacity is applied, alphas of colours go into opacities, and repeated ids are cleared.

## When a file is refused

jas refuses a file, and opens nothing (LEFT_OUT.md, *When the notice is shown*), when it is not well-formed XML by the rules below, or when it is an HTML page, that is, when its root is `html`, in small letters or capitals. (A paste of such a page is a text, CLIPBOARD.md.) Everything else opens: a file without anything drawable gives **one layer named `Layer` without children**, and an unreadable number, colour, path or address costs only itself. No other name of a root is refused: `<g>` or `<foo>` as root open too, and are read as if the root were `svg`.

**Forgiven before the reading.** Characters that XML cannot hold (control characters other than tab, line feed and carriage return; U+FFFE, U+FFFF) are dropped wherever they stand. Then CR LF and a lone CR become LF. A byte order mark at the start is passed over. The version and the encoding that the XML declaration names are not looked at.

**Refused:**

- an empty text, a text cut off anywhere, a missing root, an end tag that does not match its start tag letter for letter;
- anything but white space, comments and processing instructions after the root;
- `<?xml …?>` anywhere but at the very start (white space before it is enough), and a processing instruction whose target is `xml` in any case or has a colon;
- an attribute without quotes, without a value, without white space before it, or said twice on one element; `<` in an attribute's value;
- a bare `&`; a reference to a character that XML does not allow, such as `&#1;`; an unknown entity (but see below); `]]>` in plain text;
- `--` inside a comment, or a comment that ends in `--->`;
- names that are not XML names, or have more than one colon.

**DOCTYPE.** At most one, before the root. Its name need not fit the root. The internal subset may hold comments, processing instructions, `%name;`, and well-formed `ENTITY`, `NOTATION`, `ELEMENT` and `ATTLIST` declarations; any other declaration refuses the file. Default values from an `ATTLIST` are not applied. Nothing is ever fetched from outside.

**Entities.** The five of XML and `&#10;`, `&#x1F600;` (small `x` only) are read once; what they give is not read again. `<!ENTITY name "value">` is put in as text wherever `&name;` stands, before the tags are read, so it may hold whole elements. An entity may use others, whatever their order; one that leads back to itself refuses the file when it is used. The first definition of a name counts, and one for `amp` or `lt` replaces that of XML. An entity that is defined by an address (`SYSTEM`, `PUBLIC`) is an unknown one. A `"` that comes out of an entity ends the attribute's value like any other. Inside CDATA a known entity of the file is replaced as well; an unknown one, and the five of XML, stay there as written. If putting in one entity would add more than 16 777 216 bytes (uses × length), the file is refused.

An unknown entity refuses the file, `&nbsp;` too. But if the DOCTYPE names an external part (`SYSTEM` or `PUBLIC`) or the subset uses a `%name;`, and the XML declaration does not say `standalone="yes"`, the unknown entity just vanishes.

**Namespaces.** Refused: `xmlns:p=""`; binding `xml` or `xmlns` to a wrong address, or another prefix to theirs; an element with the prefix `xmlns`; two attributes of one element that have the same local name and, through different prefixes, the same namespace. A prefix that nobody declared is forgiven. On attributes, undeclared `xlink`, `svg`, `jas`, `inkscape` and `sodipodi` have their usual meaning.

An **element** counts when it is in the root's own namespace (also if the root has none), or in that of SVG, jas, Inkscape or Sodipodi; its prefix does not matter. Any other element is dropped with all it holds, even SVG elements inside it. An element with an undeclared prefix is dropped too.

**Links.** `href` and an attribute `href` in the namespace `http://www.w3.org/1999/xlink`, whatever its prefix, both count. If both are there, plain `href` wins, even when it is empty. Any other spelling of that namespace's address makes the link no link.

In attribute values a tab or line feed becomes a space. CDATA is plain text.

### Attributes that are no attributes

These do nothing as XML attributes and count only in a `style` or a style sheet: `mix-blend-mode`, `isolation`, `mask-mode`, `text-decoration-style`, `text-decoration-thickness`, `white-space`, `white-space-collapse`, `overflow-x`, `overflow-inline`, `font-variant-caps`, `text-transform`. (`text-transform` does count in an *older jas file*.)

An **older jas file** is one that has the namespace `urn:jas:1`, any `jas:` or `data-jas-` attribute or `jas:` element; or that declares the Inkscape namespace and has a `g` with `inkscape:groupmode="layer"`, but nowhere `inkscape:version` or `sodipodi:docname`. Files that jas saves today count as such.

### Conditions

On a drawn element:

- `systemLanguage`, when present, must have in its comma list `en` or something that begins with `en-`, in any case. An empty value fails.
- `requiredExtensions`, when present, must name (space list) at least one address, and only `http://www.w3.org/1999/xhtml` and `http://www.w3.org/1998/Math/MathML`. An empty value fails.
- `requiredFeatures` is not asked.

An element that fails is treated as if it were not there, with all it holds: a `use` that points at it draws nothing, and a gradient inside it is not found. But a `use` that points at a shape or a group inside it draws a copy of that. The root, a `clipPath` and a gradient are not asked for conditions; the children of a `clipPath` are.

## The size of the drawing and the user unit

**viewBox** is four numbers with white space and at most one comma between them. If its width or height is not above 0, or anything else is wrong, there is no viewBox.

**The user unit.** One user unit is 0.75 · k points.

- Without a viewBox k = 1, whatever the root's size.
- With one, k is the smaller of width ÷ viewBox width and height ÷ viewBox height, with the root's `width` and `height` in pixels. Percentages, viewport units (`vw` …), `auto` and negative or unreadable sizes say nothing: then the other side alone decides; if neither says anything, or k is not above 0, k = 1.

`preserveAspectRatio` of the root changes nothing. The viewBox's origin is not subtracted: a rect at x 100 in a viewBox that begins at 100 has `x` = 100 units, not 0. Nothing is clipped to the viewBox.

| root | one unit is |
|---|---|
| `viewBox="0 0 10 10" width="50.8mm"` | 14.4 pt |
| `viewBox="0 0 100 100" width="200" height="100"` | 0.75 pt |
| `width="4in" height="4in"`, no viewBox | 0.75 pt |

Reading makes no artboard, except from the pages that jas and Inkscape write (SVG_WRITING.md). When the app opens a file without pages, the artboard is the viewBox as a rectangle in points; without a viewBox, 0, 0 and the root's width and height, if both are absolute; else the plain artboard (ARTBOARDS_PRINT.md).

**Other attributes of the root.** Its `transform`, `display`, `clip-path`, `mask` and blend mode do nothing. Paint, font and `visibility` are inherited. Its `opacity` below 1 is multiplied into the layer when the document has exactly one; otherwise one new layer with that opacity takes all layers as its children.

## Lengths and percentages

### Units

A length is a number with a unit directly behind it, in any case. The table gives user units; every length is afterwards multiplied by the user unit of the root. So `1in` inside a drawing is always 96 units, however the viewBox scales it.

| unit | user units |
|---|---|
| none, `px` | 1 |
| `in`, `cm`, `mm`, `Q` | 96, 96/2.54, 96/25.4, 96/101.6 |
| `pt`, `pc` | 96/72, 16 |
| `em`, `ic` | the element's font size |
| `ex`, `ch` | 0.5 of it |
| `cap`, `lh` | 0.7 and 1.2 of it |
| `rem`, `ric`, `rex`, `rch`, `rcap`, `rlh` | the same of the root's font size |
| `vw`, `vi`, `cqw`, `cqi`, and `svw`, `lvw`, `dvw` … | 1/100 of the root's width |
| `vh`, `vb`, `cqh`, `cqb`, and `svh`, `lvh`, `dvh` … | 1/100 of the root's height |
| `vmin`, `vmax`, `cqmin`, `cqmax` and their kin | 1/100 of the smaller or larger |

The root's width and height for `vw` and its kin are the root's `width` and `height` where they are lengths above 0 and no percentages, else the viewBox's, else 300 and 150. A `vw` in the root's own size is worked out from the viewBox's, or from 300 and 150: with `width="50vw"` and no viewBox, `100vw` in the drawing is 150 units, and `100%` is 75.

The font size without any is 16. The words of `font-size` are `xx-small` 9, `x-small` 10, `small` 13, `medium` 16, `large` 18, `x-large` 24, `xx-large` 32, `xxx-large` 48; `smaller` divides the parent's size by 1.2, `larger` multiplies it by 1.2; `%`, `em` and `ex` refer to the parent's size.

**Numbers** may have a sign, a fraction and an exponent. A point needs a digit behind it: `5.` is no number. White space between number and unit, an unknown unit, `inf` and `nan` make the length unreadable. An unreadable length counts as not said.

### Percentages

`x`, `width`, `cx`, `rx`, `x1`, `x2` take the viewport's width; `y`, `height`, `cy`, `ry`, `y1`, `y2` its height; `r`, `stroke-width`, `stroke-dasharray` and `stroke-dashoffset` take √((w² + h²)/2).

The viewport is that of the nearest `svg` or opened symbol above: its viewBox width and height, or without a viewBox its own width and height. For a root without a viewBox a missing or unreadable `width` counts as 300, a `height` as 150, a percentage as that part of 300 or 150; a side that is 0 or negative is taken as it is. Inside a gradient, a clip path or a mask, and for its own `x`, `width` and the like, the viewport is that of the place where it stands in the file, not that of the element which uses it.

### calc()

Wherever a length, a number or an angle is read, except in the `transform` attribute, `points`, `d`, `viewBox` and `pathLength`, `calc()`, `-webkit-calc()`, `min`, `max`, `clamp`, `abs`, `sign`, `round`, `mod`, `rem`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `pow`, `sqrt`, `hypot`, `log` and `exp` are computed, with `pi`, `e`, `infinity`, `-infinity` and `NaN`.

- `+` and `-` need white space on both sides. `*` and `/` do not. A sign belongs to a number: `-3px` is fine, `-(3px)` is unreadable.
- `*` needs a bare number on one side, `/` one on the right, unless both sides of the `/` are of one kind: `4px / 2px` is 2.
- Kinds must fit: a length and a bare number cannot be added or compared, not even with a bare 0. `max(1px, 2)` is unreadable. A result that is a bare number is taken as user units.
- `sin`, `cos` and `tan` take a bare number as radians. `asin`, `acos`, `atan` and `atan2` give an angle.
- `round(` *strategy*`, a, b)` has the strategies `nearest` (plain; a tie goes up), `up`, `down`, `to-zero`. b may be missing for bare numbers and is then 1. `clamp` takes `none` for a missing bound.
- Brackets left open at the end are closed. More than 99 inside one another, not counting the outermost, is unreadable.
- NaN gives 0. Infinity, and anything beyond, is held to ±33 554 428 user units.
- A negative result for something that cannot be negative (`width`, `height`, `r`, `rx`, `ry`, `stroke-width`, a dash) becomes 0. That counts as said: `rx="calc(-1px)" ry="3"` gives 0 and 2.25.

*Example.* In a viewport 100 high, `x="calc(1px + 2 * 3px)"` is 5.25, `y="calc(10% - 1px)"` is 6.75, `width="calc(4)"` is 3, `x="calc(1px+2px)"` is unreadable, so 0.

## What becomes of each element

| element | becomes |
|---|---|
| `g`, `a` | a group; the address of the `a` is lost |
| `switch` | a group that holds only its first child that can be read (a shape, text, `g`, `a`, `switch`, `svg` or `use` whose conditions hold, also one with `display: none`); without one an empty group |
| nested `svg` | a group with a transform and, most often, a mask |
| `use` | a live reference, or what it points at |
| `rect`, `line`, `polyline`, `polygon`, `path`, `text` | the element of that name |
| `circle`, `ellipse` | `ellipse` |
| `defs` directly under the root | its children become masters |
| `defs` elsewhere; `symbol`, `marker`, `pattern`, `linearGradient`, `radialGradient`, `clipPath`, `mask`, `filter`, `style`, `script`, `title`, `desc`, `metadata`, `view` | nothing by itself |
| `image`, `foreignObject`, any unknown name | nothing, with all they hold |

Names of elements are taken letter for letter. Groups stay as they are: an empty group stays, a group with one child stays, and nothing is folded except opened uses and the case *Too deep*.

### Layers

The children of the root are taken in order. Whatever has become a group (`g`, `a`, `switch`, nested `svg`, an opened `use` that is still a group, a shape split by `paint-order`) is a **layer** of its own. Every other element goes into a layer without a name; neighbours share one, until the next group. An element that gives nothing, such as `title` or `defs`, does not end that layer.

*Example.* `<rect/><defs/><circle/><g/><line/>` gives three layers: one with the rect and the ellipse, an empty one, one with the line.

Below the top, a `g` with `inkscape:groupmode="layer"` is a layer at any depth. A layer's colour is `jas:layer-color`, and `jas:layer-print="false"` keeps it off paper.

### Masters

Each direct child of a `defs` under the root that is itself readable and has an `id` becomes a master in `symbols`. A child without an id is dropped. In a file that has a `use` or a `textPath` anywhere (one whose conditions fail does not count), a child that must be opened wherever it is used (see *A use that stays live*) is no master either, even if nothing uses it. In a file without any, all readable children with ids are masters. A `symbol` is never one. The document keeps masters in the order of the file; as JSON they are listed by id (DATA.md).

### Name, id, lock

- `name` is `inkscape:label`, else the text of the first `title` directly inside the element, with its white space as it stands. A title that is empty or holds only white space gives null; white space written as a character reference or in CDATA is kept and becomes the name. An `inkscape:label` that is empty gives null too, and the title is then not asked.
- `id` is the `id` attribute; an empty one is none. In step 12 the first element with an id keeps it, the layers before the masters (DOCUMENT.md, *Ids*). `xml:id` is no id. A reference in the file, `use`, `url(#…)`, always means the first element with that id **in the file**, for gradients the last.
- Lock and jas's own fields: SVG_WRITING.md.

### Hidden things

- `display: none` keeps the element and gives it `visibility` `invisible`. On a group only the group gets it; its children stay `preview`.
- `visibility: hidden` or `collapse` is inherited. It makes every **leaf** below `invisible` that does not say `visible` itself. Groups stay `preview`.

### Opacity and blending

`opacity` is a number, a percentage or a `calc()`, held to 0–1, and 1 when unreadable. It is not inherited and stays on the element that says it.

`mix-blend-mode` becomes `mode`, with `_` for `-`: `color-dodge` gives `color_dodge`. `plus-lighter` is not taken. `isolation: isolate` on a container gives `isolated_blending` true; on a leaf it does nothing. A container whose `clip-path` or `mask` names an id that does not exist gets `isolated_blending` true as well, and no mask.

### Too deep

A document holds at most 64 containers inside one another below the root. In a deeper branch containers are **opened**, that is, replaced by their children, until it fits:

1. from the innermost outwards, those that say nothing but `transform` (`g`, `switch`) or a link (`a`);
2. then, again from the innermost outwards, any others that have no clip path, mask, filter, isolation or class and are no clipping `svg`;
3. then every container that still lies deeper than 64, from the outermost.

What an opened container said goes to its children: its transform, for a nested `svg` with the matrix of its viewport, is applied after theirs, its opacity is multiplied into theirs, inherited attributes go to those that do not say their own, `display: none` goes to all. Its clip path goes along only when it has a single child without a transform and without a clip path of its own. Lost are every other clip path, the mask that an `svg` gets from its viewport, mask, filter, blend mode, isolation, name and class. Its id is lost too, but a `use` of it still finds the content.

*Example.* 70 nested `g` with `opacity="0.9"` around a rect give 64 containers and a rect with opacity 0.531441 (0.9⁶).

## use

`x` and `y` of a `use` are a translation that is applied before its `transform`: the whole is transform · translate(x, y).

### A use that stays live

A `use` becomes a live element of kind `reference` with `target`, its own `transform`, id, opacity, mode and mask, when all of these hold:

1. **The document holds the target:** it is drawn somewhere below a layer, or it is a master. Something that becomes a top layer is not held (except a `g` with `inkscape:groupmode="layer"`), nor is anything inside a `symbol`, `clipPath`, nested `defs` or unknown element.
2. **The target says its own paint.** Every shape in it has a `fill` and a `stroke` (a line only `stroke`, a text also font family and size), valid and not `currentColor`; `inherit` counts as not said. What a container inside the target says, or the target itself, counts for the shapes below it. None says `visibility`, uses a CSS variable, or says `inherit` for `transform` and its kin. A `use` inside the target must itself stay live.
3. **Nothing would look different here.** What the target takes from above it has the same value where the `use` stands as where the target stands. The table below says what that is. What the `use` itself says belongs to where it stands: `<use href="#r" stroke-width="2"/>` in a group without a stroke width stays live if `r` stands in a group with `stroke-width="2"`.
4. The depth of groups along the way stays within 64, and at most 32 references follow one another. A further `use` in such a chain is opened by one step, so it gets the target of the one before it.
5. The `use` is not inside a `clipPath`, and is not one that gives a new size to an `svg`.

| the target takes from above, unless it says it | when it holds |
|---|---|
| fill opacity | a shape or text whose `fill` is not `none` |
| fill rule | a path, polyline or polygon whose `fill` is not `none` |
| stroke opacity, width, caps, joins, mitre limit, dashes and their offset | a shape or text whose `stroke` is not `none` |
| `paint-order` | one with both, and not a line |
| the text properties | a text |
| the viewport | a percentage, an `svg` without `width` or `height`, or a `transform-origin` that is `initial` or `unset` |
| the font size | a length in `em`, `ex` or the like |

The `use`'s own `fill` and `stroke` then do nothing, as the target says its own.

**An original that is hidden from above.** If the `visibility` of something around the target hides it, a `use` that is not hidden is opened, and its copy is seen. A `use` that is hidden, by itself or from above, stays live if it would otherwise and is `invisible`, whether its target is seen or not.

**A use that finds nothing.** An address counts when it is `#` and an id. Tabs and line ends anywhere in it and white space around it are dropped, and `%72` and its like are decoded: `#%72` finds the id `r`. This holds for every address in the file, also in `url(…)`. Apart from that the id is taken letter for letter.

| the address | becomes |
|---|---|
| an id that does not exist, also that of the root or of a `defs` under the root | a live reference with that `target`, which draws nothing |
| missing, empty, without `#`, in another file | a live reference with an empty `target` |
| an element that is set aside (*Conditions*); a `text` with nothing at all in it but comments (one with a blank, a `title` or an empty `tspan` stays, as an empty text); an empty container that would have to be opened, because no layer or master holds it or because it says `visibility`; an `image`, `marker`, `symbol` or anything of an unknown name without children | nothing at all |
| something that is no drawn element but holds elements, such as a `mask`, a gradient, an unknown name, or a `defs` inside a `g` | an empty group |
| something with `display: none` | what the other rules say, with `visibility` `invisible` |

### A use that is opened

Any other `use` is replaced by a group with the attributes of the `use` (without `href`, `width`, `height`) that holds a copy of the target without its ids, whatever container the target stands in. The copy inherits from the place of the `use`. **A `use` that leads back to itself,** straight, through others, or by naming something that it stands in, has no end. A `use` that comes up again inside its own copy gives nothing there. So two that name each other both vanish, and so does one that names itself; but a `use` of the group in which it stands gives a copy of what else is in that group. The notice on opening names such copies (LEFT_OUT.md). Uses inside uses are followed 100 deep, and opening stops after 100 000 elements; past either, nothing is drawn.

**Folding.** The group of an opened `use` with a single child does not stay: the child takes its place. A `title` counts as a child here; anything else that gives nothing does not. If the child that took the place is a `g` with a single child, that one takes its place in turn, and so on inwards, whether a `use` had to do with it or not. An `a`, a `switch` and an `svg` can take the place of the `use`, but they keep their own child.

*Example.* A `use` of `<g id="k"><g><rect/></g></g>` gives a bare rect; a `use` of `<g id="k"><title>Lamp</title><rect/></g>` a group `Lamp` with a rect; a `use` of `<a id="k"><rect/></a>` a group with a rect.

At each such step the child keeps what it says itself; an inherited attribute that is `inherit` or invalid counts as not said. From what it replaces it gets the transform (the outer · the child's), the id, and every other attribute that it does not say, also `inkscape:label`, the lock, and geometry such as `rx`. Not handed on are a `title`, `overflow`, `preserveAspectRatio`, and `dx`, `dy`, `rotate`, `textLength`.

This goes from the outside inwards. A child that is itself a `use` takes the place first, as it stands, under the same conditions (it is no leaf), and is opened there. So its `x`, `y` and transform go to the outer group, even if what it points at then cannot fold any more.

The outer one stays, and nothing further in folds, when

- both say `opacity`, a blend mode, `isolation`, `display`, a clip path or a mask. It is enough that the attribute is there: `opacity="1"` counts. As a target with `display: none` hides the `use`, such a pair always stays;
- the outer has a clip path or mask and the child has a transform, or is itself an `svg` or a `use` with `x` or `y`;
- the outer has opacity, isolation, a clip path or a mask, and the child blends; or the outer has `isolation` and the child is a leaf;
- the child has any transform property in a style, or a `transform-origin`; or the outer has one that needs its box, by `transform-box`.

*Examples*, with the master `<rect id="r" width="4" height="4"/>` in `defs`:

| file | result |
|---|---|
| `<use href="#r" x="4" fill="lime"/>` | a lime rect with the transform {1,0,0,1,3,0}; no master `r` |
| the same, if `r` says `fill="red" stroke="none"` | a reference to `r` with that transform; `r` is a master |
| the same, if `r` also has `opacity=".5"` and the `use` too | still a reference, with opacity 0.5 |

## Nested svg and symbols

### Nested svg

`x`, `y` (0), `width`, `height` (100%) are lengths in the outer viewport; a negative or unreadable `width` or `height` counts as not said. The group's transform is the element's own `transform`, followed inside by the matrix of the viewport:

- Without a viewBox: translate(x, y).
- With one: sx = width ÷ viewBox width, sy = height ÷ viewBox height. Unless `preserveAspectRatio` says `none`, both become the smaller of the two (`meet`) or the larger (`slice`). Then the matrix is {sx, 0, 0, sy, tx, ty} with tx = x − vbx·sx + (width − vbw·sx)·s, where s is 0 for `xMin`, 0.5 for `xMid`, 1 for `xMax`; and ty likewise. A value that is not exactly right means `xMidYMid meet`.

tx and ty are then multiplied by the user unit. A matrix that does nothing gives no transform.

**Clipping.** The group gets a mask (settings as for a clip path) with a white rect: the viewport as seen from inside, x = (x − tx)/sx, width = width/sx and so on. There is none when `overflow` is `visible`, `auto`, `initial` or `unset` (of two words the first counts); any other word clips. `inherit` takes the word of the parent, and without one there is no mask. A viewport of width or height 0 gives a mask with an empty group, so nothing is seen. If something inside blends with what is behind, everything inside lies within the viewport, and there is no text and no reference inside, the mask is left away so that the blending works. An own `clip-path` of the `svg` becomes the mask of the mask's rect, with its numbers as they are, though they now lie inside the viewport's matrix.

*Example.* `<svg x="10" y="20" width="50" height="40" viewBox="0 0 100 100">` in a drawing of 0.75 pt units has the transform {0.4, 0, 0, 0.4, 11.25, 15} and the mask rect −9.375, 0, 93.75, 75.

**What reaches out.** Whether something lies within the viewport is measured generously, here and for a symbol: each child counts with its painted box (hidden and unpainted ones too), widened once more on every side by half of the largest stroke width in it, times the mitre limit if that stroke has mitred joins; both after its transform. So a rect with a stroke of 1 and the mitre limit 4 needs 0.5 + 2 = 2.5 units of room.

When a `use` points at an `svg`, `width` and `height` of the `use` replace those of the `svg`, and it is opened.

### Symbols

A `use` of a `symbol` is always opened. It then has one of three forms:

1. **A viewport like a nested svg**, with transform and mask, when the symbol has a viewBox, `x` or `y`; or when the `use` or the symbol has a size, and the symbol clips or something in it uses percentages or is an `svg` without `width` or `height`. The size is that of the `use`, else the symbol's own, else 100%.
2. **Clipped only.** Without size and viewBox it gets a mask with the rect 0, 0, 100%, 100%, but only when something in it reaches out of that rect (*What reaches out*).
3. **A plain group** otherwise, which folds if it has one child.

A symbol clips unless its `overflow` is one of the four words above. Its own `transform` counts, inside that of the `use`; `refX` and `refY` do nothing.

## Shapes

Every missing or unreadable length is 0. Every shape is kept, however small, also with a width of 0.

| file | document |
|---|---|
| `rect` | `x`, `y`, `width`, `height`, `rx`, `ry` |
| `circle` | centre, `rx` = `ry` = r. `rx` or `ry` in the file do nothing. |
| `ellipse` | centre, `rx`, `ry` |
| `line` | its ends; no fill |
| `polyline`, `polygon` | the points |

- **Radii.** If only one of `rx`, `ry` is given, or the other is `auto`, negative or unreadable, both take the given one. An explicit 0 is a value: `rx="5" ry="0"` gives 3.75 and 0. So are the words `inherit`, `initial`, `unset` and `revert` in the attribute, which count as 0 there: `rx="inherit" ry="4"` gives 0 and 3. (In a style they mean something else, CSS.md.) Two negative radii give 0. They are not held to half the side.
- **Negative sizes.** A plain negative `width`, `height` or `r` is kept as it is: `width="-4"` gives −3.
- **`points`** is a list of numbers with white space and at most one comma between them, and at most one comma at the end. Any fault (a unit, `5.`, two commas, a comma at the start) empties the whole list. A last number without a partner is dropped.
- **`fill-rule: evenodd`** turns a polygon or polyline into a `path` of the same points, `M`, `L` … and for the polygon a `Z`, since only paths have a fill rule. It counts also when it is inherited, and also when there are no points.
- `x`, `y`, `width`, `height`, `cx`, `cy`, `r`, `rx`, `ry` and `d` can also come from a style (CSS.md). `d: none` gives an empty path.

## Path data

A path holds only absolute `M`, `L`, `C`, `Q` and `Z`:

| in the file | becomes |
|---|---|
| lower case | the absolute place. After a `Z`, relative places start from the beginning of the closed subpath. |
| `H`, `V` | `L` |
| `S` | `C`; its first control point is the last one of the `C` or `S` before it, mirrored in the current point; after anything else the current point |
| `T` | `Q`; likewise after `Q` or `T` |
| `A` | one to four `C`, or an `L` |
| numbers after a finished command | the same command again; after `M` it is `L`, after `m` it is `l` |

**Grammar.** Between numbers white space (space, tab, line feed, form feed, carriage return) and at most one comma may stand, but no comma directly after a letter. A number may begin where it can only begin: `3-4.5.25` is 3, −4.5, 0.25. A comma after the last number of a command is allowed before the next letter and at the very end, but not after `Z`. The flags of an arc are single characters `0` or `1`, which need nothing behind them: `A5 8 30 0110 10` has the flags 0 and 1 and the end 10, 10. A point needs a digit behind it: `L2 3.` loses the whole segment. But in `L2 3.5.` the second point would begin a new number, so that is where the fault lies, and the segment stays.

**Faults.** The path keeps every whole segment before the first fault, and nothing after it. If it does not begin with `M` or `m`, it is empty. After a `Z` a number is a fault. A number too large for single precision (beyond about 3.4·10³⁸) is a fault. An `e` without digits behind it is one too: `L2 2e L3 3` loses the `L2 2`, but as the very last character it does no harm. An empty path is still an element.

*Examples.* `M2 2L8 3z7 7L4 4` is M, L, Z. `M1 1 2` is one M. `m1 1 2 2z l1 0` is M 0.75,0.75, L 2.25,2.25, Z, L 1.5,0.75.

### Arcs

An arc goes from p₀ to p with the radii rx, ry (their absolute values), the turn φ and the flags *large* and *sweep*. If p = p₀ or a radius is 0, it becomes `L`. Otherwise work in the circle's own space: M(v) turns v by φ after stretching it by (rx, ry), and M⁻¹ goes back.

1. u = M⁻¹((p − p₀)/2), and ρ = |u|. If ρ < 10⁻⁷ and *large* is not set, it is an `L`.
2. If ρ > 1 − 10⁻¹², the radii are too small or just fit: the centre c = 0 and the angle θ = π, on a circle of radius ρ. Otherwise θ = 2·asin ρ, or 2π minus that with *large*, and c = ±(√(1 − ρ²)/ρ)·(−u_y, u_x), with the minus sign when *large* and *sweep* are equal.
3. θ is positive with *sweep* and negative without.
4. n = max(1, ⌈|θ|/(π/2) − 10⁻⁶⌉) pieces, δ = θ/n, and h = 4/3 · tan(δ/4).
5. Piece i runs from s_i to s_{i+1}, where s_i is −u − c turned by i·δ. With s⊥ = (−s_y, s_x), its control points are s_i + h·s_i⊥ and s_{i+1} − h·s_{i+1}⊥.
6. Every point q goes back as (p₀ + p)/2 + M(q + c). The last end is exactly p.

*Example.* `M10 10A5 5 0 0 1 20 10` gives two curves, meeting at 11.25, 3.75; the first control points are 7.5, 5.428932 and 9.178932, 3.75.

## Transforms

### The transform attribute

A list of `matrix` (6 numbers), `translate` (1 or 2), `scale` (1 or 2), `rotate` (1 or 3), `skewX`, `skewY` (1), names letter for letter, with white space or at most one comma between them. White space may stand before the `(`, no comma before the first or after the last function or number. Numbers have no units and are no percentages; angles are degrees and turn clockwise when positive. The function written last is applied first. A missing second number of `translate` is 0, of `scale` the first one.

Any fault, a function that is not in this list (`translateX`), an empty list and `none` give no transform. An identity that is written stays an identity. In the result e and f are multiplied by the user unit; a, b, c, d are not.

*Example.* `rotate(30 10 20)` is {0.866025, 0.5, −0.5, 0.866025, 8.504809, −1.740381}.

### The CSS properties

A valid `transform` in a style wins over the attribute, also `none`; an invalid one leaves the attribute. Beside it stand `translate`, `rotate` and `scale`. The whole is, from the outside inwards,

move to the origin · `translate` · `rotate` · `scale` · `transform` · move back from the origin.

- Lengths need a unit unless they are 0, angles need one too (in the property `rotate` even a 0). Percentages of a translation refer to the reference box.
- Names may be in any case; brackets open at the end are closed. No white space may stand before a `(`. Inside a function the arguments need commas, `scale(2 3)` is invalid; between functions a comma is a fault.
- Beside the functions of the attribute there are `translateX`, `translateY`, `scaleX`, `scaleY` and `skew` (one or two angles). `scale` takes percentages, 50% being 0.5. The numbers of `matrix` are bare.
- The properties: `translate` is one to three lengths; `scale` one to three numbers or percentages; `rotate` an angle, or an angle before or behind an axis, which is `x`, `y`, `z` or three numbers. White space stands between them.
- The functions of three dimensions (`translate3d`, `scale3d`, `rotate3d`, `rotateX`, `rotateY`, `rotateZ`, `matrix3d`, `translateZ`, `scaleZ`) are understood: the whole list is multiplied in three dimensions, and of the result only what it does to x and y counts: `rotateX(60deg)` is {1, 0, 0, 0.5, 0, 0}. `perspective()` makes the value invalid.

**The reference box** is chosen by `transform-box`:

| value | box |
|---|---|
| `view-box` (plain) | 0, 0 and the size of the viewport |
| `fill-box`, `content-box` | the geometric box |
| `stroke-box`, `border-box` | the box of the drawn stroke |

**The origin** is `transform-origin`: one or two lengths, percentages or words, from the box's corner, without a comma; a missing second one is the middle. Two words may come in either order; `top bottom` is invalid. A third value, a length, is allowed and does nothing. Without one it is the box's top left corner, that is 0 0 in the plain case. The words `initial` and `unset` mean the centre. `transform-origin` counts as an attribute too, there also with bare numbers, and it moves the `transform` attribute as well. An origin without any transform does nothing. `inherit`, on this or any of these properties, takes the parent's value as if it were said here, so the move happens twice.

**How the boxes are found.** The geometric box is that of DOCUMENT.md, except that a text has none, and a container skips children with `display: none`, leaves that `visibility` hides, empty ones, and rects and ellipses without an area, and in a path without curves an `M` with nothing behind it does not count, unless there is nothing else: then the last one is the box. Where there is no box, it is the point 0, 0. For a `use` with `x` and `y` the transform is applied before that move.

The stroke box is the true outline of the drawn stroke, dashes not counted:

- rect and ellipse with an area: the geometric box and half the stroke width on each side;
- every other shape: the box around both sides of every segment, at half the width from it (a curve at its ends, its extremes and at 31 even steps of its parameter); the caps, where `butt` adds nothing, `square` and `round` half a width beyond the end; and the joins: the tip of a mitre while 1/sin(half the angle) is within the mitre limit, the arc of a round join, nothing for a bevel;
- without a stroke, the geometric box.

*Example.* On a rect 10, 10, 10 by 20 beside a circle at 40, 10 with r 5, in one `g`: `transform:rotate(90deg); transform-box:fill-box; transform-origin:center` gives the group {0, 1, −1, 0, 33.75, −7.5}. The triangle 10,10 30,10 20,40 with a mitred stroke 4 wide, turned by 90° about 100% 100% of its `stroke-box`, gets {0, 1, −1, 0, 59.324555, 10.162278}.

## Paint

### What is inherited

| attribute | without any | valid values |
|---|---|---|
| `fill` | black | paint |
| `fill-opacity`, `stroke-opacity` | 1 | number or %, held to 0–1 |
| `fill-rule`, `clip-rule` | `nonzero` | or `evenodd` |
| `stroke` | none | paint |
| `stroke-width` | 1 | a length or %, not negative; 0 is kept |
| `stroke-linecap` | `butt` | `round`, `square` |
| `stroke-linejoin` | `miter` | `round`, `bevel` |
| `stroke-miterlimit` | 4; 10 in an older jas file | a number, not negative; a `calc()` below 1 gives 1 |
| `stroke-dasharray` | none | see below |
| `stroke-dashoffset` | 0 | a length or %, may be negative |
| `paint-order` | `normal` | see below |

Words may be in any case. An invalid value, `inherit`, `unset` and `revert` take the parent's value, `initial` the one of the table. Percentages are worked out on the shape that wears them, `em` lengths on the element that says them.

**Paint** is `none`, a colour (CSS.md), `currentColor`, or an address with an optional second paint, `url(#id) red`. The id may be quoted, and `%20` and its like are decoded. `transparent` is no paint: the field is null. `currentColor` is inherited as a word, so it takes the `color` of the shape it reaches; `color` is inherited, black without any. `context-fill` and `context-stroke` are not understood and count as invalid.

**Opacity.** A colour's alpha is multiplied into the opacity of its fill or stroke: `rgba(255,0,0,.5)` with `fill-opacity=".5"` is opaque red with opacity 0.25.

### Paint by address

| the address leads to | fill | stroke |
|---|---|---|
| a gradient | *Gradients* | *Gradients* |
| a pattern, with a second paint | the second paint | the second paint |
| a pattern alone, or with `none` | null | **black**, so that the line is not lost |
| nothing, something else, another file | the second paint, or null | the second paint, or null |

Patterns, markers and filters are never drawn. Markers do not become arrowheads.

### Dashes

`stroke-dasharray` is a list of lengths or percentages with white space or single commas. A negative number, a comma at either end or any other fault makes it invalid. `dash_pattern` keeps the list as written, not doubled when its count is odd. It has room for six numbers. A longer list, doubled first if its count is odd, is replaced by the shortest repeating part of at most six; if there is none, by its first six numbers.

**`pathLength`** scales dashes and offset by the real length ÷ `pathLength`. A `pathLength` that is 0, empty or no bare number (`x`, `10px`, `calc(10)`) makes the line solid, and the offset stays as written. A negative one does nothing. The real length of a curve is measured in 32 equal steps of its parameter, each as the speed in the middle of the step times the step; a quarter of an ellipse likewise in 64. Straight parts are measured exactly.

*Example.* `<ellipse rx="10" ry="5" pathLength="1" stroke-dasharray=".5"/>` has the dash 18.16584.

### paint-order

If a shape has a fill and a stroke with a width above 0, is no line, and `paint-order` puts the stroke before the fill (`stroke`, `markers stroke`, `stroke markers fill`), it becomes a group of two copies: the undermost with the stroke only, the topmost with the fill only. The group takes the id, name, transform, opacity, mode, visibility, lock, clip path and mask. At the top level it is a layer. An address as `fill` counts as a fill even if nothing comes of it. Markers in the order do nothing. Texts: SVG_TEXT.md.

## Gradients

### What a gradient says

Its own attributes come first. Each that is missing (`x1`, `y1`, `x2`, `y2`, `cx`, `cy`, `r`, `fx`, `fy`, `gradientUnits`, `gradientTransform`, `spreadMethod`) comes from the nearest gradient along its chain of `href` that has it, of either kind. An attribute that is there but unreadable ends the search and gives the plain value. The stops come from the nearest gradient that has any directly in it. A chain that comes back to itself ends there. If two gradients have one id, the last counts.

Plain values: x1 0%, y1 0%, x2 100%, y2 0%; cx, cy, r 50%; fx, fy = cx, cy. `gradientUnits` is `objectBoundingBox` unless it is `userSpaceOnUse`, and `spreadMethod` is `pad` unless it is `repeat` or `reflect`, each letter for letter; a faulty `gradientTransform` counts as none. With `userSpaceOnUse`, percentages take the viewport where the gradient stands (*Percentages*), and `em` its own font size. On the box, 50% and 0.5 are the same, and a unit counts literally: `.5px` is 0.5. `fr` is not read.

**Stops.** `offset` is a number or %, held to 0–1, 0 if unreadable, and never less than the one before. `stop-color` is black if missing or invalid; `currentColor` takes the stop's `color`, which is inherited; `inherit` takes what the gradient element says. In a gradient of two or more stops red, green and blue are rounded to 1/255; a solid colour that comes of a gradient is not. Its `opacity` is `stop-opacity` · alpha · 100. `location` is offset · 100 and every `midpoint_to_next` is 50.

### When it is no gradient

In this order:

1. `objectBoundingBox` on a shape whose geometric box has width or height 0, or a `gradientTransform` with |determinant| ≤ 10⁻¹²: the second paint, or null.
2. No stops: null, even if there is a second paint.
3. One stop: its colour, solid.
4. The two ends of a linear gradient are the same point, or r ≤ 0: solid. With `pad` the last stop; with `repeat` and `reflect` the average of the ramp from 0 to 1 (each stretch counts the mean of its ends times its length; before the first and after the last stop their colours go on), in colour and opacity.

A solid paint's opacity is `fill-opacity` (or `stroke-opacity`) · the stop's.

### How it stands in the document

The gradient goes into `fill_gradient` or `stroke_gradient`, `method` `classic`. Beside it:

- `fill` is the second paint if there is one; without one it is null when `fill-opacity` is 1, else the first stop's colour with that opacity.
- `stroke` has all its settings, with the second paint as its colour, or black.

In a text the first stop's colour is used (SVG_TEXT.md). A gradient in jas has no coordinates of its own; it lies on a box of its element. Reading therefore needs two boxes, which differ for some elements:

- **the unit box** (for `objectBoundingBox`): always the geometric box;
- **the lying box** B: the geometric box for rect, ellipse, polygon and polyline, but the painted box, with half the stroke width on each side, for path and line.

Let the matrix A be `gradientTransform` for `userSpaceOnUse` (its e, f and all coordinates in points), or {w, 0, 0, h, x, y}·`gradientTransform` for the unit box x, y, w, h.

### Linear gradients

1. The lines of equal colour have the direction t = A's linear part applied to (−v_y, v_x), where v = P₂ − P₁. The direction of the ramp is u = (t_y, −t_x)/|t|, multiplied by the sign of A's determinant.
2. `angle` = atan2(−u_y, u_x) in degrees: 0 runs to the right, 90 upwards.
3. The line on which the locations lie goes through the centre c of B along u and is as long as B's diagonal D, for every angle.
4. An offset o lies at s = A(P₁)·u + o·(A(P₂)·u − A(P₁)·u), and has the `location` 50 + 100·(s − c·u)/D, rounded to 10⁻⁹.
5. **pad:** a stop at 0 and a stop at 100 are added, with the colour that the ramp has there (rounded likewise; of stops at one place the later counts), and all stops at or outside 0 and 100 are dropped.
6. **repeat, reflect:** the stops first get one at offset 0 and one at offset 1 with the colours of their neighbours. If the length from 0 to 1 lies within 0–100, it stays as it is. Else it is moved by n whole lengths so that its start is at or above 0 and less than one length from it; for `reflect` and an odd n the stops are turned round. If it now ends at or below 100, that is the answer, and `spread_method` is kept. If not, the stretch before it and this one are written out as one `pad` gradient, cut as in 5; for `reflect` the stop where the two meet is written once.

*Examples*, red at 0, blue at 1, on `<rect x="20" y="20" width="40" height="20"/>`:

| gradient | `angle` | stops |
|---|---|---|
| no attributes | 0 | red 0, red 5.278640, blue 94.721360, blue 100 |
| `x2="1" y2="1"` | −63.434949 | red 0, red 10, blue 90, blue 100 |
| `x1=".25" x2=".5" spreadMethod="repeat"` | 0 | red 27.639320, blue 50; `repeat` |
| `userSpaceOnUse`, x1 0, x2 100 | 0 | rgb(210,0,45) 0, rgb(96,0,159) 100 |
| `userSpaceOnUse`, x1 100, x2 110, `repeat` | 0 | red 5.278640, blue 27.639320; `repeat` |

### Radial gradients

Let m be the linear part of A, r the radius, and p = m₁₁² + m₁₂², q = m₂₁² + m₂₂², g = m₁₁m₂₁ + m₁₂m₂₂ (the first row is what gives x). The oval has the half axes r·√((p + q)/2 ± √(((p − q)/2)² + g²)), first the longer.

- `radius` = 100 · longer ÷ (max(B's width, B's height)/2); on a box of size 0 it is 100.
- `aspect_ratio` = 100 · shorter ÷ longer, at least 0.01. If it is within 10⁻⁶ of 100, it is 100 and `angle` is 0.
- `angle` = −½·atan2(2g, p − q) in degrees.
- `center_x`, `center_y`: where A puts (cx, cy), as parts of B; 0.5 on a side of length 0. `focus_x`, `focus_y` likewise from (fx, fy), only when it is not the centre.
- `location` = offset · 100. `spread_method` is kept. With `repeat` and `reflect` a last stop below 100 is repeated at 100.

*Examples.* No attributes, on the rect above: `radius` 100, `aspect_ratio` 50, `angle` 0. On a rect 10 by 40: 100, 25, 90. `userSpaceOnUse`, cx 0, cy 0, r 10, `gradientTransform="translate(40 30) rotate(30) scale(2 1)"`, on the rect above: 100, 50, −30.

## Clip paths and masks

Both become the element's `mask`. The settings are `clip` true, `invert` false, `disabled` false, `linked` true. The subtree lies in the same space as the element's own points. A `clip-path` or `mask` whose id does not exist, or names something of another kind, gives no mask. If two have one id, the first counts.

### clip-path

The value is a single `url(#id)`. Basic shapes such as `circle(…)`, and an address with a box behind it (`url(#c) fill-box`), are not read: the element stays unclipped (LEFT_OUT.md).

**The subtree** has a white, opaque copy, without stroke, id and own opacity, of each shape, text and `use` that stands **directly** in the `clipPath`. The copy keeps its name, transform and own clip path; its blend mode is normal. A `g`, `a`, `switch`, `svg` or image in it is ignored, and so is what is hidden (`display: none` on the `clipPath` itself does nothing). A `use` is always opened, and ignored unless it points at a shape or a text. The fill rule is `clip-rule`, which is inherited from where the `clipPath` stands, not from the clipped element; `fill-rule` does nothing. A polyline or polygon under `clip-rule: evenodd` becomes a path that ends with `Z`. A line stays a line without a stroke.

- One child, and no transform on the `clipPath`: that child is the subtree.
- Otherwise a group with the children, and with the `clipPath`'s `transform`. Without children the group is empty but keeps that transform, and nothing of the element is seen.
- `clipPathUnits="objectBoundingBox"`: always a group, with the transform T · {w, 0, 0, h, x, y} (T the `clipPath`'s own transform, x, y, w, h the unit box). The numbers inside are **not** multiplied by the user unit. A percentage inside is still one of the viewport: in one 100 wide, `width="50%"` is 50, not 0.5. A box without width or height gives an empty group without a transform.

A `clip-path` on a child becomes that child's own mask; one on the `clipPath` itself becomes a mask on the subtree, in a group around it if the subtree has a mask or transform already. One that leads back to itself is ignored. `mask` in a clip path is ignored.

*Example.* A rect 10, 10, 40 by 20 clipped by a circle at .5, .5 with r .5 in `objectBoundingBox`: the subtree is a group {30, 0, 0, 15, 7.5, 7.5} with an ellipse at 0.5, 0.5 and radii 0.5.

### mask

The value is that of the CSS shorthand; in a list only the first entry counts (`none, url(#m)` gives no mask), and `mask-image` alone is not read. The subtree is what stands in the `mask`, with its own paint, opacities and ids: a single child as itself, otherwise a group. Direct children that are hidden, by `display` or `visibility`, are left out. Paint that the `mask` element says is inherited; its `transform`, `opacity`, `clip-path` and `mask` do nothing. A mask that leads back to itself is ignored. The white parts show, as everywhere in jas.

- `maskContentUnits="objectBoundingBox"`: a group with {w, 0, 0, h, x, y}, as for clip paths.
- `mask-type: alpha` on the `mask`, or `alpha` in the element's value: every paint in the subtree becomes white and keeps its opacities, and blend modes become normal; what a reference in it shows keeps its colours. `luminance` in the element's value wins over the `mask-type`.
- **The region** is x −10%, y −10%, `width` 120%, `height` 120% of the unit box, or lengths with `maskUnits="userSpaceOnUse"`. If the painted box of the subtree reaches out of it by more than 0.001 pt, the subtree gets a mask of its own: a white rect of the region. A subtree that has a transform or a mask is first put into a group. An empty subtree and a reference count as the point 0, 0, so a mask that holds only a reference has the region's mask whenever that point is outside. A negative width or height of the region is 0; an unreadable one counts as not said. An element without a unit box gets, with `maskContentUnits="objectBoundingBox"`, an empty group and no region.

*Example.* `<rect x="10" y="10" width="40" height="20" mask="url(#m)"/>` with a white rect of 100 by 100 in `m`: the subtree is the rect 0, 0, 75 by 75, and its own mask the rect 4.5, 6, 36 by 18.

### Both, and the unit box of groups

An element with both becomes a group (at the top level a layer, if the element is a container) that has the mask, transform, opacity, mode and visibility. Inside is the element with its id, name and the clip path.

The unit box of a container is the smallest box around its children's boxes, each through its own transform. Children with `display: none`, empty ones, and rects or ellipses without width or height do not count; those that are only `visibility: hidden` do. A reference counts with the box of its target.
