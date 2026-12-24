# Tspan

> **Scope note (2026-07-22):** open or future work described in this document is re-scoped by the `five-port-parity` freeze to the active ports (Rust, Swift) plus the `workspace_interpreter/` reference — see `POLICY.md` §1. Completed work described four- or five-wide is historical fact as of the tag.

Sub-structure of a `Text` element that carries per-character-range
formatting. Every `Text` element owns an ordered list of tspans; the
concatenation of their contents is the text of the element. Tspans
are the unit that the Character panel (see `CHARACTER.md`) reads and
writes, and the unit that the Touch Type tool (see `TOOLS.md`)
splits per glyph.

This document is the language-agnostic specification. Per-app
implementation notes are in the Cross-language checklist at the end.

Where the spec says `Text`, the corresponding language-local name
applies: `Text` in Python, Swift, and OCaml; `TextElem` in Rust.
Likewise `TextPath` → `TextPathElem` in Rust.

## Overview

Today, a `Text` element is flat — one content string and one set of
font attributes. That is enough for whole-element formatting but
cannot express a document with (say) part of a word in bold or one
letter rotated. Tspans add per-range formatting without changing the
element's bounding box or layout model.

A `Text` element gains an ordered, non-empty list of tspans. Each
tspan holds its own substring of the element's content plus a
(possibly empty) set of overrides of the parent element's
attributes. Omitted attributes inherit from the parent `Text`.

The design goal is **minimal change when the feature is unused**: a
text element with one tspan that overrides nothing is visually and
semantically identical to a pre-Tspan text element.

## Data model

```
Tspan
  id:              TspanId                in-memory stable id, unique within the parent Text
  content:         string                 substring of the parent Text's content
  fill:            TspanFill?             three-state: unset (inherit Text.fill), "none" (no fill), or Fill { color, opacity }
  stroke:          TspanStroke?           three-state: unset (inherit Text.stroke), "none" (no stroke), or a whole Stroke
  font_family:     string?                overrides Text.font_family
  font_size:       float?                 overrides Text.font_size (pt)
  font_weight:     string?                "normal" or "bold"
  font_style:      string?                "normal" or "italic"
  style_name:      string?                verbatim style-name sidecar for round-trip fidelity (e.g. "Condensed Display Bold SC")
  text_decoration: set<string>?           members: "underline", "line-through" (empty set = none)
  baseline_shift:  float?                 pt, signed, + = up
  letter_spacing:  float?                 em, signed (tracking)
  line_height:     float?                 multiplier; Text inherits 1.2 (leading)
  rotate:          float?                 degrees, signed, + = clockwise; uniform for the tspan (per-glyph uses solo tspans)
  dx:              float?                 em, signed; per-tspan leading-edge horizontal nudge (Touch Type)
  transform:       Transform?             any SVG transform-list applied to the tspan's glyphs (the Character panel's vertical/horizontal scale writes a scale(h, v) here)
  text_transform:  string?                "none" | "uppercase"
  font_variant:    string?                "normal" | "small-caps"
  xml_lang:        string?                ISO 639-1
  text_rendering:  string?                "auto" | "optimizeSpeed" | "optimizeLegibility" | "geometricPrecision"
  jas_kerning_mode: string?               "auto" | "optical" | "metrics" | "numeric"
  jas_aa_mode:     string?                "none" | "sharp" | "crisp" | "strong" | "smooth"
  jas_fractional_widths: bool?            default on (absence = on)
  jas_no_break:    bool?                  default off
```

All attributes are optional. Missing = inherit from parent `Text`.
For attributes that have no natural slot on `Text` today
(baseline_shift, rotate, dx, jas_kerning_mode, jas_aa_mode, etc.),
the parent holds the element-wide default; the tspan can override.

`rotate` is the schema name for what the Character panel surfaces as
`CHARACTER_ROTATION_DROPDOWN` (see `CHARACTER.md`). The naming diverges
intentionally — the schema tracks the SVG attribute name, while the
panel tracks the UX label. The value is always a single degrees
number applied uniformly to every glyph in the tspan; per-glyph
rotation is achieved by splitting into one solo tspan per glyph
(see Touch Type cross-reference).

