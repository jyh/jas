# The saved file

> **History.** What jas does is now written in [specification/SVG_WRITING.md](specification/SVG_WRITING.md) and [specification/SVG_READING.md](specification/SVG_READING.md). Where they disagree with this page, they are right.

jas saves a drawing as SVG. This page says what stands in that file: first
what it means that something is missing, then every attribute of jas's own,
then one whole file with words on it. How a file of another program is
opened is in ARCH.md, *The laws of opening a file*; clips and masks are in
transcripts/OPACITY.md, letters in TSPAN.md, symbols and uses in SYMBOLS.md.

**Numbers.** Lengths in the file are CSS pixels, lengths in the document are
points: one point is 96/72 px, and the file has four decimals at most. So a
width of 27 pt is written `36`. These stay in points, because they are not SVG's
own lengths: the numbers inside `jas:width-points`, `data-jas-params` and
`data-jas-ops`, the indents and spaces of a paragraph, `baseline-shift`
(which says so: `3pt`), and everything in `<jas:document-setup>` and
`<jas:print-preferences>`. `jas:box-height` and the matrices (their last two numbers) are in
pixels.

**Two spaces of names.** `jas:` is `xmlns:jas="urn:jas:1"`, which every saved
file declares. Attributes that begin with `data-jas-` need no declaration.

## 1. What it means that something is missing

**An opened layer that the file does not name has no name.** `inkscape:label`
missing and no `<title>`: the name is null, for a layer as for a group, a
shape and a text. Nothing is made up: not "Layer 1", not the `id`. (Only an
opened drawing with nothing in it gets a layer that is named, "Layer".)

A field at its default is, as a rule, not written; so a missing attribute
means the default, and an ATTRIBUTE that cannot be read means the same. A
declaration in a style that cannot be read is another matter: it is as if it
were not there, and what stands under it counts (ARCH.md, *A bad declaration
drops out*). These are written, default or not: the `stroke` of every shape
and text, and the `fill` of each but a line, which has none (`none` where
there is no paint); and where there is a stroke, its `stroke-width` and
`stroke-miterlimit`.

### Every element

| missing | means |
|---|---|
| `inkscape:label` (and `<title>`) | no name: null |
| `id` | null; none is made |
| `opacity` | 1 |
| `transform` | null, which is not the same as a matrix that does nothing |
| `jas:locked` | not locked |
| `display="none"` | seen. `display="none"` is the visibility `invisible` |
| `jas:visibility` | `preview`; the only value written is `outline` |
| `mix-blend-mode` in `style` | `normal` |
| `mask`, and `jas:mask` | no mask. A mask that names an id the file does not have is none either |
| `jas:tool-origin` | null: not made by a brush tool |

### Paint

| missing | means |
|---|---|
| `fill` | black. No fill is `fill="none"` |
| `stroke` | no stroke |
| `fill-opacity`, `stroke-opacity` | 1 |
| `fill-rule` | nonzero |
| `stroke-width` | 1 px, that is 0.75 pt |
| `stroke-linecap`, `stroke-linejoin` | `butt`, `miter` |
| `stroke-miterlimit` | 10 in a file of jas (transcripts/STROKE.md says how it is known), 4 in any other |
| `stroke-dasharray`, `stroke-dashoffset` | no dashes, 0 |
| `data-jas-dash-align-anchors` | false |
| `jas:stroke-align` | `center` |
| `jas:start-arrow`, `jas:end-arrow` | none |
| `jas:start-arrow-scale`, `jas:end-arrow-scale` | 100 |
| `jas:arrow-align` | `tip_at_end` |
| `jas:width-points` | the stroke has one width |
| `jas:stroke-brush`, `jas:stroke-brush-overrides` | no brush, nothing overridden |
| `jas:fill-gradient`, `jas:stroke-gradient` | the gradient is read from the `<linearGradient>` or `<radialGradient>` that the paint names, if it names one |
| in the JSON of a gradient: `type`, `angle`, `aspect_ratio`, `method`, `dither`, `stroke_sub_mode`, `stops`, `nodes` | `linear`, 0, 100, `classic`, false, `within`, none, none |
| of a `<stop>`: `offset`, `stop-color`, `stop-opacity` | 0, black, 1. The midpoint to the next stop is 50 |

