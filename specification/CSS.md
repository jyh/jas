# Styles in a file

This page says which value each property of each element ends up with, out of all the styles that an SVG file carries. It covers attributes, `style`, style sheets, at-rules, selectors, the cascade, variables, the valid values of every property that jas pays heed to, and all colours. What the values then do stands in SVG_READING.md (paint, transforms, lengths, clip paths) and SVG_TEXT.md (texts); what jas reports as not read stands in LEFT_OUT.md.

jas follows the CSS standards as a browser does with a still picture on a light screen: *CSS Syntax 3*, *Selectors 4*, *Cascade 5 and 6*, *Values 4*, *Custom Properties 1*, *Properties and Values 1*, *Media Queries 5*, *Conditional 5*, *Nesting 1*, *Color 4 and 5*. Where this page is silent, the standard holds. In the examples, sheets are shown as CSS; inside a file a `<` or `&` in them must be written `&lt;` and `&amp;`, or the sheet must stand in CDATA.

## Where styles come from

An element can get a property from three places:

1. an **attribute** of that name (`fill="red"`), which gives way to all others;
2. a **rule** in a style sheet;
3. its own **`style`** attribute.

No fault in a style ever refuses a file. It costs the declaration, the rule or the sheet in which it stands, and nothing else.

### Which sheets are read

Every `<style>` element of the file counts, in the order of the file, wherever it stands: before or after what it styles, in `defs`, in a hidden `g`, in an element whose conditions fail, even inside an element of a foreign namespace. It must fulfil three things:

- It is in the namespace of the root, of SVG or of XHTML, and is called `style` letter for letter. `<STYLE>` is no sheet.
- `type` is missing, empty, or exactly `text/css` in any case. `text/css; charset=utf-8`, or `text/css` with blanks round it, switches the sheet off.
- `media` is missing, blank, or a media query that is true (*@media*).

`title` does nothing: sheets with different titles all count. Elements inside a `<style>` are passed over, and the text around them is read as one piece. A sheet left open (a missing `}`) ends at its own end and does not run into the next one.

**Never read:** `<?xml-stylesheet … ?>` instructions, not even with a `data:` address or `#id`, and `<link>` elements.

### @import

`@import "address"` or `@import url(address)`, then optionally and in this order `layer` or `layer(name)`, `supports(…)`, and a media query. The imported rules stand at the place of the `@import`, inside the given layer. The imported sheet has its own `@namespace`s and may import again.

- It counts only while nothing has stood before it but `@charset`, statements such as `@layer a, b;`, and other `@import`s. It is ignored after a valid `@namespace`, after a style rule, and after a block of any at-rule of the standard, even an empty `@layer a{}` or an `@media print{…}`. What is dropped does not stand in its way: a rule with an unknown selector, or the block of an unknown at-rule.
- With `layer(a)`, the layer `a` is mentioned there, and so gets its place among the layers, even if the address is not read. If the condition behind it is false, it is not mentioned.
- Only an address that begins `data:text/css` is read. Parameters after the type are allowed, `;base64` must be the last of them, percent signs are decoded, and an unescaped `#` ends the address. `data:,…` without a type is not read.
- Any other address, relative or `http`, is not fetched. The notice on opening then names an outside sheet (LEFT_OUT.md), but only if the condition behind the address is true: `@import "a.css" print;` is not reported.
- Limits for a whole file: imports 16 deep, 64 imports, 262 144 bytes of imported text. What lies beyond is not read.

*Example.* `@import "data:text/css,rect{fill:red}";` makes every rect red.

## How a sheet is read

Tokens, strings, escapes, comments and recovery are those of *CSS Syntax 3*. What follows says how that comes out where people guess.

**Comments** separate words: `re/**/d` is not `red`. `<!--` and `-->` between rules are skipped. Attributes know no comments: `fill="/**/red"` is invalid, `style="fill:/**/red"` is red.

**Escapes** are decoded in selectors, property names, variable names and values, also in attributes: `f\69 ll:\72 ed` is `fill:red`. An escape that would give a sign, or a digit where a word cannot have one, does not become part of the word. Number 0, surrogates and numbers above 10FFFF give U+FFFD.

**What the end closes.** The end of a sheet, or of a `style`, closes every open string, bracket, comment, block and `url(`. So `style="fill:rgb(255 0 0"` is red.

**A declaration** ends at the next `;` outside brackets and strings. It is dropped alone when it has no colon, an unknown property, or an invalid value; those before and after stand. A line end inside a string without a backslash spoils its declaration, as do white space, a quote or a `(` inside an unquoted `url()`.

**`!important`** may be in any case, with white space on either side of the `!`. Anything else behind a `!` makes the declaration invalid. In an attribute it is always invalid.

**A rule** is dropped whole when one selector of its list is not understood: `rect, :bogus{fill:red}` does nothing. A stray `}` or `;` between rules becomes part of the next rule's selector and so costs that rule, but not the one after it.

**Too deep.** Blocks inside blocks are read 32 deep, the rule's own among them, and brackets of selectors inside one another 16 deep. What is deeper is dropped.

## At-rules

| rule | what it does |
|---|---|
| `@charset`, `@page`, `@font-face`, `@counter-style`, `@font-feature-values` | nothing |
| `@keyframes` | nothing is animated; the values outside it count (LEFT_OUT.md) |
| `@container`, `@starting-style`, `@position-try`, `@view-transition` and every unknown rule | skipped with everything in the block |
| `@import`, `@media`, `@supports`, `@layer`, `@scope`, `@namespace`, `@property` | work, see below |

Inside a style rule `@media`, `@supports`, `@layer` and `@scope` work too; bare declarations directly in the first three belong to the rule around them. `@property`, `@import` and `@namespace` do not work there. In `@media`, `@supports`, `@layer` and `@scope` outside a style rule, `@property` works.

### @media

The same rules hold for the `media` attribute and for the condition of an `@import`.

**The screen** is as wide as the root's `width` attribute and as high as its `height` attribute, in pixels, 16 to the `em`. A side whose attribute is missing, a percentage or not above 0 takes the `viewBox` instead, and without one 300 or 150. A `width` or `height` that comes from a style does not count here.

**Types.** `all` and `screen` are true; `print` and every other are false. `not`, `only`, `and`, `or`, commas, brackets inside brackets and ranges such as `(100px < width <= 20em)` work as in the standard. An empty query is true.

**Values.** A length needs a unit unless it is 0: `(width >= 200)` is false.