The parent `Text` element gains the **full** extended attribute
set: every tspan attribute except `id` (which is tspan-local) and
`content` (which is the tspan's substring) also exists as an
optional slot on `Text`. This lets a user set an element-wide
default for any attribute and override it per-tspan where needed.
The `Text` slot holds the same type as the tspan slot; a `null`
slot means "no element-wide default — fall back to the global
default".

The added `Text`-level attribute slots are:

```
Text (additions)
  baseline_shift:  float?                 pt, signed, + = up
  letter_spacing:  float?                 em, signed (tracking)
  line_height:     float?                 multiplier (leading)
  rotate:          float?                 degrees, signed, + = clockwise
  dx:              float?                 em, signed; per-element leading-edge horizontal nudge
  transform:       Transform?             already exists on Text; tspans compose with it
  text_transform:  string?                "none" | "uppercase"
  font_variant:    string?                "normal" | "small-caps"
  xml_lang:        string?                ISO 639-1
  text_rendering:  string?                SVG text-rendering value
  jas_kerning_mode:   string?             "auto" | "optical" | "metrics" | "numeric"
  jas_aa_mode:        string?             "none" | "sharp" | "crisp" | "strong" | "smooth"
  jas_fractional_widths: bool?            default on (absence = on)
  jas_no_break:       bool?               default off
```

`font_family`, `font_size`, `font_weight`, `font_style`, and
`text_decoration` already exist on `Text` today; they retain their
semantics and serve as the element-wide defaults for tspans. A
`style_name` slot is added to `Text` with the same semantics as
the tspan slot (see below).

**`style_name` is a display-only sidecar.** `font_weight` and
`font_style` remain the primary fields — they are what rendering
and CSS/SVG export use. `style_name` stores the original string
from the Style dropdown (e.g. `"Condensed Display Bold SC"` or
`"Semibold Italic Oblique"`) so that fonts with many named faces
round-trip without loss. When the Style dropdown changes,
`font_weight`, `font_style`, and `style_name` are updated together
as one commit. On export, `style_name` serializes as
`jas:style-name="…"` only when set; a tspan with no `style_name`
(the common case) emits no such attribute. Inheritance follows the
normal substitution rule: a tspan's `style_name` override
substitutes for the parent's, never composes.

**Tspan is not an `Element`.** It does not inherit from `Element`,
has no `id`, is not addressable by an element-path, is not
selectable as a canvas object (only the parent `Text` is), is not
independently locked or hidden, and is not present in the layer
tree. The only way to reach a tspan is through its parent `Text`'s
tspan list. Operations that take element references (move to
layer, group, align, distribute, …) never receive a tspan.

## Invariants

1. Every `Text` element has at least one tspan. An empty `Text`
   element has exactly one tspan whose `content` is the empty
   string.
2. `Text.content` is **derived**: it is the concatenation of every
   tspan's `content` in order. Writers compute it; readers should
   not assume the field is independently mutable. (See Migration
   below.)
3. Adjacent tspans with identical full, resolved attribute sets
   (i.e. post-inheritance) are collapsed by the merge primitive on
   every commit.
4. No tspan is nested inside another tspan. The tree is one level
   deep: `Text → [Tspan, Tspan, …]`. SVG inputs with nested tspans
   are flattened on import.
5. A tspan's `content` is an arbitrary substring. An empty tspan is
   merged away on commit, with one exception: a **paragraph's
   marker** (`jas_role: "paragraph"`, `transcripts/PARAGRAPH.md`) is
   empty and carries the paragraph's attributes, and stays as long as
   the paragraph has letters.
6. **Tspan ids are unique within a single `Text` element.** Ids are
   a monotonic `u32` scoped to the parent `Text`; `0` is reserved
   for the initial tspan of a freshly created or freshly imported
   `Text`. Ids are **in-memory only** — they are not written to
   SVG. On import, each imported tspan gets a fresh id. On save,
   ids are dropped.
7. Ids survive `split` (preserved on the left fragment, a fresh id
   given to the right) and survive `merge` (preserved on the
   surviving left tspan; the right tspan's id is dropped). Ids
   never collide within a single `Text` — the next id is always
   strictly greater than the current max, even after merges leave
   gaps in the sequence.

## Attribute inheritance

The **effective** value of an attribute for a tspan is:

1. If the tspan has a non-null override, use it.
2. Otherwise use the parent `Text`'s value (for attributes the
   `Text` stores).
3. Otherwise use the global default (Sans Serif 16 pt, etc.).

Writers follow the identity-omission rule (same as `CHARACTER.md`'s
SVG attribute mapping section): on commit, any tspan override that
equals the parent's effective value is set to null on that tspan, so
inherited-equal attributes are not serialized as overrides.

**`transform` composes rather than substitutes.** When both the
parent `Text` and a tspan set `transform`, the tspan's transform is
applied in addition to the parent's (matrix product in SVG's
ancestor order), matching SVG's intrinsic behavior. A tspan with no
`transform` override behaves as if it has an identity transform —
the parent's transform still applies to the whole element. This is
the only attribute with composition semantics; every other
attribute uses the substitution rule above.

## SVG serialization

Each tspan maps to an SVG `<tspan>` child of the parent `<text>`
(or `<textPath>`). The parent always carries `xml:space="preserve"`
and tspan children are written with **no** inter-tspan whitespace
so round-trips are byte-stable:

```svg
<text x="10" y="20" font-family="Arial" font-size="12" xml:space="preserve"><tspan>Hello </tspan><tspan font-weight="bold" fill="red">world</tspan></text>
```

- Omitted overrides are not written as attributes (identity rule).
- The parent `<text>` / `<textPath>` is always written with
  `xml:space="preserve"`, and tspan children are emitted with no
  inter-tspan text nodes (no newlines or indentation between
  `</tspan>` and the next `<tspan>`). On import, `xml:space`'s
  value is respected: when `"preserve"`, every character-data
  node is part of the content; when `"default"` (the SVG default),
  consecutive whitespace between tspans is collapsed per SVG
  rules. jas-written SVG is always the former case. (Indentation
  between two tspans, a line end and what follows it, is never
  content.) A flat `<text>` of one line is written without
  `xml:space` unless a reader would fold its spaces, and no file
  before 2026-12-18 said so, so one that carries the four attributes
  jas always writes there (`font-family`, `font-size`, `fill`,
  `stroke`), and says these and its places and spacing as jas spells
  them (a paint `none` or `rgb(0,0,0)`, a place a plain number,
  tracking in em, leading in pt), is read as if it said `"preserve"`.
  Any other text is another program's.
