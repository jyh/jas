# What is left out when a file is opened

An SVG file can hold more than a jas document can. This page says, for each of the 26 names of the notice, exactly when jas reports it, and when the notice is shown. It leans on SVG_READING.md and SVG_TEXT.md, which say what is read instead, and on CSS.md for style sheets and valid values.

The notice never changes the document. It is worked out from the file alone, by the rules below, and they are not always the same as what reading did: a few things are reported that would not have been seen, and some losses are never reported (*What is not reported*).

## The names and their order

The notice has each name at most once, always in this order:

| name | words in the notice |
|---|---|
| `image` | images |
| `clip_path` | clipping paths |
| `mask` | masks |
| `filter` | filters |
| `pattern` | patterns |
| `marker` | markers |
| `foreign_object` | embedded objects |
| `animation` | animations |
| `deep_groups` | deeply nested groups |
| `external_stylesheet` | external stylesheets |
| `word_spacing` | word spacing |
| `text_places` | custom letter positions |
| `text_length` | fitted text lengths |
| `vertical_text` | vertical text |
| `letter_order` | reordered text |
| `blending` | blending |
| `paint_order` | text paint order |
| `text_line_style` | text line styles |
| `long_dash_list` | long dash patterns |
| `motion_path` | motion paths |
| `text_features` | extra text features |
| `css_box` | CSS box styles |
| `use_cycle` | copies that lead back to themselves |
| `text_gradient` | gradients on text |
| `unused_symbol` | unused symbols |
| `missing_original` | copies whose original is missing |

## When the notice is shown

In the app, after File > Open has read a file and opened its tab, the dialog `open_unread_notice` (title "Some Parts Were Left Out") opens if there is a name to report. It is shown once for each opening, and not after Revert, Paste, or when a session is restored. Its parameters are the 26 names, each true or false, and `can_overwrite`. On the web `can_overwrite` is false, because saving downloads a new file; so the line "If you save over it, they will be gone." is hidden there. The words are joined as "images", "images and masks", "images, masks and filters". The only button is OK.

A file that is refused (SVG_READING.md, *When a file is refused*) opens no tab and shows `open_refused_notice` with the file's name instead.

## What is looked at

The search begins when the style sheets have been applied and groups that are too deep have been opened. Then it goes through the file from the root.

- **Not entered:** `defs`, `symbol`, `clipPath`, `mask`, `filter`, `pattern`, `marker`, `metadata`, `title`, `desc`, `style`, `script` and `sodipodi:namedview`, wherever they stand. What nobody uses is not reported, with one exception (*Gradients on texts, unused symbols, copies of nothing*).
- **Entered through a `use`:** the target of its address, whatever it is. It inherits from the place of the `use`.
- **Entered through a `mask` attribute:** the mask that the first entry names, once, as if it stood alone, so that nothing in it counts as hidden because the masked element is; only word spacing is inherited, from the masked element. But not a mask that jas has saved (SVG_WRITING.md, *Masks*).
- What only a clip path, a pattern or a marker holds is never looked at.
- Conditions such as `systemLanguage` and the choice of a `switch` are not looked at: every child counts.
- An id belongs to the first element that has it. Words are compared without regard to capitals, but the names of animations and ids exactly.
- Elements go by their name alone; the namespace is not looked at. The children of an unknown element are searched too.

"**Shown**" below means: neither the element nor anything above it has `display: none` or an opacity of 0 or less. "**Seen**" means shown, and not `visibility: hidden` or `collapse`.

After ten times as many steps as the file has elements (at least 64) the search stops, and what it has found stands.

## Pictures and effects

These six count **even when hidden**; only the last sentence of `clip_path` and of `mask` asks more.

| name | reported when |
|---|---|
| `image` | an `image` element is there, even an empty one |
| `foreign_object` | a `foreignObject`, `video` or `audio` is there. `iframe`, `canvas` and other foreign names are not reported |
| `animation` | an `animate`, `animateTransform`, `animateMotion` or `set` is there; or a seen element names an animation (below) |
| `pattern` | a `fill` or `stroke` names a `pattern` of the file (not one in another file), also on a group; with or without a second paint |
| `marker` | `marker`, `marker-start`, `marker-mid` or `marker-end` names a `marker` of the file, or something in another file, on any element |
| `filter` | `filter` names a `filter` of the file, or something in another file; or it uses a function: `blur` (only with a length, or 0), `brightness`, `contrast`, `drop-shadow`, `grayscale`, `hue-rotate`, `invert`, `opacity`, `saturate`, `sepia`, whatever stands in the brackets of these others. One such entry in a list is enough. Also when groups were opened and one lost its filter |

