# When the notice on opening names a part

> **History.** What jas does is now written in [specification/LEFT_OUT.md](specification/LEFT_OUT.md). Where the two disagree, that page is right.

The dialog `open_unread_notice` says what was left out of an opened SVG.
The answer (`left_out`) holds the keys, such as `word_spacing`, each
once, in the order of the `params` in the dialog's YAML, which is the
order below. The words ("word spacing") are only what the person reads.
The scan reads the file with its style rules applied, not the drawing
that was made from it.

## Where the scan looks

- It walks from the root through all children, in a `<switch>` also
  through those that are not chosen.
- It does not go into `<defs>`, `<symbol>`, `<clipPath>`, `<mask>`,
  `<filter>`, `<pattern>`, `<marker>`, `<metadata>`, `<title>`, `<desc>`,
  `<style>` or `<script>`. What stands there unused is not named; what
  stands in a pattern, a marker or a clip path is not named even when
  it is used. Two names do not go by this and count in `<defs>` too:
  `deep_groups` and `external_stylesheet`.
- A `<use>` leads to its element, a `<symbol>` too, which is walked as a
  child of the `<use>`: it inherits from it and is hidden with it. A
  link to nothing or to another file leads nowhere.
- A `mask` that names a `<mask>` of the file leads into it. There the
  walk starts anew: only the word spacing is inherited, and nothing is
  hidden, even where the masked shape is.

## Which value counts

- The winner of the cascade alone: `!important`, then `style`, then a
  style rule, then the attribute. An invalid value says nothing.
- These are inherited, from `<svg>`, `<g>`, `<a>`, `<use>`, `<text>` and
  `<tspan>`, so the attributes of the `<text>` alone are not enough:
  `word-spacing`, `writing-mode`, `direction`, `text-anchor`,
  `paint-order`, `fill`, `stroke`, `stroke-width`, `stroke-dasharray`,
  `shape-rendering`, `visibility`, `font-size` and the text features. A
  text line covers all that is in the element that says it.
- All others count only on the element that says them (`x`, `y`, `dx`,
  `dy`, `textLength`, `clip-path`, `mask`, `filter`, `outline`,
  `offset-path`, `animation`, `mix-blend-mode`, `isolation`), and a
  `<g>` that says one is such an element.
- These count only in CSS, not as XML attributes: `mix-blend-mode`,
  `isolation`, `text-decoration-style` and `-thickness`, `outline`,
  `background`, `border`, `padding`, `box-shadow`, `offset`,
  `offset-path`, `animation`, `text-shadow`, `font-kerning`,
  `font-feature-settings`, `font-variation-settings`, the
  `font-variant-*` and `font-synthesis*` names, and all `-webkit-*`.

## What is hidden

**Named even where nothing is seen:** `image`, `mask` (but for
`-webkit-mask`), `filter`, `pattern`, `marker`, `foreign_object`,
`animation` by an element, `deep_groups`, `external_stylesheet` and
`word_spacing`. Here `display`, `opacity` and `visibility` are not
asked: an `<image>` in a `<g display="none">` is named.

**Named only where it is seen:** all the others. Hidden is what has
`display="none"` or `opacity` 0, itself or on anything round it, or a
`visibility` of `hidden` or `collapse` in force (a child that says
`visible` is seen again). A blend mode or an isolation (`blending`) does
not ask for the visibility. A small opacity, `fill-opacity="0"` and a
place off the page hide nothing.

- **A seen letter** is not hidden, by the text or by a `<tspan>`, `<a>`
  or `<textPath>` round it; its `font-size` is not 0; it is no blank.
  Letters are counted after the blanks have fallen together, without
  those at the start and the end of the text.
- **A painted letter** is a seen one with a fill, or with a stroke wider
  than 0. `none` and `transparent` are no paint; no `fill` is black.
- **An element has a box** if it is a `<rect>` with a width and a height
  above 0, a `<circle>` or `<ellipse>` with a radius above 0, any other
  shape, a text, an image or a `<use>`, or a group with one of these in
  it that is not `display="none"`.

## The 26 names

**`image`.** An `<image>`, with a link or without.