- **An area text's box** is `style="inline-size: …px"` (its width, as
  SVG 2 has it) and `jas:box-height` (its height, in user units),
  which SVG has no word for. A file that does not say the height gets
  room for its letters.
- **A text of several lines is written line by line.** SVG has no
  line end (a program that reads one in a text draws a space) and no
  other program wraps area text, so the words alone would be one long
  line everywhere else. Such a `<text>` says `jas:lines="placed"`,
  and inside it and each of its tspans:
  - the letters that begin a line are in a tspan that says `x` and
    `y` and no more: the line's place as this app draws it (its
    indent, alignment and leading; the first line on the `<text>`'s
    own `y`);
  - a line end is in a tspan that says `display="none"` and no more,
    as `&#10;`: it is in the file and no program draws it. A line
    that only wrapped ends with none.

  ```svg
  <text x="10" y="20" ... xml:space="preserve" jas:lines="placed"><tspan x="10" y="20">one</tspan><tspan display="none">&#10;</tspan><tspan x="10" y="36">two</tspan></text>
  ```

  On import those tspans are taken away and their words are those of
  the text or the tspan around them, so the same text comes back,
  whatever font measured the wraps. Under the mark the words are the
  model's, spaces and all, whatever an editor changed in the rest of
  the text: a line it styled keeps the style and gives up its place.
  A text of one line at its own `x` is written as before. Without the
  mark (another program wrote the file, or edited it and dropped the
  mark) placed tspans are read as any program's: lines evenly under
  one another become one text with line ends, unless they are closer
  than a quarter of the letters' size or one is more than ten lines
  under the last. NOT written: a justified line's stretched spaces,
  the hyphen of a word broken by hyphenation, and list markers, which
  other programs still do not draw. The vector is
  `test_fixtures/svg/text_lines_placed.svg`, the bytes both active
  ports write.
- The letters beside a tspan are content too: `Total <tspan
  font-weight="bold">42</tspan> items` imports as three tspans, the
  first and last overriding nothing. A link (`<a>`) among the
  letters is not an element of its own.
- **Per-range `fill` is three-state** (unset / inherit · explicit `none` ·
  a solid `Fill` paint with optional `fill-opacity`). Absent `fill` on a
  `<tspan>` inherits the parent `<text>` element's fill (`"fill": null` in
  canonical JSON); `fill="none"` suppresses the parent fill (`"fill": "none"`);
  a colour value overrides it (`"fill": {"color": ..., "opacity": ...}`).
  On import of another program's file, when every letter of a `<text>` wears
  the same fill and stroke, the element takes them and the tspans inherit;
  when runs differ in fill, each differing run keeps its own `fill` (with
  `fill-opacity` if non-opaque) on its `<tspan>`. An underline or strike-through
  takes the fill colour and opacity of whoever declares `text-decoration`: the
  element's `fill` when inherited (`text_decoration: null` on the `<tspan>`),
  the `<tspan>`'s effective `fill` when the `<tspan>` declares `text-decoration`,
  and one of each where both declare it (matching Chrome; where both declare
  the same line, a browser draws the text's line under the word's whereas here
  the word's replaces it, which differs only when the word's fill is non-opaque
  or its size differs). The same holds for text on a path.
- **The line of a whole text beside a range that says its own.** SVG draws a
  `<text>`'s line under every letter, also under those of a `<tspan>` that says
  `none` or another line; here the range's word stands in place of the text's.
  So where any tspan has a `text_decoration`, a writer leaves the line off the
  `<text>` and puts each row of tspans that have none in one
  `<tspan text-decoration="…">` that says nothing else, which draws it in the
  text's colour. A reader gives the line back to the element and takes that tspan
  away, if every range is in such a tspan or says its own, all of them say the
  same line, and none comes from outside the text. A text whose tspans say
  nothing of a line says it itself, as before.
- **The lines of another program's text add up.** In a file this app did not
  write, a line that a group, a `<use>`, the `<text>`, its `<textPath>`, a link
  or a `<tspan>` says stays under every letter inside it, and `none` or
  `initial` takes nothing away. So on import the element has the lines of all
  that stands round it with its own, and a range that says a line has that one
  and all of those round it; a range that says none says nothing. All of them
  are painted in one colour, as above, where a browser paints each in the fill
  of the element that says it.