### Geometry

| element | missing | means |
|---|---|---|
| `<rect>` | `x`, `y`, `width`, `height` | 0 |
| `<rect>` | one of `rx`, `ry` | the same as the other; both missing: 0 |
| `<circle>`, `<ellipse>` | `cx`, `cy`, `r`; one of `rx`, `ry` | 0; the same as the other |
| `<line>` | `x1`, `y1`, `x2`, `y2` | 0 |
| `<polyline>`, `<polygon>` | `points` | no points; the element stays |
| `<path>` | `d` | no commands; the element stays |

A `<circle>` is an ellipse with two equal radii, and such an ellipse is
written as `<circle>`.

### Text

| on | missing | means |
|---|---|---|
| `<text>` | `x`, `y` | 0. `y` is the first baseline; the document has the top of the box, 0.8 × the size higher |
| `<text>` | letters | the element stays, with one empty tspan (TSPAN.md, *A text without letters stays*) |
| `<text>` | `font-family`, `font-size`, `font-weight`, `font-style` | `sans-serif`, 12 pt (16 px), `normal`, `normal`. (A text that a person types anew has 16 pt, and its file says so) |
| `<text>` | `inline-size` in `style` | point text: `width` and `height` 0 |
| `<text>` | `jas:box-height`, with an `inline-size` | reckoned from the number of letters: letters × size × 0.6 / width, rounded up and at least 1, is the number of lines, and each is 1.2 × the size |
| `<text>` | `jas:lines` | the text has no line places of ours; the spans with an `x` in it are another program's |
| `<textPath>` | `startOffset` | 0 |
| `<tspan>` | any attribute | null: the span takes what its text says. Null is not the default |
| `<tspan>` that starts a paragraph | any `jas:` attribute | null: the paragraph has the default of transcripts/PARAGRAPH.md |

A `<tspan>` has no `id` in the file. The document numbers the spans 0, 1, 2
in their order.

### Layers and groups

| missing | means |
|---|---|
| `inkscape:groupmode="layer"`, on a `<g>` in the root | it is a layer all the same. Deeper in, a `<g>` WITHOUT the mark is a group; one that has the mark is a layer at any depth |
| `jas:layer-color` | null |
| `jas:isolated-blending`, `jas:knockout-group` | false |

### Live elements (`data-jas-live`)

| kind | missing | means |
|---|---|---|
| any | the kind is not known | a plain group of what is in it |
| `reference` | `data-jas-target` | a plain group |
| `reference` | `data-jas-own-fill`, `data-jas-own-stroke` | null: the original's paint |
| `reference` | `data-jas-instance-transform` | null |
| `compound_shape` | `data-jas-operation` | `union` |
| `generated` | `data-jas-concept` | a plain group |
| `generated` | `data-jas-params` | no parameters given: the concept's own defaults |
| `transformed` | `data-jas-matrix` | the matrix is the `transform` of the `<g>`; that missing too, the matrix that does nothing |
| `transformed` | `data-jas-scale-strokes` | false |
| `transformed` | `data-jas-transformed-source` in it | the child is what is drawn |
| `recorded` | `data-jas-ops` | a plain group |
| `recorded` | `data-jas-inputs` | no inputs |

### Masks

| missing on `<mask>` | means |
|---|---|
| `jas:clip` | true |
| `jas:invert`, `jas:disabled` | false |
| `jas:linked` | true |
| `jas:unlink-transform` | null |

### The document