| feature | its value |
|---|---|
| `width`, `height`, `device-width`, `device-height`, `aspect-ratio`, `device-aspect-ratio` | those of the screen above |
| `orientation` | `portrait` when the height is at least the width, else `landscape` |
| `resolution` | 96dpi, that is 1dppx or 1x |
| `color`, `monochrome`, `color-index`, `grid` | 8, 0, 0, 0 |
| `horizontal-viewport-segments`, `vertical-viewport-segments` | 1 |
| `prefers-color-scheme` | `light` |
| `prefers-reduced-motion`, `prefers-contrast`, `prefers-reduced-transparency` | `no-preference` |
| `forced-colors` | `none` |
| `color-gamut`, `dynamic-range` | `srgb`, `standard` |
| `scripting`, `update`, `display-mode`, `device-posture` | `enabled`, `fast`, `browser`, `continuous` |
| `overflow-block`, `overflow-inline` | `scroll` |
| `-webkit-device-pixel-ratio`, `-webkit-transform-3d` | 1, 1 |

Those that are numbers take `min-` and `max-`. Alone in brackets, as in `(color)`, a feature is true unless its value is 0, `none` or `no-preference`. A ratio is written `16/9` or `2`; `resolution` takes `dpi`, `dpcm`, `dppx` or `x`. Numbers that differ by less than 10⁻⁹ are equal.

**Unknown.** Every other feature is unknown, and so are `hover`, `any-hover`, `pointer` and `any-pointer`. Unknown is neither true nor false: `(hover)` is not true, and `not (hover)` is not true either; `(hover) or (color)` is true. Also unknown are `min-` or `max-` without a value, as in `(min-width)`, and `min-`, `max-` or a comparison with `<`, `>` or `=` on `grid` or on a feature whose value is a word.

**False, not unknown,** is a bracket whose feature is known but whose value does not fit, as `(width: foo)` or `(width: 200)`, and one that is empty or cannot be read. So `not (width: foo)` and `not ()` are true. A bracket may end with a `calc()` but not begin with one: `(height = calc(50px * 2))` works, `(calc(50px * 2) = height)` is false. A bare word behind `and`, as in `not screen and foo`, is such a false condition, and this query is true. Where the order of the words is impossible, as in `not screen foo` or `(a) and (b) or (c)`, the whole query is false.

### @supports

A condition is `(property: value)`, `selector(…)`, `font-tech(…)`, `font-format(…)` or `at-rule(@name)`, joined with `not`, `and` or `or`; `and` and `or` may not be mixed without brackets. Any other function is false.

- For these, any well-formed value is true, so `(border: bogus)` and `(clip-path: bogus)` are true:
  - pages: `margin` and `padding`, each also with `-top`, `-right`, `-bottom`, `-left`; `border`, `border-width`, `border-style`, `border-color`, `border-radius`; `background`, `background-color`, `background-image`, `background-position`, `background-size`; `position`, `top`, `right`, `bottom`, `left`, `inset`, `z-index`; `gap`, `row-gap`, `column-gap`, `grid`, `grid-template-columns`, `grid-template-rows`, `flex`, `flex-direction`, `flex-wrap`, `align-items`, `justify-content`; `overflow`, `overflow-x`, `overflow-y`, `box-sizing`, `box-shadow`, `outline`, `content`, `aspect-ratio`, `contain`, `container`, `container-type`, `container-name`, `will-change`, `appearance`, `accent-color`, `color-scheme`, `cursor`, `pointer-events`, `user-select`, `animation`, `animation-name`, `animation-duration`, `transition`;
  - drawing: `mask`, `mask-image`, `clip`, `clip-path`, `filter`, `backdrop-filter`, `isolation`, `vector-effect`, `marker`, `marker-start`, `marker-mid`, `marker-end`, `shape-rendering`, `text-rendering`, `image-rendering`, `color-rendering`, `color-interpolation`, `color-interpolation-filters`, `color-profile`, `enable-background`, `-webkit-filter`, `-webkit-clip-path`, `-webkit-mask`, `-webkit-appearance`;
  - text: `font`, `font-stretch`, `font-size-adjust`, `line-height`, `white-space`, `text-align`, `text-align-last`, `text-indent`, `kerning`, `glyph-orientation-horizontal`, `glyph-orientation-vertical`.
- For every other property of the tables below, `(property: value)` is true when jas finds the value valid. A few are stricter here than in a style: `width`, `height`, `font-size`, `letter-spacing` and `word-spacing` want a unit. `flood-color` and `lighting-color` take a colour, `flood-opacity` an opacity, `-webkit-transform` what `transform` takes.
- `(--any: thing)` is true, and so is any known property with a correct `var()` or with a wide word such as `inherit`; with `env()` or `attr()` it is false. `all` is true with a wide word or a correct `var()`. Any property not named here is false, also `border-top` or `text-shadow`.
- `selector(…)` is true for what *Selectors* understands, without forgiving anything: `selector(:is(:bogus))` is false. It takes one selector; a list, or one that begins with a combinator, is false.
- `font-tech()` is true for `features-opentype`, `features-aat`, `features-graphite`, `color-colrv0`, `color-colrv1`, `color-svg`, `color-sbix`, `color-cbdt`, `variations`, `palettes` and `incremental`; `font-format()` for `opentype`, `truetype`, `woff`, `woff2` and `collection`, as words or strings; `at-rule()` for the rules of the table above and `@-webkit-keyframes`, `@font-palette-values`.
- What cannot be understood in brackets is false, not unknown, so `not` in front of it gives true.

### @layer

Statements, blocks, dotted names, layers inside layers, and layers without a name work as in the standard. The order is that of the first mention, over all sheets of the file together. Later layers win; what stands in no layer wins over all layers; the rules directly in a layer win over those in its sublayers. For `!important` the whole order is reversed. A block takes only one name: `@layer a, b{…}` is dropped.

*Example.* `@layer low, high; @layer high{rect{fill:red; stroke:red!important}} @layer low{rect{fill:blue; stroke:blue!important}}` gives a red fill and a blue stroke.

### @scope

`@scope (start) to (end)` limits its rules to elements that are, or lie inside, an element matching `start`, and that neither are nor lie inside one matching `end` below it. Without `(start)` the scope is the parent of the `<style>` element. In the block:

- `:scope` and `&` stand for the element that matched `start`. `:scope` weighs like a class, `&` nothing.
- A selector may begin with a combinator: `> rect`.
- Bare declarations go to the element that matched `start`, and weigh nothing.
- Inside a style rule, `(start)` is a nested selector: in `.a{@scope (.b){…}}` the scope begins at a `.b` inside an `.a`, and `(&)` is the `.a` itself.
- In a scope inside a scope, `start` is looked for below the element of the outer one, unless it says `:scope` or `&`. A style rule between the two then plays no part: `@scope (.x){.a{@scope (.b){…}}}` begins at every `.b` inside an `.x`.
- `end` without `:scope` or `&` means something below the start.
- Bare declarations in an `@media`, `@supports` or `@layer` that stands directly in an `@scope` are lost.