An address whose id does not exist is not reported, nor is a wrong value.

**Animation by style:** a seen element has an `animation-name`, or an `animation` with a word, that is the name of an `@keyframes` rule in the file. The name may stand in quotes, and one of several is enough. Without that rule, or with `none`, nothing is reported. Transitions are not.

**`clip_path`:** a seen element has a valid `clip-path` that is not an address: a basic shape such as `circle(5px)`, whatever stands in its brackets, or a box such as `border-box`. A `clip-path` with an address is read, or finds nothing; it is not reported. Also reported when groups were opened and one could not hand its clip path to a lone child (SVG_READING.md, *Too deep*).

**`mask`:** any of these:

- `mask-image` has an effect, even on a hidden element;
- `mask` has no address of an id in its first entry but has an effect, or an entry after the first has one;
- `-webkit-mask` or `-webkit-mask-image` has an effect, on a seen element, unless a `mask` or `mask-image` in a style, `none` too, comes after it or is stronger;
- inside a mask that is entered, a `text`, `tspan` or `textPath` says itself a gradient as fill or stroke; one that it inherits from a group is not reported;
- groups were opened and one lost its mask.

"Has an effect" means: it names a `mask` of the file, something in another file, or a CSS picture (`linear-gradient(…)` and the other gradients, `image-set`, `cross-fade`, `element`). So `mask="url(#nope)"` is not reported and `mask="url(a.svg#q)"` is.

*Examples.* A pattern that holds an image and fills a rect: `pattern` alone. `<symbol id="i"><image/></symbol>`: nothing; with `<use href="#i"/>`: `image`.

## Structure and style sheets

**`deep_groups`:** a branch had more than 64 elements inside one another and was opened (SVG_READING.md, *Too deep*). Every element around a container counts as a level, also a `defs`, `symbol`, `clipPath`, `mask` or one of an unknown name. So straight under the root 64 groups are fine and 65 are reported; in a `defs` 63 and 64; in a `symbol` in that `defs` 62 and 63. Depth that arises only because a `use` was opened is not reported.

**`external_stylesheet`:** a `style` element, also one inside `defs`, has an `@import` that stands before all rules, has any address but an empty one or `data:…`, and whose conditions hold: without conditions, `screen`, or a `supports(…)` that is true. Not reported: `@import … print`, an `@import` behind a rule, the processing instruction `xml-stylesheet`, a `link` element.

## Copies that lead back to themselves

**`use_cycle`:** a `use` that the search reaches leads back to itself: straight, through other copies, or by naming something that it stands in. Such a copy has no end and is left out (SVG_READING.md, *A use that is opened*). It counts even when hidden. It is looked for among the children of the drawing and in what a `use` names, also in `defs` or a `symbol`; not in a mask, a clip path, a pattern or a marker, even a used one, and not where nothing leads.

*Examples.* `<use id="a" href="#b"/><use id="b" href="#a"/>`: reported; the same two in `defs`: not, unless a third `use` names one of them. `<g id="g"><rect/><use href="#g" x="20"/></g>`: reported, although a copy of the rect is made.

## Gradients on texts, unused symbols, copies of nothing

**`text_gradient`:** letters of a `text`, `tspan`, `textPath` or an `a` in one have a gradient as `fill` or `stroke`, their own or inherited. Only the colour and opacity of its first stop are kept (SVG_TEXT.md), so a gradient whose stops all say the same colour and opacity loses nothing and is not reported. The words are compared, without regard to capitals: `red` and `#f00` count as two. One without stops has those of the gradient that it names. Hidden letters count too. In a mask a gradient that a `text`, `tspan` or `textPath` says itself is reported as `mask` instead.

**`unused_symbol`:** the file holds a `symbol`, anywhere, that no `use` in the file names, wherever that `use` stands. It is dropped. One that holds nothing, or only a `title`, a gradient or the like, is not reported; an empty `g` in it is enough.

**`missing_original`:** a `use` that the search reaches, also a hidden one, names an id that the file does not have: the copy stays and draws nothing (SVG_READING.md, *A use that stays live*). A `use` without an address is not reported.