| missing | means |
|---|---|
| `<inkscape:page>` | the file gives no artboard. The app then makes one of the sheet that the root states (transcripts/ARTBOARDS.md, *At-least-one-artboard invariant*) |
| of a page: `x`, `y`, `width`, `height` | 0 |
| of a page: `inkscape:label` | the name is the `id`; that missing too, the empty text `""`, not null |
| of a page: `id` | the empty text `""`, not null |
| of a page: `jas:fill` | `transparent` |
| of a page: `jas:center-mark`, `jas:cross-hairs`, `jas:video-safe-areas` | false |
| of a page: `jas:video-ruler-pixel-aspect-ratio` | 1 |
| `jas:fade-region-outside-artboard`, `jas:update-while-dragging` | true, true |
| `<jas:document-setup>`, `<jas:print-preferences>` | the defaults of transcripts/PRINT.md |
| an attribute of one of these two, or a part of it | the default of that one |
| of a `<jas:ink>`: `print`, `frequency`, `angle`, `dot-shape` | true, 75, 45, `round` |

If one field of these two differs from its default, the whole element is written.

## 2. The attributes of jas's own

### On any element

| attribute | form | field |
|---|---|---|
| `inkscape:label` | text | `name` |
| `jas:locked` | `true` | `locked` |
| `jas:visibility` | `outline` | `visibility` |
| `jas:tool-origin` | the tool's name, `blob_brush` | `tool_origin` |
| `jas:mask` | `url(#id)` | `mask`, in place of `mask` where a mask is disabled, so that no other program applies it |

### On a layer or a group

| attribute | form | field |
|---|---|---|
| `jas:layer-color` | `#rrggbb` | `color` of a layer |
| `jas:isolated-blending` | `true` | `isolated_blending`; the `style` has `isolation: isolate` too |
| `jas:knockout-group` | `true` | `knockout_group` |

### On what has paint

| attribute | form | field |
|---|---|---|
| `jas:stroke-align` | `inside`, `outside` | `stroke.align` |
| `jas:start-arrow`, `jas:end-arrow` | the arrow's name | `stroke.start_arrow`, `stroke.end_arrow` |
| `jas:start-arrow-scale`, `jas:end-arrow-scale` | percent | `stroke.start_arrow_scale`, `stroke.end_arrow_scale` |
| `jas:arrow-align` | `center_at_end` | `stroke.arrow_align` |
| `data-jas-dash-align-anchors` | `true` | `stroke.dash_align_anchors` |
| `jas:width-points` | `t,left,right` with a space between the points; `t` from 0 to 1, the widths in points. A point with a number missing is passed over | `width_points` |
| `jas:fill-gradient`, `jas:stroke-gradient` | JSON, the whole gradient as the document has it; a colour in it is an object `{space, r, g, b, a}`. The paint beside it, `url(#jas-g1) rgb(…)`, is for other programs, with the plain colour as fallback | `fill_gradient`, `stroke_gradient` |
| `jas:stroke-brush` | `library/brush` | `stroke_brush` |
| `jas:stroke-brush-overrides` | JSON, kept as text | `stroke_brush_overrides` |

### On a text

| attribute | on | form | field |
|---|---|---|---|
| `jas:box-height` | `<text>` | pixels | `height` of area text |
| `jas:lines` | `<text>` | `placed` | none: it says that the inner spans with `x` and `y` are only the places of the lines. On opening they go away again, and a `display="none"` one holds the line end that stands in the text |
| `jas:aa-mode`, `jas:kerning-mode` | `<text>`, `<tspan>` | a word | `jas_aa_mode`, `jas_kerning_mode` |
| `jas:fractional-widths`, `jas:no-break` | `<tspan>` | `true`, `false` | `jas_fractional_widths`, `jas_no_break` |
| `jas:style-name` | `<tspan>` | text | `style_name` |

A `<text>` also has `rotate`, `horizontal-scale` and `vertical-scale`, a
`<tspan>` `dx` in `em` and a bare `line-height`, which is in points.

### On the span that starts a paragraph

It is an empty `<tspan>` with `jas:role="paragraph"`, in front of the spans of
that paragraph. Its field names are the attribute names with `_` for `-` and
`jas_` for `jas:`.