**Nearness.** Between rules of the same layer and weight, the one whose scope begins fewer steps above the element wins, whatever the order. A rule in a scope beats one in none.

*Example.* `@scope (.a){rect{fill:red}} @scope (.b){rect{fill:blue}}`: a rect in an `.a` group that is in a `.b` group is red, although blue comes later.

### Nesting

A rule in a rule works as in the standard: `&` is the parent's selector; without `&` the nested one means a descendant; it may begin with `>`, `+` or `~`. `&` weighs as much as the heaviest selector in the parent's list. At the top of a sheet `&` is the root.

Order counts as written: in `rect{fill:red; &.b{fill:blue} fill:lime}` a rect without class is lime, and one with class `b` is blue, because its selector weighs more.

A nested rule with a selector that is not understood is dropped with its block. The declarations after it stand.

### @namespace

`@namespace "address";` or `@namespace p "address";` counts for its own sheet, and only where nothing with a block has stood before it, as for `@import`; it may follow `@import` and `@layer a;`. The address may stand in `url()`. A default namespace limits all selectors that name a type, name `*` or name no type at all. Inside `:is()`, `:where()`, `:not()` and `:has()` it limits only those that write a type or `*`. Prefixes are compared letter for letter.

### @property

`@property --name{ syntax: "…"; inherits: true; initial-value: … }` registers a variable for the whole file. `syntax` and `inherits` (`true` or `false`) must be there, and `initial-value` too unless the syntax is `*`. The first value must fit the syntax, and must not hold `var()`, be a wide word, or hold a length that depends on a font. A faulty `@property` is ignored. If a name is registered twice, the stronger layer wins, then the later rule.

**The syntax** is `*`, or alternatives with `|`: `<length>`, `<number>`, `<percentage>`, `<length-percentage>`, `<integer>`, `<angle>`, `<color>`, `<url>`, `<transform-function>`, `<transform-list>`, `<custom-ident>`, or a plain word. `+` behind one allows a list with spaces, `#` one with commas. `<image>`, `<time>` and `<resolution>` are accepted, but no value ever fits them. `<string>` and `<transform-list>+` make the rule faulty. If a descriptor stands there twice, the last valid one counts.

What registering changes:

- A value that does not fit counts as if it were not there: the parent's value if `inherits` is true, else the first value.
- With `inherits: false` children get the first value, not the parent's.
- A `<length>` is worked out where it is said. `--w:1em` on a `g` with a 20px font gives 20px to everything inside, whatever its own font. An unregistered variable hands down the text `1em`.
- A computed `<integer>` is rounded, a half upwards.
- Everything else stays text. A registered colour `currentColor` is the `color` of whoever uses it, not of the element that said it. A second variable of the same element that uses a registered one gets the text as it was written, `1em` or `calc()` and all.
- `initial` gives the first value. So does a ring (*Cycles*) or a `var()` without a result, when `inherits` is false; when it is true they give the parent's value. With syntax `*` there is no such rescue.

*Example.* With `--w` registered as `<length>`, `inherits: false`, `initial-value: 2px`, and `rect{stroke:red; stroke-width:var(--w)}`: a rect is stroked 1.5 pt wide, a rect with `--w:4px` 3 pt, a rect with `--w:red` 1.5 pt, and a rect in a group with `--w:4px` also 1.5 pt.

## Selectors

Selectors see the file's elements and attributes as they are written, before anything is opened, dropped or computed. Hidden elements, `defs`, `title`, `style` and foreign elements are all there and all count as children.

- **Names** of elements, classes, ids and attributes are compared letter for letter: `Rect` does not match a `rect`. The names of pseudo-classes and pseudo-elements may be in any case.
- **Without `@namespace`** a type name fits an element of any namespace. A prefix that no `@namespace` declares drops the rule; `*|rect` and `|rect` are always allowed.
- **Combinators:** a space, `>`, `+`, `~`. No others.
- **Attributes:** `[a]`, `=`, `~=`, `|=`, `^=`, `$=`, `*=`, with an optional `i` behind the value. With `s` there the rule is dropped. A name without prefix means an attribute without one: `[href]` does not find `xlink:href`, but `[*|href]` does. The attributes that only count in a style (SVG_READING.md, *Attributes that are no attributes*) are not found.

**Weight** is as in the standard: ids, then classes, attributes and pseudo-classes, then types and pseudo-elements. `:is()`, `:not()` and `:has()` weigh as their heaviest argument, whether or not that one matched; `:where()` nothing; `:nth-child(… of S)` a class and S; `:-webkit-any()` always a class.

### Pseudo-classes that find something

| written | finds |
|---|---|
| `:root`; `:scope` outside `@scope` | the root |
| `:empty` | an element without elements and letters; white space and comments do not matter |
| `:first-child`, `:last-child`, `:only-child`, `:first-of-type`, `:last-of-type`, `:only-of-type` | as in the standard |
| `:nth-child(…)`, `:nth-last-child(…)`, both also `(… of S)`; `:nth-of-type(…)`, `:nth-last-of-type(…)` | as in the standard; `2 n` with a space is not understood |
| `:not()`, `:is()`, `:where()`, `:has()`, `:-webkit-any()` | as in the standard |
| `:lang(en)` | an element whose nearest `xml:lang` or `lang`, its own or above it, is `en` or begins with `en-`; on one element `xml:lang` beats `lang` |
| `:dir(ltr)` | every element, whatever its `direction`; `:dir(rtl)` none |
| `:defined` | every element |

`:is()` and `:where()` forgive: what they do not understand is left out, and with nothing left they match nothing. `:not()`, `:has()`, `:-webkit-any()` and `of S` do not forgive: one unknown argument drops the rule. `:-webkit-any()` takes no combinators. `:has()` inside `:has()` drops the rule. `:lang()` takes one plain word; a string or a list drops the rule.

**Letters in a text.** Inside a `text` every piece of letters between two tags counts as a child, also when it is only white space. It behaves like an element without a name, class, id or attribute, which cannot be styled itself. In other elements letters are never children.

- In `<text>ab<tspan>c</tspan></text>` the `tspan` is not `:first-child` but `:nth-child(2)`, and `tspan + tspan` fails when letters stand between the two.
- What does not ask for a name finds the letters: `* + tspan` and `:not(.a) ~ tspan` match a `tspan` behind letters, `text:has(> *)` a text with letters only, and `:nth-child(2 of *)` counts them.
- What asks for a type, a class, an id or an attribute passes them over: `tspan ~ tspan`, `:nth-child(2 of tspan)`. So does the `of-type` family, for they are of no type that an element has.
- `text:empty` finds only a text with nothing at all in it.