**`clip_path`.** A seen element, a text or a group too, whose
`clip-path` is a basic shape (`circle()`, `ellipse()`, `inset()`,
`polygon()`, `path()`, `rect()`, `xywh()`, `shape()`) or a box word
(`fill-box`). Not named for a `url()`: a `<clipPath>` is read, and a
link to nothing clips nothing. See also `deep_groups`.

**`mask`.** `mask="url(#veil)"` is read and not named, and neither is
`none` or a `#` link to nothing. Named are:

- a `mask` or `mask-image` with a CSS image (a gradient, `image-set()`)
  or a `url()` of another file, and `mask-image: url(#veil)`;
- a `mask` with a second layer that is one of these or a `<mask>` that
  is there;
- on a seen element, `-webkit-mask` or `-webkit-mask-image` with any of
  these, `url(#veil)` too. A `mask` or `mask-image` that comes after it in
  the cascade replaces it, `none` too;
- a text or a `<tspan>` in a used mask that itself says a gradient as
  `fill` or `stroke`. On a shape there, or on a group round the text,
  the gradient is not named.

**`filter`.** An element, a group or a `<tspan>` whose `filter` names a
`<filter>` that is there, even an empty one, or another file, or has a
filter function. The amount is not weighed: `blur(0px)` and
`brightness(1)` are named. Not named: `none`, a link to nothing or to
what is no filter, `blur(4)` without a unit, `backdrop-filter`.

**`pattern`.** An element whose own `fill` or `stroke` names a
`<pattern>` of the file. A group that says it is enough, even if it is
empty or every child has its own fill. Not named: a link to nothing, to
a gradient or to another file.

**`marker`.** An element with `marker-start`, `marker-mid`, `marker-end`
or `marker` that names a `<marker>` that is there, or another file. A
`<g>` or a `<rect>` that says it counts. Each of the four is looked at
alone: `marker: none` does not take back a `marker-end`. Not named:
`none`, a link to nothing.

**`foreign_object`.** A `<foreignObject>`, `<video>` or `<audio>`. Other
unknown elements (`<iframe>`, `<flowRoot>`) are not named.

**`animation`.** An `<animate>`, `<animateTransform>`, `<animateMotion>`
or `<set>`; in a gradient only if that stands outside `<defs>`. Also a
seen element whose `animation` or `animation-name` holds the name of
`@keyframes` that are in the file, in the same case. Not named: one of
the two without the other, `transition`.

**`deep_groups`.** More than 64 `<g>`, inner `<svg>`, `<switch>` and
`<a>` (not in a text) in one another, in `<defs>` too, and empty ones
too: 64 are kept, 65 are named. The extra ones are opened into their
parent (RELEASE_NOTES.md, 2026-12-19), no more than are needed, and only
in a branch that is too deep. They need not be the deepest ones. First go
those that say nothing but a `transform` attribute or a link, wherever in
the branch they stand, the innermost of them first; then those without
clip, mask, filter, `isolation: isolate` and `class` (an inner `<svg>`
that cuts at its edges counts as a clip), again the innermost first;
last, whatever is still deeper than 64. What an opened group says goes to
its children: a transform is multiplied in front of theirs, an opacity
with theirs, and its paint and font hold for those that say none. So a
faded group of overlapping shapes stays one group as long as enough plain
groups stand round it. One that is opened loses its `id` and its blend
mode (no `blending` is named for it), its `mask` or `filter`, which is named too, and its clip, which is named
`clip_path` unless it can go to a single drawn child that has no
`transform` and no other clip. The cut of an inner `<svg>` is always lost.

**`external_stylesheet`.** A `<style>`, in `<defs>` too, with an
`@import` of a file that is in force: before any rule, and for a screen.
Not named: an `@import` after a rule or for `print`, a `data:` sheet (it
is read), a `<link>`, `@font-face`.

**`word_spacing`.** A `<text>`, `<tspan>`, `<textPath>` or a link in a
text, where the `word-spacing` in force is not 0 or `normal`, and a
blank stands directly in this element, not in a child. A negative value,
a percentage and every `calc()` count; a no-break space is a blank. Only
in a `<text>` with no element in it do the blanks at the start and the
end not count: `<tspan>one </tspan>` is named, and so are line ends
between the `<tspan>`s.

