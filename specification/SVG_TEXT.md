# Text in SVG files

This page says what a `text` element of a file becomes in the document, whoever wrote it, and how jas writes its own texts. It leans on SVG_READING.md (units, inheritance, paint, hidden things), CSS.md (which values are valid) and SVG_WRITING.md (numbers, colours and the attributes every element carries). What the fields of a text mean is in TEXT.md, how its lines are laid out in TEXT_LAYOUT.md.

In the examples the user unit is 1 px, and a text without a size has 16 px, which is 12 pt.

## What a text becomes

| in the file | in the document |
|---|---|
| a `text` with its letters in one place or in evenly spaced lines | one point text (`width` and `height` 0) |
| the same with `inline-size` in its style | an area text |
| a `text` whose visible content is one `textPath` | a text on a path |
| a `text` whose lines do not fit into one text, or that mixes `textPath` with other words | a group with several texts |
| `tspan` | a piece; several inside one another are laid flat |
| `a` in a text | its letters, with its looks; the link is lost |
| `tref`, `title`, `desc`, any other element in a text | nothing (a `title` directly in the text can give the name) |
| `textPath` inside a `tspan` | nothing |

A text without letters stays: a text with one empty piece. Only a `use` of a `text` with nothing at all in it, or only a comment, gives nothing. A copy that a `use` gives of a text takes the looks of the `use`, but not its `dx`, `dy`, `rotate` or `textLength`.

**The box.** The file's `y` is the baseline, the document's the top: `y` = baseline − 0.8 · font size. `<text x="10" y="40">` has x 7.5 and y 20.4 (30 − 9.6).

## The attributes of a text

These are read for every text, whoever wrote it. Inheritance has been applied before: a text gets the font and the paint of the groups around it.

| field | from | without it |
|---|---|---|
| `font_family` | `font-family` | `sans-serif` |
| `font_size` | `font-size`, × 0.75 and the user unit | 12 |
| `font_weight`, `font_style` | `font-weight`, `font-style`, the word as it stands | `normal` |
| `text_decoration` | the words of `jas:text-decoration`, else of `text-decoration`, without `none`, sorted by the alphabet | empty |
| `text_transform`, `font_variant` | the word | null |
| `line_height` | `line-height` as `22.5pt` | null |
| `letter_spacing` | `letter-spacing` as `0.1em` | null |
| `baseline_shift` | `baseline-shift`, the string as it stands: `super`, `25%`, `3pt`; a word in small letters, and one that is no value is dropped. On a group around the text it does nothing | null |
| `text_anchor` | `text-anchor`: `middle` or `end`, anything else is `start` | `start` |
| `xml_lang` | `xml:lang`, else `lang` | null |
| `rotate`, `horizontal_scale`, `vertical_scale` | the strings of `rotate`, `horizontal-scale`, `vertical-scale`, also when they make no sense | null |
| `jas_aa_mode`, `jas_kerning_mode` | `jas:aa-mode`, `jas:kerning-mode` | null |

- `text-transform` counts only in a style (or in an older file of jas), not as an attribute.
- `bolder` and `lighter` are worked out against the weight around: `bolder` gives 400 below 350, 700 below 550, else 900; `lighter` gives 100 below 550, 400 below 750, else 700, and leaves what is below 100.
- **Font names.** Quotes are taken off a name that could not stand without them, such as `'Font 9'`; round any other they stay: `'Foo Bar', Arial` is kept with its quotes. A name that holds a comma keeps them too.
- **Paint** is that of SVG_READING.md, *Paint*, except that a gradient gives the colour and opacity of its first stop (whether the person is told: LEFT_OUT.md). The mitre limit of another program's stroke is 4 if it says none.
- `transform`, id, name, lock, opacity, blending, mask and visibility are those of any element.

## Is it a text of jas's own?

jas takes the words of its own texts letter by letter, spaces and line ends included, and lays out another program's text by the rules of SVG. A text counts as jas's own when all of this is true:

1. It has `font-family`, `font-size`, `fill` and `stroke` itself.
2. It and its tspans say their paint as jas does: `none`, `url(#…)`, or `rgb…` without a space or `%` in it; plain numbers for opacities, widths, mitre limit and dash offset; dashes parted by commas.
3. No `class`. A `style` only with `inline-size`, `white-space: pre-wrap`, `mix-blend-mode` and `text-transform` (one of jas's words) on the text, only with `text-transform` on a tspan.
4. `x` and `y` are plain numbers, there is no `dx` or `dy` on the text, `letter-spacing` is in em and `line-height` in pt. On a tspan `letter-spacing` is in em, `line-height` a plain number, `baseline-shift` a plain number or in pt, or the word `super` or `sub` beside a `jas:script`.
5. No tspan or `a` inside a tspan; no `a` that says `baseline-shift`; stroke attributes on a tspan only beside a `stroke`; no tspan with `x`, `y` or `dy`.
6. Nothing says `visibility`, `direction`, `alignment-baseline` or `dominant-baseline`, no tspan or `textPath` says `text-anchor`, and `paint-order` does not put the stroke first. For `direction`, `dominant-baseline`, `paint-order` and `visibility: hidden` the groups around the text count too, whatever word the first two have.
7. If there is a `textPath`, it is the only content, the text has no `x` or `y`, and the `textPath` does not say `baseline-shift`.

One exception goes first: a text with the attribute `jas:lines` is freed of its placed lines (*Placed lines*) before this is decided, and keeps its spaces either way.

*Example.* `<text x="10" y="40" font-family="Arial" font-size="16" fill="rgb(0,0,0)" stroke="none"> a  b </text>` keeps its four spaces. With `fill="black"`, or with a `class`, the content is `a b`.

## Reading a text of jas's own

The words are taken as they are. Without a `tspan` the text has one piece. With tspans each is a piece, and so is each stretch of letters between them. Only a stretch between tspans that is nothing but white space with a line end in it is an editor's layout and goes. So a file that was indented by hand still opens as the same pieces.

An `a` in such a text is a stretch with its looks, but its paint is lost. `letter-spacing` and `line-height` that come from a group are taken over as the bare words: `letter-spacing="2"` on a group gives the text `"2"`.

**The attributes of a piece.** A missing attribute is null: the piece takes the text's value. Everything else is lengths in points as they stand, **not** converted, except where the table says px.

| field | attribute |
|---|---|
| `font_family`, `font_weight`, `font_style`, `font_variant`, `text_rendering` | `font-family`, … as on the text |
| `font_size` | `font-size` in px |
| `fill`, `stroke` | as on a shape; `none` is the word `"none"` |
| `text_decoration` | `text-decoration`; the words sorted by the alphabet, `none` and nothing give an empty list |
| `text_transform` | `text-transform` in the style; `none` stays `none` |
| `baseline_shift` | `baseline-shift="3pt"`; a number without `pt` is px, so `4` gives 3; a word beside `jas:script` is null |
| `jas_script` | `jas:script`, any word as it stands |
| `horizontal_scale`, `vertical_scale` | `horizontal-scale="80"`, `vertical-scale="80"`: the number |
| `dx`, `letter_spacing` | `dx="0.5em"`, `letter-spacing="0.1em"`: the number of em |
| `line_height` | `line-height="14"`: the bare number, in points |
| `rotate` | `rotate="10"` |
| `transform`, `xml_lang` | `transform`, `xml:lang` |
| `style_name` | `jas:style-name` |
| `jas_aa_mode`, `jas_kerning_mode`, `jas_no_break`, `jas_fractional_widths` | `jas:aa-mode`, `jas:kerning-mode`, `jas:no-break`, `jas:fractional-widths` |
| `text_align`, `text_align_last`, `text_indent` | `text-align`, `text-align-last`, `text-indent` |
| every other `jas_…` field | `jas:…` with `-` for `_`: `jas:role`, `jas:left-indent`, `jas:hyphenate-min-word` |

- True is only `true`; any other word is false. A number that cannot be read is null.
- A stroke on a piece takes from the text's stroke whatever the tspan does not say: width, cap, join, limit, opacity, dashes, `align`. If the result is the same as the text's stroke, the piece has none of its own. A fill stays even if it equals the text's. Arrowheads are never read on a piece.
- `rotate` with several numbers parts the piece into one piece for each letter; the last number goes on to the end.
- An empty tspan stays an empty piece. A paragraph marker piece is `<tspan jas:role="paragraph" …></tspan>`.

**A decoration round pieces.** Where the text has a decoration and some piece has its own, jas writes the text's own around the others (*Pieces* below). When every tspan either says a `text-decoration` itself or is a wrapper of tspans that says nothing but one and the same `text-decoration`, the text gets that decoration, and the wrapped pieces have none of their own.

## Reading another program's text

### Pieces

Letters are gathered in the order of the file. Each stretch directly in the text is a piece without attributes, each stretch in a `tspan` one with what the tspan says, also when that is nothing: `a<tspan>b</tspan>c` has three pieces, and neighbours that look alike are not joined. Inside nested tspans the inner value wins; baseline shifts add up, and so do decorations. An `a` that says no looks makes no piece of its own, one that does is like a tspan. If every stretch stands directly in the text, or in such an `a`, and none got anything from the rules below, all of it is one piece.

On a piece, `letter-spacing` is turned into em of the piece's own size (four decimals), `line-height` and `baseline-shift` into points, where `super` is +0.575 and `sub` −0.575 of the piece's size, and a percentage goes by the size. A piece whose size differs gets the inherited letter spacing again, in its own em. `letter-spacing: normal` on a piece inside a spaced text is 0.

A `line-height` that is a number is a multiple of the size of the letters that wear it, so a tspan inside goes by its own size. A length or a percentage is worked out where it is said and is the same for all that is inside. `normal` says nothing. Only a bare number in the attribute `line-height` of a `tspan` or an `a` is points already, for that is how jas writes it. The short property `font` counts here too: `font: 14px/20px serif` gives the size 10.5 and the leading 15. No line moves by the leading of a piece (TEXT.md).

A bare `baseline-shift` of 0 is 0; `baseline`, `0px` and `0%` say nothing. A `font-style` or `font-weight` in an attribute of a tspan or an `a` is kept as it stands, even when it is no value.

On the text itself `line-height` becomes `pt` (a number is a multiple of the size), `letter-spacing` em; `normal` says nothing.

*Example.* `a<tspan font-size="2em" letter-spacing="2" line-height="20px" baseline-shift="super">b</tspan>` in a text of 16 px: the second piece has `font_size` 24, `letter_spacing` 0.0625, `line_height` 15, `baseline_shift` 13.8. With `style="line-height:1.5"` on a tspan of 16 px, and in it one of 32 px, the leading is 18 for the outer letters and 36 for the inner ones; with `150%` it is 18 for both.

An empty tspan directly in the text stays as an empty piece with its attributes; one that holds only a space that folds away is gone. Empty pieces at the end of a line go too, if the line has others: `a<tspan font-weight="bold"/>` is the one piece `a`, but `<tspan font-weight="bold"/>a` has two.

### White space

**Folded** is the rule: every run of spaces, tabs and line ends becomes one space, across the borders of pieces, and there is none at the start or the end of the text. The space stays with the piece in which the run begins. No-break and other special spaces are letters. A folding space behind a kept one stays.

**Kept** are the spaces under these words. The innermost element that says one decides, and on one element the style goes before `xml:space`.

| said by | keeps | folds |
|---|---|---|
| `xml:space`, on the text, in it, or on anything above | `preserve` | `default` |
| `white-space` in a style, on the text or in it; on a group it does nothing | `pre`, `pre-wrap`, `break-spaces`, `preserve` | `normal`, `nowrap`, `pre-line` |
| `white-space-collapse`, the same | `preserve`, `preserve-spaces`, `break-spaces` | `collapse`, `preserve-breaks` |

A line end that is kept is a line end in the text. But layout between tspans is dropped or softened: a stretch directly in the text that is nothing but white space with a line end in it

- goes, if a tspan with letters has an `x`, a `y` or a `dy` other than 0, or the text itself such a `dy` (its own `x` and `y` do not matter);
- goes, if nothing but such stretches follow, unless the text is underlined, overlined or struck;
- else keeps its length, with a space for each line end and tab.

A text that holds nothing but one such stretch keeps it as it is. With `pre-wrap` and `break-spaces` a stretch that is only white space goes altogether, and a tspan that held it stays as an empty piece.

*Example.* With `xml:space="preserve"`, `a`, line end, three spaces, `<tspan>b</tspan>`, line end, three spaces, `<tspan>c</tspan>`, line end gives the pieces `a⏎␣␣␣`, `b`, four spaces, `c`.

### Places and lines

Of the lists in `x`, `y`, `dx` and `dy` only the first value is read. Percentages go by the viewport's width and height, em by the size of the text or tspan that says them.

1. The text begins at `x`, `y` (0 if missing) plus `dx`, `dy`.
2. **A tspan with an `x` begins a new line** there, even if the `x` is the old one. Its baseline is the new `y`, or the current one, plus `dy`.
3. **`y` or `dy` without `x`** raises or lowers the letters from there on: every later piece of the line gets the `baseline_shift` (line's baseline − current baseline), added to its own. If the line has no letters yet, the line itself moves.
4. **`dx` without `x`** inside a line is not read (LEFT_OUT.md); before the first letter it moves the line.
5. A place waits for the first character that is left inside the tspan, and a space that stays counts. If an inner tspan says the same attribute before that, its value replaces the waiting one: `<tspan dy="5"><tspan dy="7">b</tspan></tspan>` lowers by 7. A place on a tspan in which no character is left is forgotten.
6. A line that holds only folding white space is dropped. The space at the end of a line goes when another line follows, unless the line's anchor is `middle` or `end`; the one at the start of a later line stays. White space alone at the end that has a `y` of its own goes.

*Examples.* `a<tspan x="50"> </tspan>b` is a line `a` and at 50 a line of the pieces `␣` and `b`; without the space in the tspan all is one line `a`, an empty piece, `b`. `a<tspan dy="-5">b</tspan>c<tspan dy="5">d</tspan>`: `b` and `c` have `baseline_shift` 3.75, `d` none.

### One text or several

Two or more lines become **one** text with line ends when all of this holds:

- all have the same anchor, as the eye sees it (*Anchor and direction*);
- each `x` is within 0.5 px of the one before;
- the smallest step from one baseline to the next, the pitch, is above 0 and at least a quarter of the text's size;
- each step is n times the pitch for a whole n of at most 10, to within 2 % of the pitch plus 0.01 px;
- all letters have the same paint and are all hidden or all shown. Weight, style and size may differ;
- `rotate` on the text is not a list.

Then n line ends are added at the end of the last piece before each line (those already there count), `line_height` is the pitch in points, whatever the file said, and the place is that of the first line.

*Examples*, tspans with `x="10"`:

| baselines, words | becomes |
|---|---|
| 40 `one`, 60 `two`, 80 `three` | one text of three pieces `one⏎`, `two⏎`, `three`, `line_height` `15pt` |
| 40, 60, 100 | the second piece is `two⏎⏎` |
| 40, 60, 90 | three texts |
| 40 `one`, 60 `two` in red | two texts |

Otherwise every line is a text of its own, in a **group** in their place. The group takes id, name, lock, `transform`, opacity, blend mode, isolation and `display`; every text takes the rest, also the clip path or mask. At the top of the file the group is a layer. A list in `rotate` is shared out: each text gets the numbers of its letters.

### Anchor and direction

`direction: rtl` turns the anchor round: `start` becomes `end` and `end` becomes `start`; `middle` stays. The letters stay in the order of the file. The anchor of a line is that of its first letters, with the `text-anchor` and the `direction` that hold there; one said on a tspan in the middle of a line does nothing.

Where the **text itself** has `direction: rtl`, own or inherited, the spaces at the edges of its lines change sides. For each line that has letters, with its anchor as the eye sees it:

- the spaces at its end go to its front if it is the last line or its anchor is `start` or `middle`; else they are lost;
- the spaces at its front go to its end if its anchor is `middle` or `end`; else they are lost;
- kept spaces change sides always;
- empty pieces at both edges go, also those that lost their last space. The spaces join the piece that is now first or last.

*Example.* `<text direction="rtl" xml:space="preserve">a b  </text>` has the content `␣␣a b`.

### Baselines

A named baseline is turned into a distance of the size: how far the baseline lies below the point the file names.

| name | × size |
|---|---|
| `middle` | 0.27 |
| `central` | 0.35 |
| `mathematical` | 0.5 |
| `hanging` | 0.75 |
| `before-edge`, `text-before-edge` | 0.9 |
| `after-edge`, `text-after-edge`, `ideographic` | −0.2 |
| anything else | 0 |

`before-edge` and `after-edge` count in `alignment-baseline` only; as a `dominant-baseline` they are 0.

`dominant-baseline` on the text (or inherited) moves the whole text down by this. A piece with another size, another `dominant-baseline`, or an `alignment-baseline` gets the difference as `baseline_shift`: text's distance − piece's. `alignment-baseline` goes before `dominant-baseline`, but it is not inherited: it holds only for the letters directly in the element that says it, and a tspan inside goes by `dominant-baseline` again. (`inherit` takes the parent's.) `dominant-baseline` holds for everything inside. `auto` on a piece means the text's. `alignment-baseline` on the text itself lowers the letters directly in it by a shift.

*Examples.* `dominant-baseline="middle"`: y 23.64 for 20.4. `dominant-baseline="central"` with a tspan of twice the size: y 24.6, and the piece has −4.2.

### Rotation

`rotate` on the text stays a string, list or not. On a tspan the numbers go to its letters after folding, spaces included, and letters beyond the list keep the last number. A stretch that begins where the list still has several numbers left is parted into a piece for each letter; one that only gets the last number stays whole. A tspan in a tspan with its own list uses its own, while the outer list counts on. An empty piece takes the first number. A list that cannot be read is nothing on a tspan.

*Examples.* `rotate="10 20"` on a tspan with `abc` gives pieces with 10, 20, 20; `rotate="10"` one piece. `<tspan rotate="1 2 3">a<tspan rotate="9">bc</tspan>de</tspan>` gives `a` 1, `bc` 9, `de` 3.

### Paint, opacity and hidden parts

- If all pieces with letters have the same fill, it becomes the text's, and they have none of their own; the same for the stroke, each for itself. A piece of spaces only, whose paint differs, then keeps its own. Paints are compared by the words the file uses: `black` and `rgb(0,0,0)` differ, but `none` is `none` whatever opacity stands beside it. If the text is underlined, overlined or struck, nothing is lifted.
- A stroke of a piece that differs only in words and not in value from the text's is null; a fill stays.
- A piece that differs has a full `fill` or `stroke` of its own.
- `opacity` on a tspan is lost (LEFT_OUT.md), unless it is 0: then the letters are hidden.
- Hidden letters (`visibility`, opacity 0) stay as pieces with fill `none`, and with stroke `none` if the text has a stroke. If the text has a decoration, it moves to the pieces that are seen. If all letters are hidden, the text is `invisible` and keeps its paint.
- A tspan with `display: none` is not read.
- `paint-order` with the stroke first, where there are both a fill and a stroke, gives a group of two copies, undermost the strokes, topmost the fills, as for shapes (SVG_READING.md, *paint-order*). The group takes id, name, lock, transform, opacity, blending, `display`, clip path and mask. It counts only if all letters shown agree on it.

### Decoration

Decorations add up from the outside in, those of groups included: `line-through` in an underlined text gives the piece both. `none` on a tspan takes nothing away. The words are `underline`, `overline`, `line-through`, and `blink`, which is kept though nothing blinks; colour, style and thickness are lost.

### Area text

`inline-size` with a number and `px` in the text's **own style attribute** makes an area text of that `width`. The `height` is `jas:box-height` in px if that is above 0; else the letters are counted: lines = characters · size · 0.6 ÷ width, rounded up, at least 1; height = lines · 1.2 · size. The attribute `width` does nothing, nor does `jas:box-height` alone.

*Example.* 33 characters of 12 pt in 80 px: 33 · 12 · 0.6 ÷ 60 = 3.96, so 4 lines and a height of 57.6; 34 characters make 5 lines and 72.

### Text on a path

**The path** is the attribute `path`, else that of the `path` element that `href` names, with that element's own `transform` applied. Other shapes, missing ids and missing paths give an empty `d`. `side="right"` turns the path round.

If `path` cannot be read, `href` is tried; if it is empty, not.

**`start_offset`** is a part of the length, 0 to 1, but not held to it: from a percentage directly, from a length by dividing by the path's length. If the named path has a `pathLength`, a length is divided by that; with a `pathLength` of 0 a text with such a length vanishes. An `x` on the text and a `dx` before the first letter are added: `<text x="10" dx="5">` on a path of 100 px starts at 0.15. An `x` on the tspan with the first letters takes the place of the text's, and empty or blank pieces before it go. A later `x`, and any `y`, do nothing; `dy` becomes a `baseline_shift` as in a line, and adds up along the path.

The looks of the `textPath` are the text's. The spaces are folded as elsewhere. Its `baseline-shift`, and that of an `a` around it, are added to the text's and written in `pt`; a percentage of the text's own goes by the size of the `textPath` then. A named baseline of the `textPath` or the text (*Baselines*) cannot move a path, so it goes there too, as −distance · size: with `dominant-baseline="middle"` and 12 pt the `baseline_shift` is `-3.24pt`. If nothing of this is there, the text's own string stays as it is.

**Beside other words.** A `textPath` whose path is empty or that has no letters is dropped if something else has letters. If other words or a second `textPath` remain, the result is a group as above, with a text for each. The `x`, `dx` and `dy` of the text go to whichever comes first.

Words behind a `textPath` that say no `x` start at the path's end, after its `transform` and `side`; that of a closed path is its start. Their anchor is `start` whatever the file says, and a `dx` or `dy` at their beginning is ignored unless a `y` stands with it. With an `x` but no `y` they lie on the baseline the text itself has reached, not on the path. The space before a `textPath` stays. The `direction` of the text does not move the spaces of the line that begins at the path's end.

*Example.* `<text x="5" y="9">pre <textPath path="M0,0 H100">on path</textPath> after</text>`: a group of the text `pre␣` at 3.75, −2.85; a text on the path; the text `␣after` at 75, −9.6.

## How a text is written

First the common rules of SVG_WRITING.md hold: numbers, colours, fill and stroke always said, id, name, transform and the rest.

### The element

```
<text x="13.3333" y="39.4667" font-family="Helvetica" font-size="16" fill="rgb(0,0,0)" stroke="none">Hello</text>
```

is a point text at 10, 20 with 12 pt. `y` is (top + 0.8 · size) in pixels.

- `font-family` and `font-size` always. A family whose name could not stand bare in CSS, such as `Font 9`, is put in single quotes (in double quotes if it holds a single one), with `\` before a quote or a `\` in it.
- `font-weight` and `font-style` if not `normal`, `text-decoration` if not empty, words parted by a space; `text-anchor` if not `start`.
- `font-variant`, `baseline-shift`, `line-height`, `letter-spacing`, `xml:lang`, `rotate`, `horizontal-scale`, `vertical-scale`, `jas:aa-mode`, `jas:kerning-mode`: the string of the field as it is, if there is one.
- `style`: for an area text (width and height above 0) `inline-size: 106.6667px; white-space: pre-wrap;`, and then `jas:box-height` in px; `text-transform: uppercase;` if there is one. The blend mode is joined to it.
- `xml:space="preserve"` if the text has more than one piece or a piece with attributes, if its lines are placed, or if the content begins or ends with a space, has two in a row, or a tab or line end. Writing it always is right.

**A text on a path** has no `x`, `y`:

```
<text fill="rgb(0,0,0)" stroke="none" font-family="Helvetica" font-size="16"><textPath
  path="M0,0 C40,0 80,26.6667 133.3333,26.6667" startOffset="25%">along the way</textPath></text>
```

`startOffset` is `start_offset` · 100 with four decimals and `%`, left out when 0. `xml:space` stands on the `textPath`.

### Pieces

One piece without attributes is written as bare content. Otherwise each piece is a `tspan`, also an empty one, side by side, with the attributes of the table in *Reading a text of jas's own*, numbers with four decimals at most. Besides:

- A `fill` of opacity 1 says `fill-opacity="1"` if the text's fill is translucent.
- A `stroke` says its colour, width and mitre limit as always. Where the text's stroke has something that the piece's has not, the plain value must be said, since the piece would take it over: `stroke-linecap="butt"`, `stroke-linejoin="miter"`, `stroke-opacity="1"`, `stroke-dasharray="none"`, `stroke-dashoffset="0"`, `jas:stroke-align="center"`, `data-jas-dash-align-anchors="false"`. Arrowheads are not written.
- A piece with `jas_script` `super` or `sub` and no `baseline_shift` also says `baseline-shift="super"` or `"sub"`, so that other programs raise or lower its letters, though at their full size. With a `baseline_shift` the number stands there alone.
- An empty decoration is `text-decoration="none"`; an empty `text_transform` is written `none`.
- **If the text has a decoration and some piece has one of its own**, the `text` does not say it, since SVG would draw it through every piece. Instead each row of neighbouring pieces without their own stands in `<tspan text-decoration="underline">…</tspan>`. If every piece has one of its own, the `text` says its decoration as `jas:text-decoration="underline"`, which only jas reads.

*Example.* An underlined text with the pieces `a` (no decoration, that is an empty list) and `b` (null): `<tspan text-decoration="none">a</tspan><tspan text-decoration="underline"><tspan>b</tspan></tspan>`.

### Placed lines

SVG has no line ends and other programs do not wrap. So that they draw the lines where jas does, a text of several lines says each line's place. **This is only for others**: the same text without places, and without `jas:lines`, opens as the same document.

It is done for an area text, a text with paragraph marker pieces, and one with a line end in it, if it has more than one line or its only line does not begin at the text's `x`. The text gets `jas:lines="placed"`, and inside the text or inside its pieces

- the letters of each line, as TEXT_LAYOUT.md lays them out, stand in `<tspan x="…" y="…">`, the place of the line's first letter on its baseline;
- line ends stand in `<tspan display="none">&#10;</tspan>`, several in a row in one. A line that only wrapped has none; the space at which it wrapped stays at its end.

```
<text x="13.3333" y="39.4667" … xml:space="preserve" jas:lines="placed"><tspan x="13.3333" y="39.4667">two</tspan><tspan
  display="none">&#10;&#10;</tspan><tspan x="13.3333" y="77.8667">lines</tspan></text>
```

**Reading.** With the attribute `jas:lines`, whatever its value, every tspan that has no other attributes than `x`, `y` and `display` is taken away and its words stay, the hidden line ends too. Other tspans lose `x` and `y`. White space with a line end in it that stands outside such places is an editor's layout and goes. If the attribute is gone but the places are left, the text is read as another program's; a tspan that only says `display="none"` and holds nothing but line ends is then still read as these line ends.

### What a text loses

| in the document | after saving and opening |
|---|---|
| `dx`, `style_name`, `text_rendering`, `jas_no_break`, `jas_fractional_widths` of the text itself (not of a piece) | null |
| a gradient | null |
| arrowheads on the stroke of a piece | none |
| a piece's stroke equal to the text's | null |
| an order of decoration words | sorted |
| `text_transform` empty on a piece | `none` |
| `line_height` or `letter_spacing` of the text in another unit than pt and em, such as `1.5` or `2px` | turned into `18pt`, `0.125em`; and the whole text is then read as another program's |
| an empty `font_family` | `sans-serif` |
| an area text without width or height | a point text |
