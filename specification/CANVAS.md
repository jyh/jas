# The canvas: how a document becomes a picture

This page says which colour every place of the canvas gets: what is painted in which order, how paints, opacities, blend modes, masks and gradients are worked out, how text and strokes are laid down, and which marks stand over the drawing. It leans on DOCUMENT.md for the fields, the boxes and the transforms, on LIVE.md for what a live element shows, on STROKES.md for the geometry of dashes, arrowheads, width profiles and brushes, and on TEXT_LAYOUT.md for where letters stand. The marks of the tools are in TOOLS.md, the caret in TYPING.md.

jas paints with the browser's own 2D canvas. Edges, letters and blend modes are the browser's. Where this page names no number, the canvas's standard rule holds.

## The surface and the view

The canvas fills its pane. **Its bitmap has one pixel for one CSS pixel**, also on a screen of high density, where the browser enlarges the finished picture. Nothing is multiplied by the density.

**The view** is a zoom z and an offset ox, oy in pixels. A point x, y of the document lies at x·z + ox, y·z + oy. One point at zoom 1 is one pixel; a file's pixel is 0.75 pt, so a file is seen in its own size at zoom 4/3. Everything of the document is drawn under this transform: strokes, dashes and letters grow with the zoom. How the view changes is in EFFECTS.md, *Changing the view*, and in TOOLS.md.

**The first view.** When a tab opens, the zoom is 1 and the first artboard lies in the middle of the canvas. If it is wider or higher than the canvas, it is fitted with 20 pixels of room (the preference `fit_padding_px`).

## What is painted, from the bottom up

| | layer | how |
|---|---|---|
| 1 | **the surround** | the whole canvas in the theme's `pane_bg`: `#3c3c3c` in Dark Gray, `#565656` in Medium Gray, `#f0f0f0` in Light Gray |
| 2 | **the artboards' fills** | each artboard's rectangle in the order of the list, a later one over an earlier one. `transparent` is painted **white**, `#ffffff` |
| 3 | **the drawing** | the top layers from the undermost up, each with its children, index 0 first |
| 4 | the artboards' borders | 1 pt, `rgb(48,48,48)`, on the edge, half inside, over the drawing |
| 5 | the bleed | for every artboard, when any of the four bleeds is not 0: the rectangle enlarged by the bleed of each side, 1 pt, `rgb(229,0,0)`, dashed 4 4 |
| 6 | artboards selected in the panel | a rectangle 1.5 pt outside the artboard on all sides, 2 pt, `rgba(0,120,215,0.95)` |
| 7 | labels | the number, two blanks and the name, 11 pt sans-serif, `rgb(200,200,200)`; the left edge at the artboard's x, the bottom at its y − 3 |
| 8 | the artboard's own marks | below |
| 9 | the selection's marks | see *The marks of the selection* |
| 10 | the overlay of the tool in use | in pixels, see TOOLS.md |

Layers 2 to 8 are drawn in points under the view, so borders, labels and the bleed's dashes too grow with the zoom. Only 9 and 10 keep their size on the screen.

**The artboard's marks** are 1 pt lines in `rgb(150,150,150)`. `show_center_mark`: a cross in the middle with arms of 5 pt. `show_cross_hairs`: a line from side to side and one from top to bottom through the middle. `show_video_safe_areas`: two rectangles about the middle, 0.9 and 0.8 of the width and height.

An artboard's `fill` is handed to the canvas as a CSS colour. A text that is none, `"xx"` for example, changes nothing, and the artboard is filled with the colour used last: that of the artboard before it, or the surround's.

**An artboard does not clip.** Elements beside it are painted on the surround in full. Surround and fills are opaque ground for everything that blends.

**Stored, but without any effect on the canvas:** `fade_region_outside_artboard` (nothing is dimmed outside), `grid_size` and `grid_color` (there is no grid), `paper_color` and `simulate_colored_paper`, `show_images_outline`, `highlight_substituted_glyphs`, `discard_white_overprint`, `video_ruler_pixel_aspect_ratio`, the printer's marks, and a layer's `color`.

## One element

1. Its effective visibility is the lowest of its own and all above it. `invisible` paints nothing, and nothing below it in the tree either.
2. Its `transform` is applied inside those of its containers.
3. If it is composed apart (next section), it goes to an empty transparent surface of its own first.
4. Its paint: **the fill, then the stroke over it, then the arrowheads.** A container paints its children in order instead.
5. The surface, if there was one, is laid on what is below, once.