### Pseudo-classes and elements that find nothing

These are understood, so they do not drop the rule, but they match no element. `rect:not(:hover)` therefore finds every rect.

- **State:** `:hover`, `:active`, `:focus`, `:focus-visible`, `:focus-within`, `:link`, `:any-link`, `:visited`, `:target`, `:target-current`, `:current`, `:past`, `:future`, `:fullscreen`, `:modal`, `:open`, `:popover-open`, `:picture-in-picture`.
- **Forms:** `:enabled`, `:disabled`, `:checked`, `:default`, `:indeterminate`, `:placeholder-shown`, `:autofill`, `:valid`, `:invalid`, `:user-valid`, `:user-invalid`, `:in-range`, `:out-of-range`, `:required`, `:optional`, `:read-only`, `:read-write`.
- **Media:** `:playing`, `:paused`, `:muted`, `:seeking`, `:buffering`, `:stalled`, `:volume-locked`.
- **Others:** `:host`, `:host()`, `:host-context()`, `:state()`, `:active-view-transition`, `:active-view-transition-type()`, `:horizontal`, `:vertical`, `:corner-present`, `:window-inactive`, `:-webkit-any-link`, `:-webkit-autofill`, `:-webkit-full-screen`, `:-webkit-drag`.
- **Pseudo-elements** at the end of a selector: `::before`, `::after`, `::first-line`, `::first-letter` (these four also with one colon), `::selection`, `::marker`, `::placeholder`, `::backdrop`, `::file-selector-button`, `::target-text`, `::search-text`, `::spelling-error`, `::grammar-error`, `::part()`, `::slotted()`, `::highlight()`, `::cue` and `::cue()`, `::view-transition` and its four functions, `::details-content`, `::picker()`, `::picker-icon`, `::checkmark`, `::column`, `::scroll-marker`, `::scroll-marker-group`, `::scroll-button()`, and `::-webkit-…` with any name. Inside `:not()`, `:is()` or `:has()` they are not understood.

Any other pseudo-class or pseudo-element is unknown, and drops the rule with its whole list.

## Who wins

For each element and property the strongest valid declaration counts. From strong to weak:

1. `!important` in the element's `style`;
2. `!important` in rules: the first layer before the later ones, those in no layer last;
3. the `style`;
4. rules: those in no layer, then the last layer, then the earlier ones; within a layer the heavier selector, then the nearer scope, then the later place in the file;
5. the attribute.

Within 2 the heavier selector, the nearer scope and the later place decide in the same way, and in one block the later declaration.

If a declaration is invalid, the next weaker one counts, down to the attribute. If that is invalid too, or missing, an inherited property takes the parent's value, and any other its plain value (for paint, SVG_READING.md, *What is inherited*).

Three cases differ from what one might expect:

- **A variable that comes to nothing** is found out only after the declaration has won. The weaker ones are gone then (*When a variable comes to nothing*).
- **`none` and the wide words are values too.** `transform: none` in a rule takes the attribute's transform away, and so with `clip-path` and `mask`.
- **A basic shape in `clip-path`** is valid, wins, and is not drawn: the element stays unclipped, whatever its attribute says.

*Examples* with `rect{fill:red} #a{fill:blue !important} .b{fill:lime !important}`: `<rect id="a" class="b" style="fill:gray"/>` is blue; `<rect class="b" style="fill:gray !important"/>` is gray.

### The wide words

| word | inherited property | other property |
|---|---|---|
| `inherit` | the parent's value | see below |
| `initial` | the plain value | the plain value |
| `unset`, `revert` | the parent's value | the plain value |
| `revert-layer` | what the element would have without this layer | the same |

- In a style they beat the element's own attribute: `<rect fill="lime" style="fill:unset"/>` has the parent's fill.
- `revert-layer` goes to the next weaker layer, then to the attribute. With `!important` it also takes away the other important rules, the `style`, and the plain rules of its own layer and of stronger ones. In an important `style` it goes on to the important rules, then to the plain ones. The `style` counts as a layer above all rules, and what stands in no layer as one above the named layers. `@layer low{rect{fill:blue}} rect{fill:revert-layer}` makes a rect blue.
- In attributes `revert-layer` is invalid; the others work.
- **`inherit` on a property that is not inherited** really takes the parent's value for `transform`, `translate`, `rotate`, `scale`, `transform-origin`, `transform-box`, `isolation`, `overflow`, `alignment-baseline`, `stop-color`, `stop-opacity` and the geometry properties, but only that of the direct parent. Lengths in `em` are worked out at the parent's font size, percentages at the element itself. For `opacity`, `mix-blend-mode`, `display`, `clip-path`, `mask` and `mask-type` it gives the plain value.
- In a geometry **attribute** a wide word is no length, so `y="inherit"` is as if it were not there. Only in the attributes `rx` and `ry` such a word is 0, and the other radius keeps its own number.
- `all` is not understood. A declaration `all: unset` does nothing, although `@supports (all: unset)` is true.

## Custom properties and var()

A variable is any name that begins with `--` and has at least one more letter. Names are compared letter for letter and may hold escapes, digits and letters of any script. Variables are inherited, cascade like every property, and may have any value whose brackets and strings are in order, also an empty one. On a variable, `initial` means no value, and `inherit`, `unset` and `revert` mean the parent's.

`var(--name)` and `var(--name, fallback)` work in every property of this page, in `style`, in rules, **and in attributes**: `fill="var(--c)"` and `x="var(--w, 4)"` count. They do not work in attributes that no style can say, such as `points` or `x1`, nor in the attribute `d`. What comes out must be valid as in a style; for `transform` it must also fit the grammar of the attribute, so there `--a: scale(2)` works, and neither `rotate(45deg)` nor `rotate(45)` does.

- The fallback is everything behind the first comma, further commas too, and may hold `var()` itself. It counts when the variable has no value.
- `env(name, fallback)` knows no name and always gives its fallback. `attr()`, and `env()` without a fallback, come to nothing (below).
- What is put in stays a word of its own: with `--n:4`, `var(--n)px` is not `4px`. `calc(var(--n) * 1px)` works.
- A whole value may come out of a variable, also `inherit` and `revert-layer`.
- In shorthands (`font`, `text-decoration`, `mask`) variables are put in before the shorthand is taken apart.

**Cycles.** Variables that lead back to themselves have no value, all members of the ring, also when one of them has a fallback. A variable or property that merely uses one of the ring takes its own fallback. Every `var()` of a value is followed, also one behind another that comes to nothing. A `var()` in a fallback closes a ring only if that fallback is needed; the fallback of a `var()` that itself closes the ring is not looked at. In `--r: var(--r, var(--s)); --s: var(--r, var(--q)); --q: red` only `--r` is a ring, and `--s` is red.