| attribute | form |
|---|---|
| `text-align`, `text-align-last`, `text-indent` | without `jas:`; the indent is a bare number of points |
| `jas:left-indent`, `jas:right-indent`, `jas:space-before`, `jas:space-after` | points |
| `jas:auto-leading` | percent |
| `jas:list-style` | the marker's name, `num-decimal` |
| `jas:hanging-punctuation` | `true`, `false` |
| `jas:single-word-justify` | as `text-align` |
| `jas:hyphenate`, `jas:hyphenate-capitalized` | `true`, `false` |
| `jas:hyphenate-min-word`, `-min-before`, `-min-after`, `-limit`, `-zone`, `-bias` | numbers, the zone in points |
| `jas:word-spacing-min`, `-desired`, `-max`; the same with `jas:letter-spacing-` and `jas:glyph-scaling-` | percent |

### On a live element

What is drawn stands inside the `<g>`, for programs that do not know jas. On
opening, jas reads the attributes; what is inside counts only where the table
says so.

**The paint on the `<g>` is the live element's own.** The children of a
`compound_shape` and of a `transformed` do not take it over: a child that says
no `fill` is black and a child that says no `stroke` has none, whatever the
`<g>` says. A plain `<g>` is different: it has no paint of its own, and what
it says goes to the shapes in it.

| attribute | kind | form |
|---|---|---|
| `data-jas-live` | all | `reference`, `compound_shape`, `generated`, `transformed`, `recorded` |
| `data-jas-target` | `reference` | the id of the original. A reference without a paint of its own and without `instance_transform` is written as a plain `<use href="#id">` |
| `data-jas-own-fill`, `data-jas-own-stroke` | `reference` | JSON, a fill or a stroke as the document has it |
| `data-jas-instance-transform` | `reference` | `matrix(a,b,c,d,e,f)` |
| `data-jas-operation` | `compound_shape` | the operation's name. The operands are the children of the `<g>` |
| `data-jas-schema` | `compound_shape` | `2` |
| `data-jas-concept`, `data-jas-params` | `generated` | the concept's name; JSON |
| `data-jas-matrix` | `transformed` | `matrix(a,b,c,d,e,f)` and nothing else: `scale(3)` is not read |
| `data-jas-scale-strokes` | `transformed` | `true`, `false` |
| `data-jas-own-transform` | `transformed` | the element's own `transform`, where it has one |
| `data-jas-transformed-source` | in a `transformed` | `true`, on a hidden `<g>`: the child as it was before the matrix. Written where strokes do not scale, because there the visible shape already has the matrix in it. Where they scale, the visible shape is the child, and the `transform` of the `<g>` is the matrix |
| `data-jas-inputs` | `recorded` | the ids it draws from |
| `data-jas-ops` | `recorded` | JSON, the list of steps (RECORDED_ELEMENTS.md) |

### In a mask

`jas:clip`, `jas:invert`, `jas:disabled`, `jas:linked` (`true`, `false`) and
`jas:unlink-transform` (`matrix(…)`) are the fields of the mask.
`data-jas-mask-helper` marks what is there only so that other programs draw
the mask as jas does: `ground` (the paper), `bbox` (the box), `subtree` (the
group round the real content) and `unlink`. Only the content of `subtree` is
the mask's subtree.

### In `<sodipodi:namedview>`

The artboards are `<inkscape:page>` with `x`, `y`, `width`, `height`, `id`,
`inkscape:label` (the name), `jas:fill`, `jas:center-mark`, `jas:cross-hairs`,
`jas:video-safe-areas` and `jas:video-ruler-pixel-aspect-ratio`. The two options
of the document, `jas:fade-region-outside-artboard` and
`jas:update-while-dragging`, are on the `namedview`, written when `false`.
`<jas:document-setup>` has the fields of the document setup as attributes,
with `-` for `_`. `<jas:print-preferences>` likewise, and in it
`<jas:marks-and-bleed>`, `<jas:output>` with one `<jas:ink>` for each ink,
`<jas:graphics>`, `<jas:color-management>` and `<jas:advanced>`.

## 3. A whole file