A container never clips. What a file clips has become a mask (SVG_READING.md). A line's fill is never painted. An open path or polyline is filled as if closed. A polyline or polygon without points, and a live element without an outline, paint nothing.

**The commands `S`, `T` and `A`** of a path are painted as straight lines to their end point, in fills, strokes and outlines. Files do not lead to this, because reading turns them into `C` and `Q`; a document given as data can.

**Rect:** with `rx` or `ry` above 0 each corner is a quarter of an ellipse with `rx` (at most half the width) and `ry` (at most half the height), drawn as one cubic with the factor 0.5522847498307933. With one of the two 0 that is a square corner.

**The fill rule** is the path's `fill_rule`. Other shapes use nonzero. The outline of compound shapes, generated and recorded elements is always read even-odd, so that a hole stays a hole.

**Live elements.** What each shows is in LIVE.md. For the picture: compound, generated and recorded elements are painted as one path with their own solid `fill` and `stroke`; without paint of their own they are not seen. They have no gradients and no arrowheads. Their curves are painted as curves (LIVE.md, *From an element to its outline*). A `reference` is painted as its original standing in its place, a transformed element as its child. A reference whose original is missing, or that meets itself, paints nothing.

## Colours and opacity

Each part of a colour is handed over as a whole number from 0 to 255, **cut and not rounded**: 0.5 gives 127. Everything is sRGB. The colour's alpha counts, times the opacities.

A paint is laid down with the product of the `opacity` of the fill or stroke, the element's `opacity`, and the opacities of the containers above. So a stroke with an opacity below 1 lets the fill shine through its inner half. The opacity of the *element* does not do this:

### Blended and faded once, as a whole

**An element is composed apart when its opacity is below 1, its `mode` is not `normal`, or it has an active mask.** All it paints, children included, is painted on an empty transparent surface as if its opacity were 1 and its mode `normal`; then this picture is laid down once, with the opacity and the mode. (Where an element lays down a single paint, the short way gives the same picture.)

*Examples.* A group with opacity 0.5 holds a black square and over it, partly, a red one. On white the common part is `rgb(255,128,128)`, just as the rest of the red one; black does not shine through. A rect with a white fill, a black stroke and opacity 0.5 shows on white a stroke of one even gray.

**A group is isolated exactly when it is composed apart.** In a group with opacity 1, mode `normal` and no mask, a child with the mode `multiply` is multiplied with everything already painted below: its siblings, the layers beneath, the artboard, the surround. In a group of several children with opacity 0.9 it is multiplied only with its siblings, and where none lies below it, it keeps its own colour.

`isolated_blending` and `knockout_group` of a group or layer are kept in the document but **change nothing in the picture**.

### Blend modes

The sixteen modes are those of CSS and the canvas: `normal`, `multiply`, `screen`, `overlay`, `darken`, `lighten`, `color_dodge`, `color_burn`, `hard_light`, `soft_light`, `difference`, `exclusion`, `hue`, `saturation`, `color`, `luminosity`. With Cb, αb the colour and alpha below, Cs, αs what is laid down, and B the mode's function:

αr = αs + αb·(1 − αs) and αr·Cr = αs·(1 − αb)·Cs + αs·αb·B(Cb, Cs) + (1 − αs)·αb·Cb

On opaque ground this is Cr = (1 − αs)·Cb + αs·B(Cb, Cs). On an empty surface every mode gives the colour itself.

An element seen as an outline is not blended, whatever its mode; its opacity still counts.

### The page as a group

Two switches of the document setup treat all top layers together as children of the page.

**`page_isolated_blending`.** The layers are composed on one empty surface, which is then laid over surround and artboards once. Layers still blend with each other, but no longer with the artboard's colour. *Example:* on a yellow artboard a `rgb(0,128,255)` rect with `multiply` is `rgb(0,128,0)`; with the page isolated it stays `rgb(0,128,255)`.

**`page_knockout_group`.** Each top layer is composed with what was there before any layer, and not with the layers beneath it. Where a layer paints, the layers beneath are gone, however transparent it is. For every pixel let G be the ground (surround and artboards; empty when the page is isolated too), f the coverage of the layer's *shape*, and T the ground with this layer painted on it in the ordinary way. S begins as G, and for each layer from the bottom up

S ← (1 − f)·S + T − (1 − f)·G,