**Nothing in a variable.** An unregistered variable whose own `var()` has neither value nor fallback has no value itself. It does not take the parent's.

**Limits.** A value may grow to 65 536 bytes, and fallbacks may lie 64 deep. Beyond that the variable has no value.

### When a variable comes to nothing

A declaration with a correctly written `var()` wins its place before its value is known. If then the variable has no value and no fallback, or an `attr()` stands in it, or the result is not valid for the property, the property is **unset**: an inherited one takes the parent's value, another its plain value, a geometry property 0, `auto` or an empty path. The attribute and weaker rules do not come back.

A `var()` that is written wrongly, such as `var(c)`, makes the declaration invalid at once, and the weaker ones count.

*Examples* with `:root{--a:var(--b); --b:var(--a)} rect{fill:var(--a, lime)} circle{fill:var(--a)}`: `<rect fill="blue"/>` is lime. `<circle r="5" fill="blue"/>` is black, and in a `<g fill="red">` red.

## Styles and use

A copy that a `use` makes is styled **as a tree of its own**, whose root is the copied element.

- **Selectors** see only what is inside the copy. `.a rect`, `g > rect` or `use rect` do not match if their first part stands outside the target. The target's own id, class and attributes match, and so does everything inside it.
- The target is the first, last and only child, whatever stands beside it in the file. `:root` does not match it. An `@scope` without `(start)` does not reach copies.
- `:lang()` takes the language of the place where the `use` stands.
- **Inherited values and variables** come from the `use` and what is above it.
- **`x: inherit` and `y: inherit`** on the target take those of the `use`. Its `width` and `height` are not handed on.
- A `use` inside the copy starts another tree.

If the target looks different in the copy from where it stands, the `use` is opened, otherwise it may stay live (SVG_READING.md, *use*).

*Example.* With `.n > rect{fill:red} rect:first-child{stroke:red}`, and in `defs` a `g` with a circle and then `<rect id="m" width="4" height="4"/>`: `<g class="n"><use href="#m"/></g>` shows a black rect with a red stroke.

## Properties and their values

The tables list the properties that change something. Any other name does nothing.

**An invalid value** does the same in all of them: the declaration is skipped, and an invalid attribute counts as missing. Words may be in any case. The wide words are valid everywhere and are not repeated. "Number" and "length" include `calc()` and its kin (SVG_READING.md, *calc()*). In styles and attributes alike a bare number is a length in user units, except where the tables say otherwise.

### Paint and visibility

| property | inherited | valid values |
|---|---|---|
| `fill`, `stroke` | yes | `none`; a colour; `url(…)`, alone or followed by `none` or a colour. Not `context-fill`, not `none red` |
| `color` | yes | a colour |
| `stop-color` | no | a colour |
| `fill-opacity`, `stroke-opacity` | yes | a number or percentage, held to 0–1 |
| `opacity`, `stop-opacity` | no | the same |
| `fill-rule`, `clip-rule` | yes | `nonzero`, `evenodd` |
| `stroke-width` | yes | a length or percentage, not negative. Not `thin` |
| `stroke-dashoffset` | yes | a length or percentage |
| `stroke-dasharray` | yes | `none`, or lengths and percentages, none negative; a negative `calc()` is 0 |
| `stroke-miterlimit` | yes | a number, not negative; a `calc()` is at least 1 |
| `stroke-linecap` | yes | `butt`, `round`, `square` |
| `stroke-linejoin` | yes | `miter`, `round`, `bevel` |
| `paint-order` | yes | `normal`, or `fill`, `stroke`, `markers`, each at most once |
| `visibility` | yes | `visible`, `hidden`, `collapse` |
| `display` | no | `none`, or one word: `inline`, `block`, `inline-block`, `list-item`, `flow-root`, `contents`, `flex`, `grid`, `table`, `inline-flex`, `inline-grid`, `inline-table`, or a part of a table (`table-cell` …). Two words such as `inline flow` are invalid |
| `mix-blend-mode` | no | `normal`, the fifteen others of the standard, `plus-lighter` |
| `isolation` | no | `auto`, `isolate` |
| `overflow` | no | one or two of `visible`, `hidden`, `clip`, `scroll`, `auto`; the first counts |
| `overflow-x`, `overflow-inline` | no | one of these words. All three are one property: the stronger or later counts |

`overflow-y` is not read. `overflow` matters for nested `svg` and symbols only.

### Clip paths, masks and transforms

| property | valid values |
|---|---|
| `clip-path` | `none`; `url(…)` alone; or one basic shape, one box word (`fill-box`, `border-box` …) or both, in any order. `url(…)` with a box is invalid |
| `mask` | `none` or `url(…)` with, in any order, one mode (`alpha`, `luminance`, `match-source`), one of `add`, `subtract`, `intersect`, `exclude`, up to two repeat words (`repeat-x` and `repeat-y` only alone), up to two box words (one of them may be `no-clip`), and a position of one to four values as in `background-position`, with an optional `/ size` right behind it, not negative; several with commas. A gradient in place of `url(…)` is valid too, and masks nothing. Bare numbers other than 0 only in the attribute |
| `mask-mode` | `alpha`, `luminance`, `match-source` |
| `mask-type` | `luminance`, `alpha` |
| `transform` | `none` or functions, see below |
| `translate` | `none`, or one to three lengths; the first two may be percentages |
| `rotate` | `none`; an angle; or an angle with `x`, `y`, `z` or three numbers for the axis, before or behind it |
| `scale` | `none`, or one to three numbers or percentages |
| `transform-origin` | one or two of a length, a percentage, `left`, `center`, `right`, `top`, `bottom`; then perhaps a third length |
| `transform-box` | `view-box`, `fill-box`, `stroke-box`, `content-box`, `border-box` |

None of these is inherited. In styles, lengths and angles in the transform properties need a unit; a length of 0 does not, nor an angle of 0 inside a function; `rotate: 0` is invalid. The attribute `transform` has its own grammar (SVG_READING.md, *Transforms*). In a style the functions may be in any case and stand together without spaces, and `skew(a, b)` exists.

**Three dimensions.** The functions of one `transform` are first multiplied as matrices of 4 by 4, and only the end result is flattened. `rotateX(60deg) rotateX(60deg)` is a turn by 120° about the x axis, so it gives d = −0.5, not 0.25.

### Text

What these do stands in SVG_TEXT.md. All are inherited except `text-decoration` with its line, style and thickness, `baseline-shift`, `alignment-baseline` and `unicode-bidi`.