*Examples.* `<text fill="url(#g)">Abc</text>` with a gradient from red to blue: reported; with one of a single stop: not. `<symbol id="s"><rect/></symbol>` and nothing else: reported; with `<use href="#s"/>`: not. `<use href="#gone"/>`: reported, but not in `defs`.

## Blending

`blending` is reported for a shown element when

1. `mix-blend-mode` is `plus-lighter`; or it is any mode but `normal` on a `tspan`;
2. an element `g`, `a`, `switch`, `svg`, `use` or `symbol`, not the root, has `isolation: isolate` and no blend mode of its own, and something in it blends. A group that jas saved with `jas:isolated-blending="true"` does not count;
3. the same, when instead of isolation its `clip-path` or `mask` is an address that finds nothing, also one in another file. A browser isolates such a group. A group with the attribute `jas:mask` does not count;
4. letters in a `tspan`, `a` or `textPath` whose opacity is above 0 and below 1 are seen and have a fill or a stroke. Spaces count only if they are underlined or the like.

"Something in it blends" is a descendant, also through a `use`, that is shown and has a mode other than `normal`. `isolation: inherit` takes the word of the parent, so a group inside an isolated one is then isolated too.

*Examples.* `<g style="isolation:isolate">` around a rect with `multiply`: reported. The same with a mode on the group, or with a rect that does not blend: not. `multiply` on a rect alone is read and not reported. `opacity` on the whole `text` is read.

## Lines

**`long_dash_list`:** a seen shape, or a seen letter that is no space, has a stroke with a width above 0 and a list of more than six dashes that jas cannot shorten. A list whose numbers repeat with a period of six or fewer is read whole: `1 2 1 2 1 2 1 2` is not reported, `1 2 3 4 5 6 7 8` is. The list may be inherited. Such a list of an odd length is doubled first, so `1 2 1 2 1 2 1` is reported. A list of zeros is no list.

**`motion_path`:** a seen element that has something drawn in it has an `offset-path` or `offset` in its style with one of the functions `path`, `ray`, `circle`, `ellipse`, `inset`, `polygon`, `rect`, `xywh`, `shape`, an address (also one that finds nothing), or a box word. `offset-distance` alone is nothing.

## CSS boxes

`css_box` is reported for three things.

1. **The root**, seen, has a box that shows: a `background-image`; a `background` or `background-color` that is neither wholly transparent nor opaque white (a translucent white is reported); a `border` on any side with a style other than `none` and `hidden` and a width that is not 0, whatever its colour (`border: solid` and `border-style: solid` are enough, `border-width` or `border: 1px red` alone are nothing); a `padding` above 0; a `box-shadow`. A background or border on any other element is nothing in SVG and is not reported.
2. **An outline** on any seen element with something drawn in it: a style (`solid`, `auto`, …), and neither the width 0 nor a transparent colour. `outline-style` and the like count after `outline`, if they stand behind it.
3. **`shape-rendering`** `crispEdges` or `optimizeSpeed`, own or inherited, on a seen shape with something drawn in it that has a fill, or a stroke with a width above 0. A `line` counts by its fill too, though none is seen, and a paint of opacity 0 counts. On a text it is nothing.

"Something drawn in it": a rect with width and height above 0, a circle or an ellipse with radii above 0; for a `g`, `a` or `switch`, a child of which this is true and that is not `display: none`; every other element whatever it holds, such as a `path` or `line` without attributes, an empty `text`, a `use`, or an `image` of width 0. A missing size is 0, but one that cannot be read, such as `width="abc"`, counts as above 0; an ellipse with one radius has the other from it. An empty root counts as drawn.

## Texts

These go by the letters that are left after white space has been folded, as in SVG_TEXT.md. A text that is not shown is not asked, except for word spacing. A **visible letter** is one that is seen and has a font size other than 0. A "letter" here is any character but a space, tab or line end. A **turned** line is one whose anchor is `middle` or `end`, or whose `direction` is `rtl`; what counts is the element in question, the letter in question and the first letter of the line, and one of them is enough.

**`word_spacing`:** a `word-spacing` other than 0 (own or inherited; `normal` is 0, any `calc()` counts as not 0) applies to a stretch of words with a space, tab, line end or no-break space in it. It counts **even if the text or the tspan is hidden or has `display: none`**. Here nothing is folded: only when a `text` holds no element are the spaces at its edges left out. So ` ab ` alone in a `text` is not reported, but `a<tspan word-spacing="3"> b</tspan>` is, and so are the line ends between the tspans of a text with word spacing. `unset`, `revert` and a value that cannot be read leave what the parent has.