on premultiplied colours and alpha. The shape is what the layer would cover if every opacity, every alpha and every gradient stop were 1 and every mode `normal`. **Masks do not make it smaller.** *Example:* on white a black layer, over it a red one with opacity 0.5: where red covers black the colour is `rgb(255,128,128)`, and not a dark red. Within one layer the elements lie on each other as always.

**This works only with simple text.** If any top layer holds, at any depth or in a mask, text that is not simple, the page is painted as if the switch were off. Not simple is: a stroked text; a text on a path with letters; area text; a text of several lines, or with a leading, a baseline shift, a case, a turn, an underline or a line through it, a paragraph setting, a kerning mode that is a word, or an anchor `middle` or `end`; a text whose pieces have attributes of their own.

## Masks

An active mask is one that is not `disabled`; a disabled one is as if absent. A mask works on every type of element, on groups and layers, and on outlines too. The element is composed apart, and the mask's subtree is painted on a second empty surface as a drawing of its own, with its own opacity, modes, transform, visibility and masks; the element's visibility does not matter to it. From this a coverage M from 0 to 1 is taken for each pixel, and the element's alpha is multiplied by it. The element's own opacity and mode come after that.

| `clip` | `invert` | M |
|---|---|---|
| true | false | **luminance:** (0.299·R + 0.587·G + 0.114·B)/255 · A |
| true | true | **alpha, turned round:** 1 − A |
| false | true | the same: 1 − A |
| false | false | inside the mask's box: **alpha**, A; outside: 1 |

R, G, B are the bytes (0 to 255) of the mask's picture, not premultiplied, and A its alpha from 0 to 1. The luminance product is rounded to a whole byte. No gamma is taken into account.

- **Only the first row looks at colours.** White covers fully, black hides, and where the mask paints nothing the element is gone. Pure red gives 76/255 = 0.298, so a blue rect with a red mask is `rgb(179,179,255)` on white. Gray 128, and white with opacity 0.5, both give 0.502.
- With `invert` the colour does not matter: black and white cut alike, and the element stays where nothing is painted.
- **The mask's box** is the painted box of the subtree, its four corners taken through the subtree's own transform and then the mask's, and boxed again, in the frame in which the element stands. So a square turned by 45 degrees as a mask hides the element in the four corners between square and box, and lets it be seen outside the box. References, generated and recorded elements count with an empty box here.

**Where the mask lies.** A linked mask is drawn under the element's `transform`, an unlinked one under `unlink_transform` (null is none), both inside the containers' transforms.

**A subtree that paints nothing** (a new mask, a group without children, an `invisible` subtree) hides the whole element with `clip` true and `invert` false, and lets it be seen in full with `invert` true. With both false the box decides: without a width or a height, as with a new mask, the element is seen in full; but an invisible subtree keeps its box, and the element is gone inside it.

Masks may be nested at will: a masked group with masked children, a mask whose subtree is masked.

## Gradients

`fill_gradient` and `stroke_gradient` win over the solid colour. The `opacity` of the fill or stroke counts for the gradient too.

- **A fill gradient is painted even if `fill` is null**, then with opacity 1. **A stroke gradient without a `stroke` is not painted**, as nothing gives its width.
- With fewer than two stops, and with the type `freeform`, the gradient is passed over: the solid colour is painted, and nothing if there is none.
- **Not painted**, only stored: `midpoint_to_next` (colours always run evenly from stop to stop), the `method` `smooth` (looks as `classic`), `dither`, the `nodes`. **`stroke_sub_mode` changes nothing:** `along` and `across` look as `within`, which is a gradient laid over the element's box and seen through the stroke.

**Stops.** The place is `location`/100; one outside 0 to 100 is left out. A stop's alpha is its `opacity`/100, or at 100 the alpha of its colour. Between two stops red, green, blue and alpha run linearly and *not* premultiplied. Two stops at one place make a hard edge. Before the first and after the last stop their colour goes on (`pad`).

### The box a gradient lies on

| element | box, for fill **and** stroke |
|---|---|
| rect, ellipse, polyline, polygon | the **geometric** box, without the stroke |
| **path, line** | the **painted** box, with the stroke's margin (DOCUMENT.md, *The painted box*) |

The box is in the element's own coordinates, and the gradient turns and scales with its transform. A gradient on a path therefore moves a little when its stroke width or alignment changes. The rule holds for radial gradients as well. A box without any size paints nothing.

### Linear