| property | valid values |
|---|---|
| `font-family` | in a style: names of plain words, quoted names, generic words, with commas. Invalid is a name with a word that begins with a digit (`Source Sans 3`), a generic word with another word behind it, or a wide word or `default` in a list. The attribute takes any text |
| `font-size` | `xx-small` to `xxx-large`, `smaller`, `larger`, a length or percentage, not negative. A `calc()` without unit only in the attribute |
| `font-weight` | `normal`, `bold`, `bolder`, `lighter`, 1 to 1000; a `calc()` is held to that range |
| `font-style` | `normal`, `italic`, `oblique`, `oblique` with an angle from −90deg to 90deg; `oblique 0deg` is `normal`. As an attribute of a `tspan` or an `a` any text is taken as it stands |
| `font-variant` | `normal`, `none`, `small-caps`, `all-small-caps`, `petite-caps`, `all-petite-caps`, `unicase`, `titling-caps` |
| `font-variant-caps` | the same without `none`; all but `small-caps` count as `normal`. The same property as `font-variant`: the stronger or later of the two counts |
| `line-height` | `normal`, a number, length or percentage, not negative. A number is a multiple of the size; only as an attribute of a `tspan` or an `a` in a text a bare number is points |
| `letter-spacing`, `word-spacing` | `normal`, a length or percentage |
| `text-anchor` | `start`, `middle`, `end` |
| `direction` | `ltr`, `rtl` |
| `writing-mode` | `horizontal-tb`, `vertical-rl`, `vertical-lr`, `sideways-rl`, `sideways-lr`, `lr`, `rl`, `tb`, `lr-tb`, `rl-tb`, `tb-rl` |
| `unicode-bidi` | `normal`, `embed`, `isolate`, `bidi-override`, `isolate-override`, `plaintext` |
| `text-decoration`, `text-decoration-line` | `none`, or line words (`underline`, `overline`, `line-through`, `blink`), each once; the first also with a style, a colour and a thickness |
| `text-decoration-style` | `solid`, `double`, `dotted`, `dashed`, `wavy` |
| `text-decoration-thickness` | `auto`, `from-font`, a length or percentage, no `calc()`; in a style a length needs a unit |
| `text-transform` | `none`, or one of `uppercase`, `lowercase`, `capitalize`, with or without `full-width` and `full-size-kana` |
| `white-space` | `normal`, `nowrap`, `pre`, `pre-wrap`, `pre-line`, `break-spaces` |
| `white-space-collapse` | `collapse` counts as `normal`, `preserve` and `preserve-spaces` as `pre`, `preserve-breaks` as `pre-line`, `break-spaces` as itself. The same property as `white-space` |
| `baseline-shift` | `baseline`, `sub`, `super`, a length or percentage |
| `dominant-baseline` | `auto`, `alphabetic`, `ideographic`, `middle`, `central`, `mathematical`, `hanging`, `text-before-edge`, `text-after-edge`, `use-script`, `no-change`, `reset-size` |
| `alignment-baseline` | `auto`, `baseline`, `before-edge`, `after-edge`, `text-before-edge`, `text-after-edge`, `middle`, `central`, `ideographic`, `alphabetic`, `hanging`, `mathematical` |

### Shorthands

- **`font`** works only in a style; an attribute `font` does nothing. It is, in this order: up to four of a style, a variant (`small-caps`), a weight, a width word (`condensed` and its kin, which change nothing), `normal`; then the size, perhaps `/` and a line height; then the family. Size and family must be there, and the size needs a unit. Style, variant, weight and line height go back to `normal` if it does not say them. The system fonts (`caption`, `menu` and their kin) are invalid.
- **`text-decoration`** sets the lines, and sets style and thickness to `solid` and `auto` if it does not say them. With only a colour or style it means no line. The colour is not used. `text-decoration-line` is another name for the lines, in a style only.
- **`mask`** sets `mask-mode` back to `match-source` if it does not say a mode.
- `marker`, `marker-start` and its kin, `mask-image`, `filter`, `-webkit-mask` and `-webkit-clip-path` draw nothing (LEFT_OUT.md tells which are reported).

Between a shorthand and one of its parts, order and weight decide as usual: `font-weight:bold; font:16px serif` is not bold, the other way round it is.

### Geometry in styles

These work in styles as in attributes, on these elements only:

| property | elements |
|---|---|
| `x`, `y` | `rect`, `image`, `foreignObject`, `use` |
| `width`, `height` | `rect`, `image`, `foreignObject`, and the root `svg` |
| `cx`, `cy` | `circle`, `ellipse` |
| `r` | `circle` |
| `rx`, `ry` | `rect`, `ellipse` |
| `d` | `path` |

In a style on a `text`, a `line`, a nested `svg` or a gradient, or as the `width` of a `use`, they do nothing.

- **Lengths** may be bare numbers. A negative `width`, `height`, `r`, `rx` or `ry` is invalid, so the attribute counts; a negative `calc()` is 0. A `calc()` without unit is invalid for `width` and `height`; for the others it is user units.
- **`auto`** is valid for `width`, `height`, `rx` and `ry`. `width: auto` is 0. `rx: auto` is the same as the other radius.
- **`d`** is `none`, which gives an empty path, or `path("…")` in quotes. The path data must be without fault to the end, or the attribute counts. A fill rule before the string is invalid.
- **Wide words:** `initial`, `unset` and `revert` give 0, `auto` or an empty path. `inherit` takes the value of the direct parent. An attribute counts there only if the parent is an element that has it: in a `<g x="4">` `x: inherit` is 0, in a nested `<svg x="4">` it is 4. A style counts on every parent: in a `<g style="x:4">` it is 4, although a `g` does nothing with it. The `width` attribute is handed down by the root, not by a nested `svg`.
- **The root's** `width` and `height` from a style change the user unit like the attributes (SVG_READING.md, *The size of the drawing and the user unit*).

*Example.* `<path style="d:path('M0 0H4')" d="M0 0H8"/>` ends at x = 3 pt. With `d:path('M0 0H4 Q')` it ends at 6 pt.

## Colours

A colour becomes three numbers r, g, b and an opacity, each 0–1, for sRGB. Every part is **clamped** to 0–1 at the very end; a colour out of range is cut, not moved to the nearest one that can be shown. Nothing is rounded: `rgb(127.6 0 0)` has r = 0.500392. The opacity is multiplied into that of the fill, stroke or gradient stop. Only the word `transparent` itself, also as the `color` behind `currentColor`, makes a fill or stroke none at all; every other colour with opacity 0, such as `rgb(0 0 0 / 0)`, is a paint with opacity 0.

### How a colour is written