- **Per-range `stroke` is three-state**, as `fill` is (unset / inherit ·
  explicit `none` · a whole `Stroke`): `"stroke": null`, `"stroke": "none"`,
  or the object an element's stroke is in canonical JSON. A range's stroke is
  whole. It has its own colour, opacity, width, cap, join, miter limit, dashes
  and alignment, and takes none of them from the element's stroke later. Arrow
  heads and width profiles are for paths and a range has none.
  - **Reading.** In SVG each stroke property is inherited by itself, so a
    `<tspan>` that says `stroke-width` alone keeps the text's colour, and one
    that says `stroke` alone keeps the text's width, dashes and joins. A reader
    settles every property of the range first and compares the whole with the
    element's: equal is unset, no paint is `"none"`, anything else is the
    range's own `Stroke`. A range with a width and no paint, in a text with no
    stroke, is unset. When every letter wears the same stroke the element takes
    it and the tspans inherit. A gradient is its first stop's colour, as it is
    for a text's own stroke and for a range's fill.
  - **Writing.** A `<tspan>` with a stroke of its own says `stroke`, and every
    other property in which it differs from what it would inherit, even where
    its value is the one SVG starts with: `stroke-dasharray="none"` in a dashed
    text, `stroke-linecap="butt"` in a round one, `stroke-opacity="1"` in a
    translucent one. **The same holds for `fill-opacity`:** an opaque range in
    a translucent text says `fill-opacity="1"`. A reader of ours must not be
    the only one that knows it.
  - **Painting.** The ranges are painted one after the other, in the order of
    the text; each paints all its letters' fills and then all its letters'
    strokes, so a wide stroke covers the range before it and is covered by the
    range after it. An underline or strike-through is filled and stroked with
    the paint of whoever declares it, by the rule for `fill` above, and is
    painted before the letters of its range (a strike-through after them).
- Custom attributes use the `jas:` namespace declared on the root
  `<svg>` as `xmlns:jas="urn:jas:1"`. The URN is non-resolving and
  versioned; bumping the trailing digit would signal a breaking
  schema change for `jas:`-prefixed attributes.
- On import, nested tspans are flattened into the parent's tspan
  list; attribute inheritance is resolved at the nearest enclosing
  tspan's level before flattening.
- `Text.content` is not serialized directly — it is reconstructed
  from the tspan children on import.
- A tspan's `rotate` serializes as SVG's `rotate="θ"` attribute (a
  single-value list). On import, if the SVG `rotate` attribute is a
  multi-value list, the tspan is split into one solo tspan per
  covered character so each gets its own uniform `rotate`.
- Text elements with a single tspan that overrides nothing round-
  trip to SVG without a `<tspan>` element, so pre-Tspan documents
  serialize identically.