This is a drawing as jas saves it: a tower with a lamp on a coast, a boat that
is a master and stands there twice, one live element of each kind, and three
texts. Opened again, nothing is lost.

```xml
<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd" xmlns:jas="urn:jas:1" viewBox="-76 20 468.8 201.5" width="468.8" height="201.5">
  <sodipodi:namedview id="namedview1" jas:fade-region-outside-artboard="false">
    <inkscape:page x="0" y="0" width="360" height="240" id="sheet001" inkscape:label="Card" jas:fill="#dfeaf2" jas:center-mark="true"/>
  </sodipodi:namedview>
  <defs>
    <g id="boat" inkscape:label="Boat">
      <polyline points="100,196 108,204 128,204 136,196" fill="rgb(29,53,87)" stroke="none"/>
      <line x1="118" y1="196" x2="118" y2="176" stroke="rgb(29,53,87)" stroke-width="1.3333" stroke-miterlimit="10"/>
    </g>
  </defs>
  <defs>
    <radialGradient id="jas-g1" gradientUnits="userSpaceOnUse" cx="53.6" cy="48" r="12">
      <stop offset="0" stop-color="rgb(255,243,176)"/>
      <stop offset="1" stop-color="rgb(255,209,102)"/>
    </radialGradient>
    <filter id="jas-mf1" filterUnits="userSpaceOnUse" x="124" y="156" width="44" height="28" color-interpolation-filters="sRGB"><feColorMatrix type="matrix" values="0 0 0 0 1 0 0 0 0 1 0 0 0 0 1 0 0 0 1 0"/></filter>
    <mask id="jas-m1" maskUnits="userSpaceOnUse" maskContentUnits="userSpaceOnUse" x="124" y="156" width="44" height="28" jas:clip="false">
      <rect x="124" y="156" width="44" height="28" fill="rgb(255,255,255)" stroke="none" data-jas-mask-helper="ground"/>
      <rect x="124" y="156" width="44" height="20" fill="rgb(0,0,0)" stroke="none" data-jas-mask-helper="bbox"/>
      <g filter="url(#jas-mf1)" data-jas-mask-helper="subtree">
        <rect x="124" y="156" width="44" height="20" fill="rgb(255,255,255)" stroke="none"/>
      </g>
    </mask>
  </defs>
  <g inkscape:groupmode="layer" inkscape:label="Shore" jas:layer-color="#4a90d9">
    <rect x="40" y="60" width="32" height="120" rx="4" ry="4" fill="rgb(244,241,232)" stroke="rgb(91,103,112)" stroke-width="2" stroke-linejoin="round" stroke-miterlimit="10" jas:stroke-align="inside" id="tower" inkscape:label="Tower"/>
    <circle jas:fill-gradient="{&quot;angle&quot;:0.0,&quot;aspect_ratio&quot;:100.0,&quot;center_x&quot;:0.4,&quot;dither&quot;:false,&quot;method&quot;:&quot;classic&quot;,&quot;nodes&quot;:[],&quot;stops&quot;:[{&quot;color&quot;:{&quot;a&quot;:1.0,&quot;b&quot;:0.690196,&quot;g&quot;:0.952941,&quot;r&quot;:1.0,&quot;space&quot;:&quot;rgb&quot;},&quot;location&quot;:0.0,&quot;midpoint_to_next&quot;:40.0,&quot;opacity&quot;:100.0},{&quot;color&quot;:{&quot;a&quot;:1.0,&quot;b&quot;:0.4,&quot;g&quot;:0.819608,&quot;r&quot;:1.0,&quot;space&quot;:&quot;rgb&quot;},&quot;location&quot;:100.0,&quot;midpoint_to_next&quot;:50.0,&quot;opacity&quot;:100.0}],&quot;stroke_sub_mode&quot;:&quot;within&quot;,&quot;type&quot;:&quot;radial&quot;}" style="mix-blend-mode: screen" cx="56" cy="48" r="12" fill="url(#jas-g1) rgb(255,209,102)" fill-opacity="0.8" stroke="none" inkscape:label="Lamp"/>
    <line x1="72" y1="48" x2="180" y2="36" stroke="rgb(224,159,62)" stroke-width="4" stroke-miterlimit="10" jas:end-arrow="open_arrow" jas:end-arrow-scale="60" jas:arrow-align="center_at_end" inkscape:label="Beam" jas:width-points="0,0.5,0.5 1,1.5,2.25"/>
    <path d="M0,188 C60,168 120,208 200,184 L200,220 L0,220 Z" fill="rgb(61,122,90)" stroke="rgb(36,81,59)" stroke-width="3" stroke-dasharray="12,6" stroke-miterlimit="10" data-jas-dash-align-anchors="true" inkscape:label="Coast"/>
    <polygon mask="url(#jas-m1)" points="128,184 144,160 164,184" fill="rgb(125,125,125)" stroke="none" jas:locked="true" inkscape:label="Rock"/>
    <use href="#boat" transform="matrix(1.0,0.0,0.0,1.0,16,8)"/>
    <g data-jas-live="reference" data-jas-target="boat" data-jas-own-fill="{&quot;color&quot;:{&quot;a&quot;:1.0,&quot;b&quot;:0.14902,&quot;g&quot;:0.133333,&quot;r&quot;:0.607843,&quot;space&quot;:&quot;rgb&quot;},&quot;opacity&quot;:1.0}" data-jas-instance-transform="matrix(-1.0,0.0,0.0,1.0,0,0)" transform="matrix(1.0,0.0,0.0,1.0,60,12)">
      <g inkscape:label="Boat" transform="matrix(-1.0,0.0,0.0,1.0,0,0)">
        <polyline points="100,196 108,204 128,204 136,196" fill="rgb(155,34,38)" stroke="none"/>
        <line x1="118" y1="196" x2="118" y2="176" stroke="rgb(29,53,87)" stroke-width="1.3333" stroke-miterlimit="10"/>
      </g>
    </g>
  </g>
  <g inkscape:groupmode="layer" inkscape:label="Live things">
    <g data-jas-live="compound_shape" data-jas-operation="subtract_front" data-jas-schema="2" fill="rgb(233,236,239)" inkscape:label="Moon">
      <circle cx="240" cy="40" r="20" fill="rgb(255,255,255)" stroke="none"/>
      <circle cx="250" cy="36" r="18" fill="rgb(0,0,0)" stroke="none"/>
    </g>
    <g data-jas-live="generated" data-jas-concept="regular_polygon" data-jas-params="{&quot;radius&quot;:12.0,&quot;sides&quot;:8.0}" fill="rgb(188,108,37)" transform="matrix(1.0,0.0,0.0,1.0,280,120)" inkscape:label="Wheel">
      <path d="M16,0 L11.3137,11.3137 L0,16 L-11.3137,11.3137 L-16,0 L-11.3137,-11.3137 L0,-16 L11.3137,-11.3137 Z" fill="rgb(188,108,37)" stroke="none" fill-rule="evenodd"/>
    </g>
    <g data-jas-live="transformed" data-jas-scale-strokes="false" data-jas-matrix="matrix(1.5,0.0,0.0,1.0,-24,0)" id="door" inkscape:label="Door">
      <rect x="48" y="148" width="24" height="32" fill="rgb(109,76,65)" stroke="rgb(0,0,0)" stroke-width="1.3333" stroke-miterlimit="10"/>
      <g display="none" data-jas-transformed-source="true">
        <rect x="48" y="148" width="16" height="32" fill="rgb(109,76,65)" stroke="rgb(0,0,0)" stroke-width="1.3333" stroke-miterlimit="10"/>
      </g>
    </g>
    <g data-jas-live="recorded" data-jas-inputs="tower" data-jas-ops="[{&quot;op&quot;:&quot;copy&quot;,&quot;params&quot;:{&quot;dx&quot;:60.0,&quot;dy&quot;:0.0,&quot;from&quot;:[&quot;tower&quot;]},&quot;targets&quot;:[]}]" fill="rgb(244,241,232)" inkscape:label="Twin">
      <path d="M120,60 L152,60 L152,180 L120,180 Z" fill="rgb(244,241,232)" stroke="none" fill-rule="evenodd"/>
    </g>
  </g>
  <g inkscape:groupmode="layer" inkscape:label="Words" opacity="0.9">
    <text x="220" y="99.2" font-family="Georgia" font-size="24" letter-spacing="0.05em" fill="rgb(32,48,64)" stroke="none" inkscape:label="Title" xml:space="preserve"><tspan>Safe </tspan><tspan fill="rgb(155,34,38)" font-style="italic" baseline-shift="3pt">harbour</tspan></text>
    <text x="220" y="152.8" font-family="sans-serif" font-size="16" style="inline-size: 124px; white-space: pre-wrap;" jas:box-height="56" fill="rgb(32,48,64)" stroke="none" inkscape:label="Notice" xml:space="preserve" jas:lines="placed"><tspan jas:role="paragraph" jas:left-indent="6" text-align="justify" jas:space-after="4"></tspan><tspan><tspan x="228" y="152.8">The lamp is </tspan><tspan x="228" y="172">lit at dusk.</tspan><tspan display="none">&#10;</tspan><tspan x="228" y="196.5333">Keep to the </tspan><tspan x="228" y="215.7333">west.</tspan></tspan></text>
    <text fill="rgb(32,48,64)" stroke="none" font-family="Georgia" font-size="12" inkscape:label="Rope"><textPath path="M220,216 C260,200 300,232 340,216" startOffset="10%">mind the rope</textPath></text>
  </g>
</svg>
```