| form | rules |
|---|---|
| a name | the 148 names of *CSS Color 4*, *Named Colors*, and `transparent` |
| `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa` | no other number of digits |
| `rgb()`, `rgba()` | 0–255 or percent |
| `hsl()`, `hsla()` | angle, saturation, lightness, 100 = 100% |
| `hwb()` | angle, white, black, 100 = 100% |
| `lab()` | L 0–100, a, b with 100% = 125 |
| `lch()` | L 0–100, C with 100% = 150, angle |
| `oklab()` | L 0–1, a, b with 100% = 0.4 |
| `oklch()` | L 0–1, C with 100% = 0.4, angle |
| `color(space a b c)` | not cut on reading; `srgb`, `srgb-linear`, `display-p3`, `a98-rgb`, `prophoto-rgb`, `rec2020`, `xyz` or `xyz-d65`, `xyz-d50`; all three parts must be there, 100% = 1 |
| `color-mix()`, `light-dark()`, relative colours | see below |

- **With spaces** numbers and percentages may be mixed, any part may be `none`, and the opacity follows a `/`. With or without the final `a` the names mean the same. A space is needed only where two parts would otherwise run together: `rgb(10%20%30%)` is valid.
- **With commas** only `rgb`, `rgba`, `hsl` and `hsla` can be written, the opacity being a fourth value. The three of `rgb` must be all numbers or all percentages, saturation and lightness must be percentages, and `none` is invalid.
- An **angle** is a bare number of degrees, or has `deg`, `grad`, `rad` or `turn`. It is taken modulo 360.
- Parts may be `calc()`. NaN is 0, and infinity is cut.
- **Cut on reading:** rgb parts to 0–255; L to its range; C, and s, w and b of `hsl` and `hwb`, to at least 0; opacity to 0–1. With commas s and l are also cut to 100%, with spaces they are not: `hsl(20, 150%, 50%)` is (1, 0.333333, 0), `hsl(20 150% 50%)` is (1, 0.25, 0).
- `none` counts as 0 in the end, also as opacity, but matters in mixing.
- Colours inside colours are read 16 deep.
- Not understood, so invalid: `device-cmyk()`, `contrast-color()`, `color()` with a profile of its own, and white space before the bracket.

**System colours**, in any case:

| names | r, g, b of 255 |
|---|---|
| `AccentColor`, `Highlight`, `SelectedItem` | 0, 117, 255 |
| `AccentColorText`, `Canvas`, `Field`, `HighlightText`, `SelectedItemText` | 255, 255, 255 |
| `ButtonText`, `CanvasText`, `FieldText`, `MarkText` | 0, 0, 0 |
| `ButtonBorder`; `ButtonFace`; `GrayText` | 118; 239; 128, three times each |
| `LinkText`; `VisitedText`; `ActiveText` | 0, 0, 238; 85, 26, 139; 255, 0, 0 |
| `Mark` | 255, 255, 0 |

Older ones such as `WindowText` are invalid. **`light-dark(a, b)`** is a, but both must be valid.

**`currentColor`** is the element's `color`; inside `color` itself it is the parent's. A `color` said as `hsl()` or `hwb()` without `none` counts here as its r, g, b. Fill and stroke hand it down as a word, also inside `color-mix()` or a relative colour: under `<g color="red" fill="color-mix(in srgb, currentColor, blue)">` a rect with `color="lime"` is (0, 0.5, 0.5).

### Relative colours

`rgb(from origin r g b / alpha)`, or `color(from origin space r g b / alpha)`: the origin is converted into the form that is being written, and its parts are then available as words, alone or in `calc()`. The words are the letters of the form (`r g b`, `h s l`, `h w b`, `l a b`, `l c h`; in `color()` `r g b`, or `x y z` for the xyz spaces) and `alpha`. In `rgb()` they run to 255, in `color()` and L of `oklab` and `oklch` to 1, s, l, w, b of `hsl` and `hwb` and L of `lab` and `lch` to 100. Every word may stand at any place, beside numbers and percentages. Without `/` the opacity is that of the origin.

No comma form exists, and no words of another form. Parts out of range are kept while they are being worked with: `rgb(from color(srgb 2 0 0) calc(r / 4) 0 0)` is (0.5, 0, 0). Only L is cut to its range, C to at least 0, and the opacity to 0–1. A missing part of the origin stays missing where its word stands alone, and is 0 in a `calc()`.

*Example.* `hsl(from #3366cc calc(h + 120) s l)` is `#cc3366`.

### color-mix()

`color-mix(in space, colour p%, colour q%)`. The space is any of those of `color()`, or `hsl`, `hwb`, `lab`, `lch`, `oklab`, `oklch`. Without the `in` part it is `oklab`. A percentage may stand before or behind its colour, and must lie in 0–100; a `calc()` must give a percentage and is cut to that. There are exactly two colours.

1. **Shares.** Both missing: 50 and 50. One missing: the rest to 100. If the sum is not 100, both are scaled to 100; if it was below, the final opacity is multiplied by sum/100. Both 0: half and half, with opacity 0.
2. Both colours are converted into the space.
3. **Missing parts.** A part that is missing in one colour takes the other's value; missing in both, it stays missing. The opacity likewise; missing in both, it weighs as 1 below, and the result is without opacity, that is 0 in the end.
4. Every part except an angle is weighted with share · opacity, and divided by the mixed opacity: (c₁·a₁·w₁ + c₂·a₂·w₂) / (a₁·w₁ + a₂·w₂). If the mixed opacity is 0, all are 0.
5. **Angles** are weighted by the shares alone, after 360 has been added to one of them where needed. `in hsl longer hue` and its kin say when, and are allowed only for spaces with an angle:
   - `shorter` (plain): to the smaller one, if they are more than 180 apart;
   - `longer`: to the smaller one, if they are less than 180 apart; to the second if they are equal;
   - `increasing`: to the second, if it is smaller;
   - `decreasing`: to the first, if it is smaller.
6. L of `lab`, `lch`, `oklab` and `oklch`, and C, are raised to 0 if they came out negative. Nothing else is cut.

**What goes missing in a conversion.** First, the angle of a grey: for `hsl` and `hwb` when the largest and smallest of r, g, b differ by at most 0.00001, where s is 0 too (for `hwb` also when w + b reaches 100), for `lch` when C is below 0.001, for `oklch` below 0.00001. Second, a part that was `none` stays missing if the new space has a part of the same kind. Of one kind are the angles; the lightnesses of `hsl`, `lab`, `lch`, `oklab`, `oklch`; the chromas, s of `hsl` among them; a, and b, of `lab` and `oklab`; and the first, second and third parts of all rgb and xyz spaces. If all three were `none`, all three stay missing. A colour already written in the space is not converted, so `hsl(20 0% 50%)` keeps its angle in `hsl`.