- **Every field round-trips.** The per-range character attributes
  are written with the model's own unit, which SVG reads as written
  and which reopens exactly: `baseline-shift="3.5pt"` (pt, + = up),
  `dx="0.25em"` and `letter-spacing="0.1em"` (em), `line-height="1.5"`
  (a multiplier, as CSS's unitless `line-height`), `font-variant`,
  `text-transform`, `text-rendering`, `xml:lang`, `transform` (the
  tspan's scale, as a matrix), and `jas:style-name`, `jas:aa-mode`,
  `jas:kerning-mode`, `jas:fractional-widths`, `jas:no-break`. On
  import a bare `baseline-shift` number is user units (px), as
  another application writes it, and a keyword or percentage is
  not a tspan's numeric shift. Until 2026-10-19 both active ports'
  document writers and readers dropped all fourteen, in agreement,
  so Save and Copy/Paste lost them. The guards are
  `every_tspan_field_survives_a_save_and_reopen` (Rust; its literal
  names every field, so a new field does not compile until it
  round-trips), its Swift twin, and the cross-port cell
  `text_tspan_character_attrs` in `cross_language_commutativity.py`.

## Primitives

All primitives are **pure functions**. They take a `Text` value and
return a new `Text` value; the input is never mutated. This matches
the value-type representation of `Text` in every app (Python frozen
dataclass, Rust `struct` updated via `..e.clone()`, Swift `struct`,
OCaml record). Per-app idioms (`evolve`, `with`, record-update, etc.)
are implementation details; the spec describes inputs and outputs.

### Create a default tspan

`default_tspan() → Tspan` returns a tspan with empty `content`, no
overrides, and id `0`. Used by the Type Tool when it creates a new
`Text` element; the resulting `Text` holds a one-element tspan list
containing this value.

### Split at offset

`split(text, tspan_idx, offset) → (text', left_idx, right_idx)`

- Pre: `0 ≤ offset ≤ tspan.content.length`.
- `left_idx` and `right_idx` are each either a tspan index or
  nullable / absent when out of range (`None` in Rust/OCaml,
  `nil` in Swift, `None` in Python, `null` in test fixtures).
- If `offset == 0`: `text' == text`; `left_idx = tspan_idx - 1` or
  absent when `tspan_idx == 0`, `right_idx = tspan_idx`.
- If `offset == tspan.content.length`: `text' == text`;
  `left_idx = tspan_idx`, `right_idx = tspan_idx + 1` or absent
  when `tspan_idx` is the last index.
- Otherwise `text'` is a new `Text` whose tspan list equals
  `text`'s except that the tspan at `tspan_idx` is replaced by two
  tspans `left` and `right` sharing the original's attribute
  overrides, with `left.content == tspan.content[0:offset]` and
  `right.content == tspan.content[offset:]`. `left.id` equals the
  original's id; `right.id` is a fresh id (strictly greater than
  every id currently in `text`).

Split never triggers merge; callers that need both call both.

### Split across a range

`split_range(text, char_start, char_end) → (text', first_idx, last_idx)`

Returns a new `Text` whose tspan list exactly covers the character
range `[char_start, char_end)` of the input's concatenated content
with a contiguous run of tspans. Splits at each endpoint if needed.
`first_idx` and `last_idx` are indices into `text'`'s tspan list
(inclusive) when the range is non-empty; both are absent (null /
`None` / `nil`) when `char_start == char_end`.

### Merge adjacent equal

`merge(text) → text'`

Returns a new `Text` in which, for each adjacent pair of tspans
with identical full resolved attribute sets, the pair has been
replaced by a single tspan whose `content` is the concatenation.
The surviving (left) tspan keeps its id; the right tspan's id is
dropped. An empty tspan is merged away (its attributes cannot be
observed without content), unless it is a paragraph's marker:

- The marker of a paragraph that has letters stays, and no two
  tspans are merged across it. A marker that has letters of its own
  (some files write them there) is merged with nothing either.
- The marker of a paragraph with no letters goes with them, as such
  a paragraph draws nothing.

After `merge`, `text'` still satisfies the "at least one tspan"
invariant: a `text` whose concatenated content is empty returns a
`text'` with exactly one empty-content tspan, after the text's first
marker if it has one. So a text whose letters are all deleted keeps
its first paragraph's attributes for the letters typed next.

`test_fixtures/algorithms/tspan_merge.json` holds the cases.

### Put edited letters back

`reconcile(text, new_content) → text'`

Returns `text` with `new_content` as its letters: what a text-edit
session does with every key. The letters that did not change, at the
start and at the end, keep their tspans. The changed ones go to the
first tspan they touch, and to the one on their left at a boundary.
A paragraph's marker takes no letters: one typed at the very start
goes to the first tspan after it, and one typed between two
paragraphs ends the first. Letters deleted across a marker join the
two paragraphs, and the first one's marker stays. `merge` follows.

`test_fixtures/algorithms/tspan_reconcile.json` holds the cases.

### Insert tspans

`insert(text, char_pos, tspans) → text'`

Returns `text` with `tspans` put in at `char_pos`, each with a fresh
id: what a paste does. A tspan with `char_pos` inside it is split. At
a paragraph's end they go before the next marker, as a letter typed
there does. `merge` follows.

`test_fixtures/algorithms/tspan_insert.json` holds the cases.

### Concatenate contents

`concat_content(text) → string` returns the `Text`'s derived
content string: the concatenation of each tspan's `content` in
order. Pure; no `Text` is produced.

### Resolve an id to an index

`resolve_id(text, tspan_id) → int?` returns the current index of
the tspan with the given id, or `None` if no such tspan exists
(e.g. because it was dropped by `merge`). Callers that hold a
`TspanId` across edits use this to refresh their index before
other operations. O(n) in the tspan count; callers that care about
repeated lookups can cache.

## Selection

The existing selection model (see `SELECTION.md`) distinguishes
"object selected" from "inside a text-edit session". Both now
interact with tspans:

- **Object selection.** When a `Text` element is selected as an
  object (not in edit mode), the Character panel treats it as
  equivalent to a character-range selection covering every
  character. Writes apply uniformly.
  For **fill** on an object-selected `Text` (or `TextPath`):
  - **Fill summary (`Mixed`).** The Color panel and fill/stroke widget
    inspect the effective fill of every non-empty tspan. When all
    non-empty tspans resolve to the same `Fill?` (including `none`),
    that value is the element's uniform fill; when any two non-empty
    tspans differ, the fill summary is **Mixed**. An empty text
    reports its element-level `fill`.
  - **Choosing a fill** (Color panel, Swatches, swatch library,
    Eyedropper, `/` none, reset defaults, fill/stroke swap) applies
    to every letter: it sets the element's `fill`, clears every
    tspan's own `fill` override to inherit (`null`), and runs `merge`
    so adjacent tspans that differed only in fill collapse.
  - **Colour edits and fill-opacity edits** (`invert`, `complement`,
    `grayscale`, and fill-opacity changes) act on each range's own
    colour: they transform the element's `fill` (when present) and
    each tspan's explicit paint override independently, leave
    explicit `"none"` overrides as `"none"`, apply identity omission
    against the transformed element `fill`, and run `merge`.

  For **stroke** on an object-selected `Text` (or `TextPath`):
  - **Stroke summary.** The same rule, over the ranges' effective strokes,
    property by property: the Stroke panel shows the width every letter has,
    and an empty field where two differ.
  - **Choosing a stroke colour** applies to every letter: it sets the colour of
    the element's stroke and of each range's own stroke, and a range that said
    `"none"` goes back to inherit. **Choosing none** clears the element's
    stroke and every range's own.
  - **An edit of one property** (width, cap, join, miter limit, dashes,
    alignment, opacity) sets that property on the element's stroke and on each
    range's own, and leaves an explicit `"none"` as it is.
  - After any of them a range's stroke that is equal to the element's is
    dropped to inherit, and `merge` is run.
- **Character-range selection** (inside a text-edit session). The
  selection is a `(char_start, char_end)` pair over the Text's
  concatenated content. Reads/writes use `split_range` + `merge` to
  operate on contiguous tspans. This applies to the **Color panel**
  as well as the Character panel when fill is on top: the Color
  panel summarises the effective fills of the tspans covering
  `[char_start, char_end)` (showing **Mixed** when letters in the
  range differ), and a fill write sets `Tspan.fill` over
  `[char_start, char_end)` alone (preserving each range's fill
  opacity on a colour pick, setting `"none"` on clear, omitting
  overrides that match `Text.fill`, and merging). Stroke writes
  continue to act on the element's stroke.
- **Caret only** (`char_start == char_end`). The Character and Color
  panels are enabled; fill writes (when fill is on top) and Character
  panel writes go to the text-edit session's next-typed-character
  state (see below), not to the document. At a bare caret the Color
  panel reads the pending fill override when one is primed, else the
  effective fill of the character to the left of the caret (or the
  start of the text at offset 0).

## Hit testing

`hit_test(text, x, y) → (tspan_idx, offset)?` returns the character
closest to the point `(x, y)` in the element's local coordinates,
expressed as a `(tspan_idx, offset)` pair. Uses the platform font
measurer (Qt / Cairo / NSAttributedString / canvas). Returns `None`
outside the element's bounding box.

`tspan_fragments(text, tspan_idx) → list<rect>` returns one
bounding rect per rendered line fragment of the tspan. For point
text, or for an area-text tspan that fits entirely on one visual
line, the list has one entry. For an area-text tspan that wraps,
the list has one rect per visual line the tspan occupies, in
reading order. Rects are in the element's local coordinates.

Callers that need a single bounding box take the union themselves.
The Touch Type tool operates on single-glyph tspans, which never
wrap, so it consumes the first (and only) fragment directly.

`hit_test` uses the layout produced by the rendering algorithm
below; both must agree so the character the user clicks matches
the character that was rendered.

## Rendering

`text_layout` (and its per-app equivalents in Rust, Swift, OCaml)
becomes a **segmented measurer**: instead of measuring a single
string with a single font, it walks the tspan list in reading
order, measuring each tspan with its effective attributes.

This is a real subsystem change, not a data-model tweak. All four
native apps' text-layout modules must be extended or rewritten to
honor per-tspan attributes.

### Segmented measurement

The platform measurer is parameterised by the tspan's effective
attributes instead of being a fixed closure:

- Old signature: `measure(s: string) -> float`
- New signature: `measure(tspan: Tspan, s: string) -> advance` where
  `advance` carries the horizontal run length, ascent, and
  descent for the measured substring using the tspan's effective
  `font_family`, `font_size`, `font_weight`, `font_style`,
  `letter_spacing`, `jas_kerning_mode`, and
  `jas_fractional_widths`.

Per-app, this is backed by `QFontMetricsF` (Qt / Python), `Cairo`
(Rust), `NSAttributedString` (Swift), or the platform canvas
measurer (OCaml), each selected with a per-call font descriptor.

### Line metrics

For each visual line, the layout records:

- `ascent` = max of the measured ascent of every tspan fragment on
  the line.
- `descent` = max of measured descents.
- `line_height` = `(ascent + descent) * text.line_height_multiplier`
  where the multiplier is the tspan's effective `line_height` or
  the Text-level default (1.2 if neither is set).

Lines are positioned with baselines at cumulative `line_height`
offsets from the element's top-left layout origin; the first
line's baseline is at `top + ascent_of_line_0`.

### Horizontal advance within a line

The cursor starts at the line's left edge (x = 0 for point text,
x = 0 within the area rectangle for area text). For each tspan
fragment on the line:

1. Add the tspan's `dx` override, if any, to the cursor (a one-time
   nudge at the tspan's leading edge).
2. For each character, place its glyph at the current cursor,
   advance the cursor by the measured character advance (which
   already includes `letter_spacing`).
3. If the tspan has a non-identity `transform`, the glyphs render
   through that transform in local coordinates, but the cursor
   continues to advance as if the transform were identity (SVG
   semantics — transform on a tspan does not push following
   tspans).

### Rotation

A tspan's `rotate: θ` rotates each glyph around its own origin
point (baseline start of the glyph cell). The cursor advances in
the un-rotated direction, matching SVG's `rotate` attribute
semantics. This is distinct from `transform: rotate(...)`, which
applies the rotation to the tspan as a whole.

### Decoration beside a shift or a turn

An underline or strike-through is drawn in its **glyph's frame**. The
glyph's baseline shift moves it, whether the element or the tspan
declares the decoration. A shift can be a range's own `baseline-shift`
or an element's super, sub or numeric shift. Under turned glyphs (a
range's or the element's character rotation), each glyph's piece of the
decoration turns with that glyph, about the glyph's baseline origin, so
the line breaks into one short stroke per glyph. A stroke is cut
wherever the size, the shift or the angle changes. Its offset and
thickness come from its own run's size: an underline at baseline +
0.12 × size, a strike-through at baseline − 0.3 × size, max(0.07 × size,
1) wide.

This is what both browser engines draw for the same SVG (Blink and
WebKit, measured 2026-10-19 on one fixture: an element underline over a
`baseline-shift` tspan, a tspan's own underline with the same shift, an
element underline over a `rotate` tspan, and over a `dy` tspan; the
engines agreed on all four; the SVG and both renders are in
`docs/evidence/decoration_browser/`). CSS's rule for HTML, where a decoration
stays at the position of the box that declares it, does **not** apply
to SVG's `baseline-shift` in either engine.

### Wrapping (area text only)

Word-wrap uses the same whitespace-run break model as today. The
wrap point is computed using segmented widths — a word spanning a
tspan boundary uses each side's effective advance. Tspan
boundaries themselves are not preferred break points.

A tspan with `jas_no_break = true` is treated as atomic: if the
whole tspan's content does not fit on the remaining line, the
layout breaks before the tspan and places it on the next line. If
the tspan still doesn't fit on a fresh line, it overflows rather
than break at character boundaries.