**`text_places`.** The rules are in `TSPAN.md`, *What another program's
letters become*: a later number of a list, a `dx` inside a line, a `y`
without an `x` in a line not anchored at its start. The number must move
something seen: a seen letter, or a blank with a text line, stands at
its place or after it in the same line. On a path, an `x` on a `<tspan>`
that is not the start of the `<textPath>` is named too. Not named:
`rotate`, a single `dy`, a single `x` in a plain text (it starts a
line), a list with an invalid number.

**`text_length`.** A `<text>`, `<tspan>` or `<textPath>` with a
`textLength` above 0 and a seen letter in it, if it holds two letters or
more or says `lengthAdjust="spacingAndGlyphs"`. The length is not
compared with the real one. One letter and a blank after it are named
only with a text line, an anchor other than `start` or `rtl`; blanks
alone, only if seen letters follow in the line. Hidden letters
(`visibility`, `opacity` 0) count as blanks do; letters with
`display="none"` are not there. A fitted part of two characters or
more (or one with `spacingAndGlyphs`) that holds no seen letter is
named if a seen letter follows it in the line, or if one stands before
it and the line is anchored `middle` or `end` or is `rtl`. Characters
that are hidden count for the two; but one seen letter that is the
first of the part, with only hidden ones after it, in a line from left
to right anchored at its start, without a text line and without
`spacingAndGlyphs`, is not named, whatever follows the part. Not
named: a `textLength` on a `<g>` or an `<a>`, `lengthAdjust` alone.

**`vertical_text`.** A seen letter with a `writing-mode` (or
`-webkit-writing-mode`) of `tb`, `tb-rl`, `vertical-rl`, `vertical-lr`,
`sideways-rl` or `sideways-lr`. A `<text>` can turn off what its group
says; a `<tspan>` can turn it on, but not off. Not named: `lr`, `rl`,
`horizontal-tb`, `text-orientation`.

**`letter_order`.** Letters that a browser puts in another order than
the file has them:

- *Override.* `unicode-bidi` is `bidi-override` or `isolate-override`,
  said by the `<text>` or in it (from a `<g>` it does not reach the
  text), over two letters or more, one of them seen. The direction is
  `rtl`; or it is `ltr` and a letter is of a right-to-left script.
  An inner `embed`, `isolate` or `plaintext` takes its letters out of
  the override, and an inner override puts its own in place of it;
  `normal` does neither. Only the letters left are counted: where none
  or one is left, the override names nothing. *Mixed line* is asked
  all the same.
- *Mixed line.* In a line (up to the next `x`) a seen letter has the
  `direction` `rtl`, and the seen letters are of both kinds, right-to-
  left ones and left-to-right ones or digits; or they are of one kind,
  and the first or the last is a sign (`!`, `.`, `(`, `-`). With
  `unicode-bidi: plaintext` the first letter of the line that is no sign
  or digit gives the direction.

Not named: `abc`, `abc, def` or a Hebrew word under `rtl`; both scripts
in one line without `rtl`.

**`blending`.** One of these:

- `mix-blend-mode: plus-lighter` on any element;
- another `mix-blend-mode` but `normal` on a `<tspan>`. On a shape, a
  group or a `<text>` it is read;
- an `opacity` between 0 and 1 on a `<tspan>`, `<a>` or `<textPath>`
  round a painted letter, or round a blank with a text line and a paint.
  That of the `<text>` or a group is read;
- a group, link, `<use>`, `<symbol>` or inner `<svg>` with
  `isolation: isolate`, or with a `clip-path` or `mask` that is a link
  to nothing, if it has no blend mode itself and holds one, at any depth
  or through a `<use>`, on something without `display="none"` or
  `opacity` 0. The isolation is kept (`isolated_blending`) but not
  drawn. Not named on the root, or with
  `jas:isolated-blending="true"`.