**`text_places`:** jas reads one place for each `text` and `tspan`. Reported is a place that it does not read and that moves something visible. "Moves something" means: from that letter to the next that has a new place there is a visible letter. (A visible space counts if it is underlined or the like, or if the line has a visible letter and is turned.)

- **A second or later number** in the lists `x`, `y`, `dx`, `dy` of a `text` or `tspan`, if the element has a character for it and no inner tspan says its own. The numbers go to the characters that are left after folding, one each, Unicode code point by code point; spaces count, and so do the letters of inner tspans, whose own lists win for their letters. `x`: always. `dx`, `dy`: if the number is not 0. `y`: if it differs from the `y` in force, or a `dy` other than 0 came between, or the line is turned; two values in different units differ, but `40` and `40px` are the same. In a `textPath` a `y` list is nothing. A number for a combining accent (below) is nothing in `x` and `y`; in `dx` and `dy` it counts if a visible letter follows before the next new place.
- **`dx`** other than 0 on a tspan that does not begin a line. The first letter of the text and a tspan with `x` begin one. In a text of jas's own (SVG_TEXT.md) a single `dx` in em is read and not reported.

  > **Not so yet (bug 65).** In a text of jas's own with several lines or a box, or on a path, it is reported, though it is read.
- **`y`** without `x` on a tspan inside a turned line: a browser begins a new line there, jas does not.
- **`x`** on a tspan in a `textPath` behind other letters of that path.

The numbers of a list are parted by white space or commas, and their units are none or `px`, `pt`, `pc`, `mm`, `cm`, `in`, `q`, `em`, `ex`, `rem`, `ch`, `%`, `vw`, `vh`, `vmin`, `vmax`. A list with anything else in it counts as empty, also with a `calc()` or a comma too many. `rotate` is read and never reported. `dy` and `y` with one number are read.

Combining accents are here U+0300–036F, 0483–0489, 0591–05BD, 05BF, 05C1–05C2, 05C4–05C5, 05C7, 0610–061A, 064B–065F, 0670, 06D6–06DC, 06DF–06E4, 06E7–06E8, 06EA–06ED, 1AB0–1AFF, 1DC0–1DFF, 20D0–20FF and FE20–FE2F; signs of other scripts and joiners are letters.

| in `<text x="10" y="40">` | reported |
|---|---|
| `x="10 20"` with `ab`; with `a` | yes; no |
| `y="40 40"`, `y="40 50"` with `ab` | no; yes |
| `dx="3 0"`, `dx="0 3"` with `ab` | no; yes |
| `x="10 20 30"` with `e` and an accent; the same and `f` | no; yes |
| `dx="0 1"` with `<tspan dx="0">ab</tspan>`; with `<tspan dx="0 0">ab</tspan>` | yes; no |
| `a<tspan dx="3">b</tspan>` | yes |
| `<tspan dx="3">b</tspan>`, `a<tspan x="50" dx="3">b</tspan>`, `a<tspan dx="3"> </tspan>` | no |
| `a<tspan y="3">b</tspan>`; the same with `text-anchor="middle"` | no; yes |

**`text_length`:** a `text`, `tspan` or `textPath` has a `textLength` above 0 and at least one visible letter, and

- `lengthAdjust` is `spacingAndGlyphs`; or
- it has two characters or more, so that the space between them would change. If only its first character is a visible letter, something visible in it must be underlined or the like, or the element anchored other than at its start or from right to left.

A stretch without visible letters is reported too, under the same two conditions, when other letters would move: when a visible letter follows in the line of its last character, or when one stands before it in the line of its first and that line is turned. A `calc()` in `textLength` counts as nothing, and so does a `textLength` on an `a`.

**`vertical_text`:** a visible letter stands under a `writing-mode` of `vertical-rl`, `vertical-lr`, `sideways-rl`, `sideways-lr`, `tb` or `tb-rl`, own or inherited, also as `-webkit-writing-mode`, and also when only a tspan says it. A tspan inside a vertical text cannot turn it back.

**`letter_order`:** jas keeps letters in the order of the file and does not mix directions. Reported when, in one line (from one `x` to the next),