Let the box have the middle cx, cy and the size w, h, let D = √(w² + h²)/2 and a = `angle` in degrees, positive **counter-clockwise** on the screen. The gradient runs from (cx − D·cos a, cy + D·sin a) at 0 to (cx + D·cos a, cy − D·sin a) at 100. **Its length is always the whole diagonal**, so at angle 0 the ends of the scale lie outside the box. `aspect_ratio` does not matter.

*Example.* A rect at 0,0 of 60 by 80, from red to blue at angle 0: D is 50, the line runs from x = −20 to x = 80, and the left edge has the place 0.2: `rgb(204,0,51)`. At angle 90 the lower edge has 0.1, the upper 0.9. The same shape as a path with a 10 pt stroke in the middle has the box −5, −5, 70, 90 and D = 57.008771, and x = 0 has the place 0.236883.

### Radial

Centre C, focus F, first half axis r and ratio q = `aspect_ratio`/100 are those of DOCUMENT.md, *Gradients*, on the box above. The colours begin in F at 0 and end at 100 on the oval about C, whose first axis r is turned by `angle` counter-clockwise and whose second is q·r. The colour at the place t lies on the oval t times as large about F + t·(C − F). With q = 1 the angle does not matter.

*To compute it:* take the point and F through the inverse of M = translate(C) · rotate(−`angle`) · scale(1, q), where a positive rotate turns clockwise on the screen; there the oval is a circle of radius r about the origin. When F lies outside the oval, only the cone that opens from F over the oval is painted, and the rest stays empty.

*Example.* A rect of 40 by 20 with plain centre and radius: r = 20. The middles of the short sides have the last colour, those of the long sides the place 0.5.

### Spread

`repeat` and `reflect` say the stops again beyond the ends, `reflect` turning every second length round.

- **Linear:** one length goes from the first stop to the last stop, not from 0 to 100, and it goes on in both directions.
- **Radial:** one length goes from the focus to the last stop; before the first stop its colour stands. It goes on outward only. If the focus is not inside the oval it stays `pad`.
- When first and last stop are at the same place (radial: when the last is at 0) it stays `pad`. At most 256 lengths are drawn (linear: 128 to each side); beyond them the last colour goes on.

### On a stroke

The gradient is laid over the box and seen through whatever the stroke paints: dashes, width profile, arrowheads, brush. For an oval gradient (q not 1) the stroke keeps its even width: the gradient is painted over the whole reach of the stroke, and the stroke, in white, is its mask. It lies on its element at every zoom, in every place of the view and under every transform, and the element's blend mode counts as always.

## Strokes

The shape of a stroke (dashes, heads, profiles, brushes, where an outline begins) is in STROKES.md. What paints when: **first the fill, then the line or the brush, last the heads.** Colour, `opacity`, `width`, `linecap`, `linejoin` and `miter_limit` go to the canvas as they are. All lengths are in the element's coordinates, so a transform that scales unevenly makes the line uneven too.

- **`align`.** An `outside` stroke lies beside the fill and does not cover it, so the fill keeps its colour up to the outline; an `inside` one covers the fill by its whole width. Both are a line of double width, clipped: `inside` to the shape by its fill rule, `outside` to what is not in it by the even-odd rule. Dashes, joins and caps are those of the double line. Only outlines that all end where they began are aligned, a polyline that comes back to its start among them; others are painted in the middle.
- **One paint or several.** A line with all its dashes, a width profile and a calligraphic brush are laid down in one paint, so crossings do not show when they are transparent. Each polygon of an art or pattern brush, each bristle and each arrowhead is a paint of its own, so overlaps do show.
- **An open arrowhead is white inside**, whatever lies below it.
- **A part of no length** (`M 5,5 L 5,5`, or `M 5,5 Z`) shows a dot with round caps and a square with square caps, its sides along x and y; with butt caps nothing.
- **A width of 0** paints no line, on the canvas as in a PDF.

## Outline visibility

In `outline` an element shows where it is and not how it looks: its own geometry as a **black line, 1 pt wide**, butt caps, mitre joins, solid. No fill, no gradient, no dashes, no arrowheads, no brush, no blend mode. The line lies in the element's coordinates: it grows with the zoom and with transforms. The opacities of the element and its containers still fade it, but each line for itself: where two outlines of a faded group cross, the crossing is darker. Masks still cut it; the opacities of fill and stroke do not count. Rounded corners are there. Live elements show their outline, references and transformed elements the outline of what they draw. A container in outline makes everything in it outline.

**Text and text on a path are drawn in full, with their own colours, also in outline.** There is one exception. In a masked element, with nothing in outline above it, a simple text (as in *The page as a group*) that is in outline is not painted at all, provided the masked element and its mask hold no text that is not simple.