**`paint_order`.** Only in texts, never on a shape. An order is
stroke-first when `stroke` comes before `fill` (`stroke`, `markers
stroke`; not `markers`). Named when some seen letters are stroke-first
and others not, and a letter whose order is not that of its `<text>` has
both fill and stroke. Also when all seen letters are stroke-first, with
a fill, a stroke and a `line-through`. Any other text that is
stroke-first as a whole is read.

**`text_line_style`.** A seen letter with an underline, overline or
line-through that is `wavy`, `double`, `dotted` or `dashed`, or has a
thickness other than `auto` (`from-font` and `0` too). Style and
thickness count only on the element that says the line, or if it says
`inherit`. The line reaches all that is inside, from a group too, and
`text-decoration="none"` inside does not take it back. Its colour is not
named.

**`long_dash_list`.** A seen shape or letter with a stroke, whose
`stroke-dasharray` has more than six numbers and does not repeat its
first six or fewer. An odd list, and an odd beginning, is doubled before
they are compared: seven times `3` and `9 5 7 3 9 5 7 3` are not named,
`9 5 7 3 8 4 6` is. Not named: a stroke of width 0, only zeros, an
invalid list.

**`motion_path`.** A seen element with a box, with an `offset-path` or
`offset` that has a path: `path()`, `ray()`, `url()`, a basic shape or a
box word. Not named: `none`, `offset-distance` alone.

**`text_features`.** A painted letter with one of these in force:

- `text-shadow`, `font-size-adjust`, `font-feature-settings`,
  `font-variation-settings`, or `font-variant-` `numeric`, `ligatures`,
  `east-asian`, `position`, `alternates` or `emoji`, with a value other
  than the initial one (`common-ligatures` is initial too);
- `font-stretch` or `font-width` other than `normal` and `100%`;
- `font-kerning: none`; `-webkit-text-security` with a sign;
- `font-variant` or `font-variant-caps` with `all-small-caps`,
  `petite-caps`, `all-petite-caps`, `unicase` or `titling-caps`, or
  `font-variant: none`. `small-caps` is read; other words in the short
  `font-variant` (`oldstyle-nums`) are not named;
- `font-synthesis` without both `weight` and `style`, or
  `font-synthesis-` `weight`, `style`, `small-caps` or `position` with
  `none`.

The initial value takes a feature back, and so do `initial`, `unset` and
`revert`. Not named: a width in the short `font`, `font-palette`,
`hyphens`, `text-emphasis`.

**`css_box`.** One of these:

- a seen shape with a box and a paint, not a text, with
  `shape-rendering` `crispEdges` or `optimizeSpeed`;
- a seen element with a box, a group, a text or the root too, with an
  `outline` that has a line style (needed; `auto` counts), no width of 0
  and no transparent colour;
- the root `<svg>`, seen, with a `background` that has an image or a
  colour other than white and transparent; a `border`, or one side of
  it, with a line style and no width of 0, whatever its colour; a
  `padding` above 0; or a `box-shadow`. On any other element, an inner
  `<svg>` too, these four are not named.

Not named: `margin`, `border-radius`, `text-rendering`,
`shape-rendering="geometricPrecision"`.

**`use_cycle`.** A `<use>` that leads back to itself: straight, through
other copies, or by copying a group that it stands in. It has no end, so
the reader leaves it out. It is looked for where the drawing leads,
through children and copies, not in a mask, a clip path, a pattern, a
marker or a filter; whether it would be seen is not asked.

**`text_gradient`.** Letters of a `<text>`, `<tspan>`, `<textPath>` or an
`<a>` in one whose `fill` or `stroke`, said there or on a group round it,
is a gradient: only its first stop is kept. Not named: a gradient whose
stops all say one colour and opacity in the same words, or that has no
stops; one in a mask (see `mask`). Whether the letters are seen is not
asked.

**`unused_symbol`.** A `<symbol>`, in `<defs>` or not, that no `<use>` of
the file names. Not named: one with nothing in it, or only a title and
the like. An empty `<g>` in it is enough.

**`missing_original`.** A `<use>` of an id that the file does not have.
Not named: one that no drawing leads to (in `<defs>`, in an unused
symbol), one without a link, a link to another file.