A tspan with `jas_no_break` unset whose content alone exceeds the
area width breaks at character boundaries as a last resort, same
as today.

### TextPath

`TextPath` gains full tspan parity: a non-empty `tspans: list<Tspan>`
field (with the same migration rules as `Text` — string factory,
`content` accessor, default-tspan normalization), the full set of
element-wide extended attribute slots, and the same `style_name`
sidecar. Glyphs laid out along the path are measured with their
tspan's effective attributes via the segmented measurer; the path's
arc-length parameterisation is unchanged, but each glyph's advance
now comes from the per-tspan measurer rather than a single font.

Touch Type remains inert on TextPath in v1 (see `TOOLS.md`) — this
is a separate scope decision orthogonal to the data model. The
data model is ready; Touch Type simply does not target TextPath
glyphs yet.

Primitives (`split`, `split_range`, `merge`, `resolve_id`,
`concat_content`, `tspan_fragments`, `hit_test`) all apply to
TextPath as they do to Text, with their signatures taking
`TextPath` values instead.

## Text-edit session integration

The existing `TextEditSession` (see `TOOLS.md` → Type Tool) holds
the caret and selection as character offsets into `Text.content`.
It is extended as follows:

- Caret becomes a `(tspan_idx, offset_within_tspan)` pair
  internally; external APIs accept and return the equivalent
  character offset for compatibility.
- **Typing at a caret.** The inserted character(s) are appended
  into the tspan containing the caret (to the left of the caret if
  the caret is on a boundary; i.e. new text inherits the attributes
  of the previous character). If the caret is at the very start of
  the element (index 0 of tspan 0), the next-typed-character state
  is consulted.
- **Next-typed-character state.** The session tracks a pending
  attribute override carried forward from the last panel write
  with zero-width selection. It is consumed on the next insertion,
  which creates a new tspan if needed. This state lives only in
  the in-memory `TextEditSession`; it is **not** persisted to the
  document. An empty-content tspan is never used to carry it: an
  empty tspan that is no paragraph's marker is merged away on every
  commit per Invariant #5.
  Saving a document with a pending next-typed-character state
  drops that state; on reload, the caret (and the pending state
  with it) are gone, and the user starts fresh.
- **Deletion across a tspan boundary.** After deletion, run `merge`
  to collapse now-adjacent equal tspans.
- **Cut / copy.** The clipboard carries the selection in three
  formats simultaneously so each paste target can pick the form it
  understands:
  - `application/x-jas-tspans` — a JSON object
    `{"tspans": [Tspan, …]}` carrying the selected tspan sub-list
    verbatim (with `id` stripped, since ids are per-Text and don't
    cross elements). Preferred by jas apps.
  - `image/svg+xml` — an SVG fragment `<text><tspan>…</tspan>…</text>`
    with the same tspans serialized per the SVG serialization
    rules: each `<tspan>` is byte-for-byte what the document writer
    emits (lengths in their units, a size in px, `transform`), under a
    root `<text xmlns="http://www.w3.org/2000/svg"
    xmlns:jas="urn:jas:1" xml:space="preserve">` that declares the
    `jas:` prefix (a namespace-aware reader refuses an undeclared
    one). It is read as a document is: the first `<text>` at or under
    the root, a bare length in user units (px). Preferred by other
    SVG-aware apps.
  - `text/plain` — the concatenated `content` of the selected
    range. Used as a last resort by unrelated text editors.
- **Paste.** On paste, the session reads the clipboard in
  preference order: `application/x-jas-tspans` > `image/svg+xml` >
  `text/plain`. A `jas:tspans` paste inserts the tspan list at the
  caret, splitting the host tspan if needed; fresh ids are
  assigned to the pasted tspans (they come from a different `Text`
  element). An SVG paste parses the fragment, flattens nested
  tspans, and inserts as above. A plain-text paste inserts the
  text into the host tspan inheriting its attributes.
- **Undo.** One undo unit per commit (same as today); splits /
  merges performed within a commit are part of the same unit.

## Character attribute writes (from panels)

Algorithm for applying an attribute `a = v` to a character range
`[char_start, char_end)` in a `Text`:

1. `text = split_range(text, char_start, char_end)` — now the
   targeted tspans are contiguous and exactly cover the range.
2. For each targeted tspan, set `tspan.a = v` (override). A
   paragraph's marker inside the range is passed over: it holds no
   letter.
3. Apply the identity-omission rule: if any targeted tspan's new
   override now equals the parent's effective value, set it to
   null.
4. `text = merge(text)` — collapse newly-equal adjacent tspans.
5. Emit an undo unit.

This algorithm is the same for every Character-panel write and for
per-range `fill` writes from the Color panel (and the
`set_character_attribute` op with `attribute: "fill"`). The panel
does not need special cases per attribute.

## Touch Type tool (cross-reference)

Touch Type (see `TOOLS.md`) uses tspans to persist per-glyph
transforms:

- Tap selects one glyph inside the currently selected `Text`
  element. Selection is stored as `(tspan_id, offset_within_tspan)`
  identifying the glyph's left edge — the stable id form so the
  selection survives edits that renumber tspan indices elsewhere
  in the element. The glyph itself is the single character at that
  offset. Callers resolve the id to a current index via
  `resolve_id` before each operation; if `resolve_id` returns
  `None`, the selection is cleared.