## Text

Lines, words and the places of letters are TEXT_LAYOUT.md's. This is how they get on the canvas.

**The font** is the CSS font made of style, weight, size and family, in this order; a piece's own values replace the text's. The size is in points under the view. A family list is handed on as it stands, but a name that CSS would not read bare (a word that begins with a digit, for example) is put into quotes, and an empty name becomes `sans-serif`. A family the machine does not have is replaced by the next in the list or by the browser's own; jas says nothing about it.

**Paint.** Each run of letters is filled, then stroked. The stroke lies *over* the fill, centred on the edges of the letters; its `align` is not used, its dashes are, but aligned dashes come out solid. A piece's `fill` or `stroke` replaces the text's, and `none` takes it away. A text with neither is not seen. Text has no gradients.

**Runs.** A line is given to the browser whole, or piece by piece where it has pieces, so that the font's own kerning and ligatures show. A line stretched by justification is drawn word by word. Tracking and numeric kerning, the text's or the piece's own, are added after each letter as the canvas's letter spacing. A hyphen made by hyphenation is drawn at the end of its line, a list's marker before its paragraph in the text's own font and paint.

**Case.** `uppercase` and `lowercase` change the letters drawn. `small-caps` is drawn as capitals of **full** size.

**Superscript.** `super` draws at 0.7 of the size, 0.35 of the size higher; `sub` at 0.7, 0.2 lower; a number keeps the size and raises by so many points. A piece's own `baseline_shift` raises it further, and a piece with a `jas_script` stands by that alone, at its own size (TEXT.md).

**Scaling.** `horizontal_scale` and `vertical_scale` stretch everything, strokes and underlines included, about the text's `x`, `y`. A value that is no number above 0 counts as 100. The scales of a piece take the place of the text's: each run of its letters is stretched about its own beginning on the baseline, with its strokes and its line. A turned letter is turned first, and stretched as it then lies.

**Turned letters.** `rotate`, of the text or of a piece, turns each letter for itself about its own beginning on the baseline, clockwise on the screen. The line stays level, and the letters keep their advance.

**Underline and line through.** The underline is centred 0.12 of the size below the baseline and painted before the letters, the line through 0.3 above it and painted after them. The thickness is 0.07 of the size, at least 1 pt. The size is that of the piece. The colour is the fill, with its opacity; when there is a stroke the line is a bar, filled with the fill and outlined with the stroke. It runs from the beginning of the first letter that wears it to the end of the last, letter spacing and the blanks between included, the blanks at the end of a wrapped line not. **Whoever says `text_decoration` gives the colour:** a piece with a decoration of its own uses its own paint, and under an inherited one the line keeps the text's paint throughout. Under turned letters each letter has its own line, turned with it.

**Area text is not clipped:** lines that do not fit the box are drawn below it. The box is not drawn.

**Not painted:** `jas_aa_mode` (letters are smoothed as the browser does it), `jas_kerning_mode` when it is one of the words `Auto`, `Optical` and `Metrics` (a number is added as spacing), `jas_fractional_widths`, `text_rendering`, `xml_lang`, `style_name`.

**Shifted pieces.** When a piece of a one-line point text has a `dx` or a `transform`, the text is drawn piece by piece in a simple way: every piece stands `dx` times its size further on, under its own transform, and a turned piece turns *as one block* about its beginning. Its `jas_script`, `baseline_shift` and scales are painted, its tracking and kerning are not, and neither are the text's own tracking, kerning, scaling, case, turn and baseline shift. In area text and in text of several lines it is the other way round: all these are painted, but `dx` and `transform` of pieces are not.

**A case given to a piece only** (`text_transform`, `font_variant` on the piece) is not painted when the line can be drawn piece by piece in the plain way. That is so in a one-line point text whose pieces differ in nothing else than family, size, weight, style and paint (a script, a scale or a spacing of a piece is something else), and which itself has no tracking, kerning, scaling, turn, leading, baseline shift, case, underline or line through it, and no paragraph setting besides an alignment. In all other texts a piece's case is painted.

### Text on a path

Each letter is drawn alone, turned to the direction the path has under its middle, its baseline on the path. **The path itself is not drawn.** A letter whose middle would lie before the beginning is left out, and at the first one whose middle lies past the end the text stops. Pieces, case, tracking, paint, underline and line through (a straight line for each letter, as long as its advance) work as above. The text's `rotate`, scaling and baseline shift do nothing here.