- a visible letter has `direction: rtl`, and the line has both letters of a script written from right to left and Latin or other left-to-right letters or digits; or it has either and begins or ends with a neutral sign such as a full stop;
- `unicode-bidi` is `bidi-override` or `isolate-override` over at least two characters, with a visible letter: with `rtl` always, with `ltr` only if one of them is of a right-to-left script.

Accents and hidden letters are passed over in the first of these. The digits 0–9 count as left-to-right, digits of another script like its letters (`٠` as right-to-left); signs, spaces and raised digits such as `²` are neutral. `unicode-bidi` is not inherited from a group. Inside a tspan or `a` it holds on, until one says `embed`, `isolate` or `plaintext`, which end it; `normal` does not. With `unicode-bidi: plaintext` the first strong letter of the line decides instead of `direction`. Not reported: `ab` with `rtl`, a pure Hebrew or Arabic word with `rtl`, or a mixed line without `direction`.

**`paint_order`:** `paint-order` with the stroke first is read for a whole text, by two copies, so it is reported only when

- some visible letters have the stroke first and others not, and a letter that differs from the text itself in this has both a fill and a stroke; or
- all have the stroke first, there are fills and strokes, and a visible letter is struck through.

On shapes it is always read.

**`text_line_style`:** a visible letter has a decoration line whose style is `double`, `dotted`, `dashed` or `wavy`, or whose thickness is other than `auto` (also `0` and `from-font`). The style or thickness must be said by the element that says the line, or be passed on to it with `inherit`; it then holds for all letters inside. `text-decoration-style` on a tspan in a text that is underlined is nothing. The colour of the line is lost without a word.

**`text_features`:** a visible letter with a fill or a stroke has one of these, own or inherited. `initial`, `unset` and `revert` switch it off.

| property | reported |
|---|---|
| `text-shadow`, `font-feature-settings`, `font-variation-settings`, `font-variant-numeric`, `-east-asian`, `-position`, `-alternates`, `-emoji`, `font-size-adjust` | any value but `none` or `normal` |
| `font-variant-ligatures` | any value but `normal` and `common-ligatures` |
| `font-stretch`, `font-width` | a word other than `normal`, or a percentage other than 100 |
| `font-variant` | `none`, `all-small-caps`, `petite-caps`, `all-petite-caps`, `unicase`, `titling-caps`; not `small-caps`, and not words that jas does not take, such as `oldstyle-nums` |
| `font-variant-caps` | the same words without `none` |
| `font-kerning`, `font-synthesis-weight`, `-style`, `-small-caps`, `-position` | `none` |
| `font-synthesis` | `none`, or a list without both `weight` and `style` |
| `-webkit-text-security` | `disc`, `circle`, `square` |

## By style only

Some properties count only when a `style` attribute or a style sheet says them, not as attributes: `-webkit-mask`, `offset-path`, `offset`, everything of `outline`, `animation`, `background`, `border`, `padding` and `box-shadow`, `text-shadow`, `font-width`, `font-kerning`, `font-synthesis`, `-webkit-text-security`, `-webkit-writing-mode`, `text-decoration-style` and `-thickness`, `isolation`, `mix-blend-mode`, and all `font-…-settings` and `font-variant-…` properties. `<text font-kerning="none">` is not reported. As attributes, too, count `font-variant`, `font-stretch`, `font-size-adjust`, `word-spacing`, `writing-mode`, `unicode-bidi`, `direction`, `shape-rendering`, `filter`, `mask`, `mask-image`, `clip-path` and `paint-order`. A stretch named in the short `font` property is not reported.

## What is not reported

These are lost, changed or guessed without a notice:

- links, `tref`, unknown elements, `link` and `xml-stylesheet`;
- addresses that find nothing (but for that of a `use`, above), a `use` of another file, invalid values, imported sheets whose condition does not hold;
- things only a clip path, a pattern or a marker holds, for example an `image` in a `clipPath`;
- `vector-effect`, `text-rendering` on a text, `backdrop-filter`, `transition`, transforms in three dimensions, `margin`, `hyphens`, `text-indent`, `text-emphasis`, `text-underline-offset`, `glyph-orientation-vertical`;
- isolation and blend words on elements where they have no effect.

A file that jas has written itself reports nothing, unless a text in it holds something that jas keeps but does not draw, such as `font-variant="all-small-caps"`, or a reference in it leads back to itself or has lost its original.