- On first transform commit (pointer-up of a gesture that changes
  any attribute), `split_range` is used to isolate the glyph into
  its own solo tspan, preserving all surrounding attribute values.
- Attribute writes (baseline_shift, rotate, scales, dx) go through
  the per-range algorithm above on the glyph's one-character range.
- When all touch-type attributes on a solo tspan have returned to
  identity, the next commit's `merge` collapses it back into its
  neighbours.

## Migration

**Field change.** `Text` loses its `content: string` field and gains
`tspans: list<Tspan>` (ordered, non-empty).

| App | Representation |
|-----|----------------|
| Python | `tspans: tuple[Tspan, ...]` on the frozen dataclass |
| Rust   | `pub tspans: Vec<Tspan>` on `TextElem` |
| Swift  | `let tspans: [Tspan]` on `struct Text` |
| OCaml  | `tspans : tspan list` in the record |

**Read accessor.** Every app exposes a read-only `content` accessor
that returns the derived concatenation (`concat_content(text)`):

| App | Surface |
|-----|---------|
| Python | `@property` `content -> str` on `Text` |
| Rust   | `pub fn content(&self) -> String` on `TextElem` |
| Swift  | `var content: String { get }` computed property |
| OCaml  | `val content : text -> string` |

Read call sites (`text.content`, `t.content`, `content t`, etc.)
keep working unchanged.

**Constructor invariant.** The `Text` constructor accepts `tspans`;
if an empty list is supplied, it is normalized to
`[default_tspan()]` (one empty-content tspan with id `0`) so the
"at least one tspan" invariant always holds at runtime. A non-
empty list is stored verbatim.

**Convenience factory.** Every app provides a string-based factory
that creates a `Text` with exactly one tspan holding the given
string:

| App | Factory |
|-----|---------|
| Python | `Text.from_string(content, ...)` classmethod |
| Rust   | `TextElem::from_string(content, ...)` associated fn |
| Swift  | `Text(content: String, ...)` convenience init |
| OCaml  | `Text.of_string : string -> ... -> text` |

The factory builds the tspan via `default_tspan()` and sets its
`content`. SVG import uses the factory whenever the source `<text>`
has no `<tspan>` children (so textually flat inputs produce a
textually flat internal representation). Legacy call sites that
construct with a bare content string migrate to this factory.

**Call-site migration.** Callers that wrote `Text(content="Hi", ...)`
become `Text.from_string("Hi", ...)` — a mechanical rename the
compiler catches in typed languages and the test suite catches in
Python. Callers that **read** `text.content` need no change.

**SVG round-trip.** Pre-Tspan documents (`<text>Hello</text>` with
no `<tspan>` children) load to a `Text` with one default tspan whose
`content = "Hello"` and zero overrides. On export, a `Text` whose
sole tspan has zero overrides emits `<text>…</text>` without a
`<tspan>` wrapper. Net effect: on-disk SVG is textually unchanged
after a round-trip of a pre-Tspan document.

**`text_decoration` type widening.** The existing `Text.text_decoration`
field is widened from `string` to `set<string>` for parity with the
tspan slot (so inheritance resolves consistently). On import, a
legacy string value parses to a set: `"none"` → `{}`, `"underline"`
→ `{"underline"}`, `"underline line-through"` →
`{"underline", "line-through"}`. On export, the set serializes to a
space-separated string (`""`, `"underline"`, `"underline line-through"`);
an empty set serializes as the attribute being omitted (equivalent
to the CSS default of `none`). Legacy call sites that passed
`text_decoration="underline"` as a string migrate to passing the
one-element set; the compiler / type checker catches this in typed
languages.

## Cross-language implementation checklist

The CLAUDE.md language order is Rust → Swift → OCaml → Python.
Flask does not render canvas text today and is out of scope for
the Tspan B.3-B.6 sequence; it reappears in Phase 3 when the
Character panel is wired up.

Per app:

- [ ] **Data model.** Add the `Tspan` type. Extend both `Text` and
  `TextPath` with the new attribute slots and an ordered tspan
  list (non-empty invariant).
- [ ] **Serialization.** SVG read/write of the tspan list, the
  `jas:` namespace, identity-omission rule, pre-Tspan round-trip.
- [ ] **Primitives.** `default_tspan`, `split`, `split_range`,
  `merge`, `concat_content`, `tspan_bounds`, `hit_test`.
- [ ] **Layout and rendering.** Rewrite the app's `text_layout`
  module into a segmented measurer per the Rendering section:
  per-tspan effective-attribute measurement, line ascent/descent
  from the max over tspan fragments on each line, `dx`/`transform`/
  `rotate` handled per-tspan, wrapping with `jas_no_break`. Canvas
  draws tspans with their effective attributes; transforms and
  rotations apply in local coordinates.
- [ ] **Text-edit session.** Caret as `(tspan_idx, offset)`
  internally; typing / deletion / cut / copy / paste behave per the
  session section above; next-typed-character state.
- [ ] **Undo.** Tspan splits and merges are part of the enclosing
  commit's undo unit.
- [ ] **Tests.** The cross-language fixtures in
  `workspace/tests/tspan/` must pass.

## Open questions

_None remain at the time of writing — all initial strawmen have
been resolved. Add new questions here as they arise during the
per-app implementation (B.3-B.6)._