## Views of a part

**A layer or group isolated in the Layers panel.** The whole drawing is painted with 0.15 of its opacity (each paint by itself, so that a stroke lets its fill shine through, except in what is composed apart), and the isolated container once more over it in full. Artboards stay as they are. The second painting uses only the container's own transform, opacity, mode and mask, not those of the containers around it. The page's two switches do not count here. Isolated is the last entry of `isolation_stack`.

**A mask isolated** (Alt with the mask's picture in the Opacity panel). The surround, the artboards and all marks stay, but of the drawing only the mask's subtree is painted, in its real colours, under its own transform alone, without that of the element. When the element has no mask nothing is painted.

**A mask being edited** without isolation changes nothing on the canvas. What is drawn goes into the mask (EDITING.md, *Masks*) and is seen by its effect. The type tools do not do so (TYPING.md, *A new text*).

## The marks of the selection

All are drawn in `rgba(0,120,215,0.9)`, whatever the layer's colour. They lie over everything but the tool's overlay, are neither masked nor faded, and keep their size: lines are 1 pixel wide, squares 10 pixels, at every zoom.

| selected | outline | squares |
|---|---|---|
| line, rect, ellipse, polyline, polygon, path | its geometry, without the stroke's width | one at each control point (DOCUMENT.md) |
| group, layer | the rectangle of its painted box; nothing around the single children | none |
| text, text on a path | the rectangle of its painted box | none |
| transformed element round a line, rect, ellipse, polyline, polygon or path, also through several of them | the outline of what it holds, as it is drawn | one at each control point of that shape, where it is drawn: a shape that was pulled at its box keeps its points. Pressed flat, so that nothing leads back, it has its box's four corners |
| reference | the rectangle of the painted box of what it shows | at the box's four corners |
| the other live elements | their outline, with its curves | at the four corners of their painted box, so off the outline by the stroke's margin |

- Outline and squares stand under all transforms, the element's and those above it, so a turned group has a turned rectangle. The squares are carried to their place and are themselves never turned or scaled. A rectangle without width or height is not drawn.
- **A square is white inside when its control point is not selected, blue when it is.** An element selected whole has only blue ones. Each is centred on its point and outlined with 1 pixel, so that it covers 11.
- Under a transform that scales unevenly the outline is 1 pixel wide only on the average (it is divided by √|det| and the zoom).
- A path's handles are shown by the tools (TOOLS.md, *Overlays*). **The key object has no mark of its own.**

## Thumbnails

These small pictures are drawn by the browser from the element's own SVG text, as it would stand in a file, not by the rules above.

**A row of the Layers panel** has a white square of 24 by 24 pixels with a 1 pixel border. It shows the element's painted box, under its own transform but without its containers, as large as fits and centred, with a margin on every side of 0.02 of the longer side, at least half a file pixel. An element in outline is shown in its looks, a hidden one is blank. Blank are also elements whose box has no width or no height, empty containers, and instances.

**The two pictures of the Opacity panel,** 40 pixels high, show a square cut-out about the middle of the box, with the side 1.12 times the box's longer side, at least one file pixel.

- **The element:** the first selected one in the order of the tree, without its mask, on white. With nothing selected it is empty and white.
- **The mask:** the subtree, on black when `clip` is true, else on white; when it is disabled, with opacity 0.3333. If a selected element has no mask, or the masks are not all equal, or nothing is selected, there is a gray circle, struck through, on white. An empty mask shows the bare ground.

**A brush in the Brushes panel** shows a sample line in the theme's text colour, in a view box `0 0 46 14`: the brush painted along `M 6,9 C 18,0 28,14 40,5`.

| brush | how the sample is made |
|---|---|
| calligraphic | its `size` held between 1 and 10 |
| art | with the weight 9, its scale taken as 100 |
| pattern | with the weight 7, its scale taken as 100 |
| bristle | with the weight 3; `size`·3 held between 1 and 10; the lines with the brush's opacity and round caps |

Any other type is an empty box.

## Where the YAML says otherwise

- `panels/layers.yaml`: all outside the isolated container is dimmed to 10 %. It is 15 %, and the container is painted over its dimmed self. The same file has hidden elements shown in their thumbnails; they are blank.
- `panels/gradient.yaml` marks freeform, smooth, dither, along and across as not yet painted. That is so, and midpoints, which it does not name there, are not painted either.
- `dialogs/document_setup.yaml` offers a grid, a paper colour and two display switches. They are stored only.