*Examples.* `color-mix(in srgb, red, blue)` is (0.5, 0, 0.5). `color-mix(red, blue)` is (0.550441, 0.325621, 0.636501). `color-mix(in lch, white, blue)` is (0.685939, 0.537943, 1). `color-mix(in srgb, transparent, blue)` is blue with opacity 0.5.

### The formulas

Conversion goes straight between `srgb` and `hsl` or `hwb`, `lab` and `lch`, `oklab` and `oklch`. All others go through XYZ with white D65. Nothing is cut on the way. A negative part goes through a curve without its sign and then gets it back.

**hsl to srgb.** With s and l as 0–1 and m = s · min(l, 1 − l), a channel is l − m · max(−1, min(1, k − 3, 9 − k)), where k = (n + h/30) mod 12, and n is 0 for r, 8 for g, 4 for b.

**hwb to srgb.** With w and b as 0–1: if w + b ≥ 1, all three are w/(w + b). Otherwise take `hsl(h 100% 50%)` and make each channel c · (1 − w − b) + w.

**srgb to hsl and hwb.** With M the largest, N the smallest and D = M − N: h = 60 · ((g − b)/D mod 6) if M is r, 60 · ((b − r)/D + 2) if it is g, 60 · ((r − g)/D + 4) if it is b. l = (M + N)/2 and s = (M − l)/min(l, 1 − l); if s comes out negative, change its sign and add 180 to h. White is N, black 1 − M.

**lch and oklch.** a = C · cos h, b = C · sin h; back C = √(a² + b²), h = atan2(b, a) mod 360.

**Curves**, from the coded value c to the linear value v:

| spaces | to linear | back |
|---|---|---|
| `srgb`, `display-p3` | c ≤ 0.04045: c/12.92; else ((c + 0.055)/1.055)^2.4 | v ≤ 0.0031308: 12.92·v; else 1.055·v^(1/2.4) − 0.055 |
| `a98-rgb` | c^(563/256) | v^(256/563) |
| `prophoto-rgb` | c ≤ 1/32: c/16; else c^1.8 | v < 1/512: 16·v; else v^(1/1.8) |
| `rec2020` | c < 4.5·β: c/4.5; else ((c + α − 1)/α)^(1/0.45) | v < β: 4.5·v; else α·v^0.45 − (α − 1) |

with α = 1.09929682680944 and β = 0.018053968510807.

**Matrices**, row by row, from linear values to XYZ, and between the two whites. For the five rgb spaces the way back is the inverse matrix.

| from, to | matrix |
|---|---|
| `srgb`, D65 | 0.4123907992659595, 0.357584339383878, 0.1804807884018343; 0.21263900587151036, 0.715168678767756, 0.07219231536073371; 0.01933081871559185, 0.11919477979462599, 0.9505321522496607 |
| `display-p3`, D65 | 0.4865709486482162, 0.26566769316909306, 0.1982172852343625; 0.2289745640697488, 0.6917385218365064, 0.079286914093745; 0, 0.04511338185890264, 1.043944368900976 |
| `a98-rgb`, D65 | 0.5766690429101305, 0.1855582379065463, 0.1882286462349947; 0.29734497525053605, 0.6273635662554661, 0.07529145849399788; 0.02703136138641234, 0.07068885253582723, 0.9913375368376388 |
| `rec2020`, D65 | 0.6369580483012914, 0.14461690358620832, 0.1688809751641721; 0.2627002120112671, 0.6779980715188708, 0.05930171646986196; 0, 0.028072693049087428, 1.060985057710791 |
| `prophoto-rgb`, D50 | 0.7977604896723027, 0.13518583717574031, 0.0313493495815248; 0.2880711282292934, 0.7118432178101014, 0.00008565396060525902; 0, 0, 0.8251046025104601 |
| D50, D65 | 0.9554734527042182, −0.023098536874261423, 0.0632593086610217; −0.028369706963208136, 1.0099954580058226, 0.021041398966943008; 0.012314001688319899, −0.020507696433477912, 1.3303659366080753 |
| D65, D50 | 1.0479298208405488, 0.022946793341019088, −0.05019222954313557; 0.029627815688159344, 0.990434484573249, −0.01707382502938514; −0.009243058152591178, 0.015055144896577895, 0.7518742899580008 |

**lab** belongs to white D50: X = 0.3457/0.3585, Y = 1, Z = 0.2958/0.3585. With ε = 216/24389 and κ = 24389/27:

- to XYZ: p = (L + 16)/116 + a/500, q = (L + 16)/116, t = q − b/200. x is p³ if p³ > ε, else (116·p − 16)/κ; z the same with t; y is q³ if L > 8, else L/κ. Multiply by the white, then go from D50 to D65.
- back: go to D50 and divide by the white. With f(u) = ∛u if u > ε, else (κ·u + 16)/116: L = 116·f(y) − 16, a = 500·(f(x) − f(y)), b = 200·(f(y) − f(z)).

**oklab** goes to and from linear sRGB:

- to linear sRGB: l = (L + 0.3963377773761749·a + 0.2158037573099136·b)³, m = (L − 0.1055613458156586·a − 0.0638541728258133·b)³, s = (L − 0.0894841775298119·a − 1.2914855480194092·b)³. Then
  r = 4.076741661347994·l − 3.307711590408193·m + 0.230969928729428·s,
  g = −1.2684380040921763·l + 2.6097574006633715·m − 0.3413193963102197·s,
  b = −0.004196086541837188·l − 0.7034186144594493·m + 1.7076147009309444·s.
- back: l = ∛(0.4122214708·r + 0.5363325363·g + 0.0514459929·b), m = ∛(0.2119034982·r + 0.6806995451·g + 0.1073969566·b), s = ∛(0.0883024619·r + 0.2817188376·g + 0.6299787005·b). Then
  L = 0.2104542553·l + 0.7936177850·m − 0.0040720468·s,
  a = 1.9779984951·l − 2.4285922050·m + 0.4505937099·s,
  b = 0.0259040371·l + 0.7827717662·m − 0.8086757660·s.

*Examples to check against.*

| colour | r, g, b |
|---|---|
| `hsl(200 60% 40%)` | 0.16, 0.48, 0.64 |
| `hwb(40 20% 10%)` | 0.9, 0.666667, 0.2 |
| `lab(60 -40 30)` | 0.289224, 0.636542, 0.346314 |
| `oklch(0.7 0.15 150)` | 0.298370, 0.720678, 0.416729 |
| `color(display-p3 0.2 0.6 0.4)` | 0, 0.610174, 0.381435 |
| `color(xyz .2 .1 .3)` | 0.622034, 0.072010, 0.590718 |
| `color-mix(in oklch longer hue, oklch(0.7 0.1 30), oklch(0.7 0.1 90) 25%)` | 0.713660, 0.546335, 0.789548 |