What opens from it:

- **The page.** One artboard, `id` `"sheet001"`, name `"Card"`, 270 × 180 pt.
  Its cross hairs and safe areas are missing, so false. `fade_region_outside_artboard`
  is false, `update_while_dragging` is missing, so true.
- **The first `<defs>`** holds the masters. The document's `symbols` is one
  group, `id` `"boat"`, name `"Boat"`. The second `<defs>` is only for other
  programs: its gradient, filter and mask are read where something points at them,
  and are no masters.
- **Shore** is a layer: name, colour, and seven children.
  - *Tower*: x 30, y 45, 24 × 90, a round corner of 3, stroke of 1.5 pt aligned inside.
  - *Lamp*: an ellipse with rx = ry = 9; the gradient comes from the JSON, with the
    midpoint 40, which no `<radialGradient>` can say. Its `center_x` 0.4 stands
    there as `cx` too (44 + 0.4 × 24 = 53.6). The fill
    beside it is the fallback colour, with opacity 0.8.
  - *Beam*: a line has no `fill` in the file. Its widths go from 0.5 on each
    side to a `width_left` of 1.5 and a `width_right` of 2.25.
  - *Rock*: locked. Its mask has `clip` false; the rest is missing, so `invert`
    false, `disabled` false, `linked` true. The subtree is the one `<rect>` in the
    `subtree` helper.
  - The `<use>` is a reference to `boat` with a transform and no name. The one
    after it has its own red fill and an instance transform; what is drawn in it
    is not read. The mast has a stroke and no fill, so it stays blue.
- **Live things**: *Moon* has two operands and takes the front one away. *Wheel*
  has a radius of 12 pt, and its drawn points are at 16 px. *Door* does not scale its
  stroke: the visible `<rect>` is already 24 px wide, and the child that opens is
  the hidden one, 12 pt wide. *Twin* draws the tower once more, 60 pt to the
  right.
- **Words**: a layer with opacity 0.9.
  - *Title*: point text, for it has no `inline-size`. The baseline 99.2 px is
    74.4 pt; less 0.8 × 18 it is the top, y = 60. Two spans; the first has every
    field null, the second its own fill, slant and shift.
  - *Notice*: area text, 93 × 42 pt. Two spans, though the file has seven `<tspan>`: the first is the start
    of the paragraph, the second the whole text with its line end, and the
    placed lines in it are taken away.
  - *Rope*: a text on a path of its own, which begins a tenth of the way along.
