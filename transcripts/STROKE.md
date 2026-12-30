# Stroke

> **History.** What jas does is now written in [specification/PANELS.md](../specification/PANELS.md) and [specification/STROKES.md](../specification/STROKES.md). Where they disagree with this page, they are right.

The Stroke panel edits the stroke attributes of the selected path(s).
This document is the requirements description from which
`workspace/panels/stroke.yaml` is generated.

## Overview

The Stroke panel is one tab in a tabbed panel group (alongside
Properties); the tabbed-group container is specified elsewhere. This
document covers only the Stroke tab.

The panel edits stroke attributes on the selected elements: weight,
cap style, join style with miter limit, stroke alignment, dash
pattern, arrowheads with per-end shape and scale, arrow alignment,
and a variable-width profile. All ten controls read from and write to
the flat `state.stroke_*` surface, which is the single source of
truth; the panel's own `panel.*` fields mirror `state.*` for
binding convenience and are re-initialised from `state.*` each time
the panel opens.

When no path is selected, the panel still binds the defaults — edits
become the new-path defaults for future draws. When a path (or paths)
is selected, edits apply immediately to the selection. Selection-
independent controls (like the profile dropdown) always behave the
same.

Several fields are conditionally disabled:

- The miter-limit input is disabled when the join style is round or
  bevel.
- All six dash / gap inputs are disabled while the Dashed Line
  checkbox is off. Their values persist and reappear when
  re-enabled.
- When `state.stroke_brush != null`, the brush takes over most of
  the native stroke pipeline. The cap, join (and miter limit), dash
  (and the six dash/gap inputs), arrowheads (start/end + scale +
  link + arrow alignment), and profile (+ flip + reset) controls all
  disable. `WEIGHT_INPUT`, the active stroke colour, and
  `ALIGN_*_BUTTON` (for Calligraphic and Bristle brush types only)
  remain live since the brush renderer consumes them. Disabled
  values persist and reappear when the brush is removed via the
  Brushes panel's `REMOVE_BRUSH_STROKE_BUTTON`. See
  `transcripts/BRUSHES.md` § Stroke styling interaction for the
  per-brush-type breakdown.

## Controls

- `WEIGHT_INPUT` — `number_input`. Stroke weight in points;
  non-negative, decimals allowed. Committed on Enter or blur. Paired
  with a literal `"pt"` unit suffix.

- `CAP_BUTT`, `CAP_ROUND`, `CAP_SQUARE` — three mutually exclusive
  `icon_button`s for line cap style. Exactly one is checked. Icons
  are `cap_butt`, `cap_round`, `cap_square`. Default `CAP_BUTT`.

- `JOIN_MITER`, `JOIN_ROUND`, `JOIN_BEVEL` — three mutually
  exclusive `icon_button`s for line join style. Exactly one is
  checked. Icons are `join_miter`, `join_round`, `join_bevel`.
  Default `JOIN_MITER`.

- `MITER_LIMIT_INPUT` — `number_input`. Miter length / stroke width
  ratio. When the ratio of a miter join exceeds this value, the join
  auto-converts to bevel. Range ≥ 1. Disabled when `panel.join` is
  not `miter`.

- `ALIGN_CENTER`, `ALIGN_INSIDE`, `ALIGN_OUTSIDE` — three mutually
  exclusive `icon_button`s for stroke alignment relative to the
  path. `ALIGN_INSIDE` and `ALIGN_OUTSIDE` behave identically to
  `ALIGN_CENTER` on open paths. Default `ALIGN_CENTER`.

- `DASHED_CHECKBOX` — `checkbox` enabling the dash pattern.

- `EVEN_DASH_PRESET` — `icon_button` that turns dashing on and sets
  pair 1 to dash=12 gap=12, pairs 2/3 null.

- `DASH_DOT_PRESET` — `icon_button` that turns dashing on and sets
  pair 1 to dash=12 gap=6, pair 2 to dash=0 gap=6 (a dot with
  round caps), pair 3 null.

- `DASH_1`, `GAP_1`, `DASH_2`, `GAP_2`, `DASH_3`, `GAP_3` — six
  `number_input`s arranged as three dash/gap pairs under small
  literal labels ("dash" / "gap"). Pair 1 defaults to 12 / 12;
  pairs 2 and 3 default to null (blank, meaning unused). All six
  are disabled while `DASHED_CHECKBOX` is unchecked; values persist.

- `START_ARROWHEAD`, `END_ARROWHEAD` — two `select`s over the same
  list of 15 arrowhead shapes (see Arrowhead shapes below).

- `SWAP_ARROWHEADS_BUTTON` — `icon_button` that exchanges the start
  and end arrowhead selections, swapping both the shape and the
  scale value.

- `START_SCALE`, `END_SCALE` — two `combo_box`es for arrowhead
  scale as a percentage of stroke weight. Presets: 50, 75, 100, 150,
  200, 300, 400. Free numeric entry is allowed, minimum 1 %.
  Default 100 %.

- `LINK_SCALES_TOGGLE` — `icon_button` (chain icon). When active,
  changing either `START_SCALE` or `END_SCALE` updates both to the
  same value. Default off.

- `ARROW_TIP_AT_END`, `ARROW_CENTER_AT_END` — two mutually exclusive
  `icon_button`s for arrow alignment mode (see `panel.arrow_align`).
  Default `ARROW_TIP_AT_END`.

- `PROFILE_DROPDOWN` — `select` over six variable-width profile
  options (see Stroke profile below). Default `uniform`.

- `FLIP_PROFILE_BUTTON` — `icon_button` that toggles
  `panel.profile_flipped`. Only visually meaningful for asymmetric
  profiles (`taper_start`, `taper_end`).

- `RESET_PROFILE_BUTTON` — `icon_button` that restores `profile =
  uniform` and `profile_flipped = false` in one click.

## Layout

Strings in quotes are literal labels. Bare identifiers are widget IDs.

```yaml
panel:
- .row:                                          # weight
  - "Weight"
  - WEIGHT_INPUT
  - "pt"
- .row:                                          # cap style
  - "Cap"
  - CAP_BUTT
  - CAP_ROUND
  - CAP_SQUARE
- .row:                                          # join style + miter limit
  - "Corner"
  - JOIN_MITER
  - JOIN_ROUND
  - JOIN_BEVEL
  - "Limit"
  - MITER_LIMIT_INPUT
- .row:                                          # alignment
  - "Align Stroke"
  - ALIGN_CENTER
  - ALIGN_INSIDE
  - ALIGN_OUTSIDE
- .row:                                          # dashed line + presets
  - DASHED_CHECKBOX
  - EVEN_DASH_PRESET
  - DASH_DOT_PRESET
- .row:                                          # dash/gap pattern (3 pairs)
  - DASH_1 (under "dash")
  - GAP_1  (under "gap")
  - DASH_2 (under "dash")
  - GAP_2  (under "gap")
  - DASH_3 (under "dash")
  - GAP_3  (under "gap")
- .row:                                          # arrowheads (start / end / swap)
  - "Arrowheads"
  - START_ARROWHEAD
  - END_ARROWHEAD
  - SWAP_ARROWHEADS_BUTTON
- .row:                                          # scale (start / end / link)
  - "Scale"
  - START_SCALE
  - END_SCALE
  - LINK_SCALES_TOGGLE
- .row:                                          # arrow align
  - "Align"
  - ARROW_TIP_AT_END
  - ARROW_CENTER_AT_END
- .row:                                          # profile (dropdown + flip + reset)
  - "Profile"
  - PROFILE_DROPDOWN
  - FLIP_PROFILE_BUTTON
  - RESET_PROFILE_BUTTON
```

## Panel menu

- **Butt Cap** (checkmark if active) — sets `panel.cap = butt`.
- **Round Cap** (checkmark if active) — sets `panel.cap = round`.
- **Square Cap** (checkmark if active) — sets `panel.cap = square`.
  The three cap items form a radio group mirroring
  `CAP_BUTT` / `CAP_ROUND` / `CAP_SQUARE`.
- ----
- **Miter Join** (checkmark if active) — sets `panel.join = miter`.
- **Round Join** (checkmark if active) — sets `panel.join = round`.
- **Bevel Join** (checkmark if active) — sets `panel.join = bevel`.
  The three join items form a radio group mirroring
  `JOIN_MITER` / `JOIN_ROUND` / `JOIN_BEVEL`.
- ----
- **Close Stroke** — dispatches `close_panel` with
  `params: { panel: stroke }`, hiding the Stroke tab.

## Dashed line and the dash pattern

The dash pattern is six numeric values arranged as three consecutive
dash/gap pairs. The effective SVG `stroke-dasharray` is built left to
right from the non-null pairs only: if pairs 2 and 3 are null, only
pair 1 contributes. A zero-length dash produces a dot that is visible
when the cap style is `round` or `square` (and invisible when the cap
is `butt`, which is the source of the dot-dash preset's reliance on
round caps).

`DASHED_CHECKBOX` acts as the master switch:

- When unchecked, `stroke-dasharray` is omitted from the element and
  all six dash/gap inputs are disabled. The values are preserved in
  `panel.dash_1…gap_3` so the previous pattern reappears on
  re-check.
- When checked, the six inputs are enabled and the dash pattern is
  applied.

Pair 1 always has numeric defaults (12 / 12); pairs 2 and 3 default
to null. A blank input in pair 2 or 3 means the pair does not
contribute to the dash array. Pair 1 cannot be blank — clearing
`DASH_1` or `GAP_1` falls back to its default.

The two preset buttons (`EVEN_DASH_PRESET`, `DASH_DOT_PRESET`)
enable dashing and overwrite the dash/gap values in a single click:

| Preset    | pair 1    | pair 2    | pair 3 |
|-----------|-----------|-----------|--------|
| Even dash | 12 / 12   | null      | null   |
| Dash-dot  | 12 / 6    | 0 / 6     | null   |

## How a stroke is drawn

In this order, on every kind of shape:

1. **Cut short.** A stroke with an arrowhead ends inside the head or at its base, so
   that it does not show past the tip. The cut end is square whatever the cap: the
   head covers it. Every other end has its cap: the end with no head, the ends of the
   path's other pieces, and the ends of every dash (so the dots of the dash-dot preset
   are there beside a head). Where the heads are longer than the path, the heads are
   drawn and no line.
2. **The line.** One line along the path (with `stroke-dashoffset` shifting where
   the dash pattern begins, modulo the full dash cycle); or, with *Align dashes to
   corners*, one for each dash (`DASH_ALIGN.md`), on any shape: a box, an ellipse (its
   corners are its four ends), a polygon, a live shape — dashes aligned to anchors take
   no offset (`stroke-dashoffset` is ignored when anchor-alignment is active); or, with
   a width profile, the outline of the profile, filled.
3. **The side.** Inside and outside are for a closed path, one whose every part ends
   where it began. The line is drawn twice as wide and the other side is cut away.
   What is inside is what the shape's fill rule says, so on the edge of a hole the
   inside is the far side of it. On an open path both are the middle: a line, a
   polyline, a path with any part open. The box of a shape goes by the same rule.
4. **The arrowheads**, in the stroke's colour, at the ends of a line, a polyline and a
   path.

A brush takes the place of all four (BRUSHES.md, Stroke styling interaction), and
where there is no stroke there is no brush either. Either way the stroke is on top of
the fill.

`test_fixtures/paint/strokes.json` holds a shape for each of these, beside the same
picture made of plain strokes and fills; the web, the Mac and Windows compare the two
by their pixels.

## Arrowhead shapes

The 15 shapes (identical option list for both `START_ARROWHEAD` and
`END_ARROWHEAD`):

| Shape                | Appearance |
|----------------------|------------|
| `none`               | no arrowhead (default) |
| `simple_arrow`       | filled triangle |
| `open_arrow`         | unfilled triangle |
| `closed_arrow`       | filled triangle with bar at base |
| `stealth_arrow`      | sharp swept-back chevron, filled |
| `barbed_arrow`       | curved swept-back, filled |
| `half_arrow_upper`   | upper half of filled triangle |
| `half_arrow_lower`   | lower half of filled triangle |
| `circle`             | filled disk |
| `open_circle`        | outline circle |
| `square`             | filled square |
| `open_square`        | outline square |
| `diamond`            | filled rhombus |
| `open_diamond`       | outline rhombus |
| `slash`              | perpendicular line across the path |

The renderer flips shapes so they point outward from each end — the
same shape value, selected for start vs end, produces a mirrored
rendering as appropriate.

**Their form.** The unit is the stroke's width times the scale of that end
(100 % is 1). The tip is at 0,0 and the path comes from the left, so the head
lies at negative x; y runs down.

| Shape | Outline | Cut |
|---|---|---|
| `simple_arrow` | 0,0; -4,-2; -4,2; closed | 4 |
| `open_arrow` | -4,-2; 0,0; -4,2; open | 4 |
| `closed_arrow` | as `simple_arrow` (the bar at its base has no area and is not seen) | 4 |
| `stealth_arrow` | 0,0; -4.5,-1.8; -3,0; -4.5,1.8; closed | 3 |
| `barbed_arrow` | 0,0; a curve by -2,-0.5 and -3.5,-1.5 to -4.5,-2; -3,0; -4.5,2; a curve by -3.5,1.5 and -2,0.5 to 0,0 | 3 |
| `half_arrow_upper` | 0,0; -4,-2; -4,0; closed | 4 |
| `half_arrow_lower` | 0,0; -4,0; -4,2; closed | 4 |
| `circle`, `open_circle` | radius 2 round -2,0 | 4 |
| `square`, `open_square` | 0,-2; -4,-2; -4,2; 0,2; closed | 4 |
| `diamond`, `open_diamond` | 0,0; -2.5,-2; -5,0; -2.5,2; closed | 2.5 |
| `slash` | 0.5,-2; -0.5,2; open | 0.5 |

The line itself ends "Cut" units before the end of the path, and the head
takes over from there. The head is turned to the straight line from the
place of the cut to the end of the path, not to the last handle. A filled
head has the colour and the opacity of the stroke and no line. `open_…`
and `slash` have a line of 1 pt in that colour, whatever the stroke's
width, with butt ends and mitred corners, and are white inside.
With `center_at_end` the head is moved on by half its length, and the cut
is shorter by as much.

`SWAP_ARROWHEADS_BUTTON` exchanges the two ends, shape and scale; it does
not toggle `LINK_SCALES_TOGGLE`. With elements selected, each selected stroke
exchanges its OWN two (the op `swap_selection_arrowheads`), so a second press
gives a mixed selection back. An element without a stroke gets none, a stroke
without arrowheads stays as it is, and a text's ranges have none to exchange.
The next line's stroke does not change. One press is one undo step, and none
when nothing changes. With nothing selected the default stroke's two ends
change places, as the panel shows them, and with no default stroke the panel's
own two. (Until 2026-12-23 every selected stroke, and the next line's, took
the first one's ends, exchanged; an element without a stroke got one.)

Arrow alignment (`panel.arrow_align`) governs where the arrowhead
sits relative to the path endpoint:

- `tip_at_end` (default) — arrowhead tip is at the endpoint; body
  extends inward along the path.
- `center_at_end` — the middle of the arrowhead is at the endpoint,
  and its tip is beyond. The line ends at the base of the head, as
  it does with the tip at the end.

## Stroke profile

`PROFILE_DROPDOWN` selects a variable-width profile applied along
the path's length. On a path of several pieces (a ring and its hole, two lines in one
path) the whole profile runs over each piece, from where it begins to where it ends, each
with two ends and caps of its own, as dashes do; nothing is painted between the pieces. A
move begins a piece, and so does whatever is drawn right after a close. The pieces are
painted as one shape, so a faded stroke is no darker where two of them cross. A piece of
no length has no outline.

| Profile       | Shape |
|---------------|-------|
| `uniform`     | constant width (default) |
| `taper_both`  | tapers at both ends |
| `taper_start` | tapers at the start end |
| `taper_end`   | tapers at the end end |
| `bulge`       | wider in the middle |
| `pinch`       | narrower in the middle |

**The points.** With h half the stroke's width, left and right alike,
the width points are: taper_both 0 at t = 0, h at 0.5, 0 at 1;
taper_start 0 at 0, h at 1; taper_end h at 0, 0 at 1; bulge h at 0,
1.5 h at 0.5, h at 1; pinch h at 0, 0.5 h at 0.5, h at 1; uniform has
none. Flipped, each t becomes 1 − t.

**Which side is which.** Both numbers of a width point are measured
from the path outward, in points, so the line is as thick as their
sum. `width_left` lies on the RIGHT hand of one who walks along the
path as it is seen on the page: below a line drawn from left to right,
to the left of a line drawn downwards. `width_right` lies on the other
side. Between two points each width goes over smoothly, not evenly:
with k from 0 to 1 between them, by the part 3k² − 2k³. Before the
first point and after the last the width stays as it is there. With an
arrowhead the profile runs over the line as already shortened for the
head, and the cut end at the head has no cap. At the other ends a butt
cap adds nothing, a square cap reaches out by half the sum of the two
widths, a round cap is a half circle with that half sum as its radius
round the end of the path itself, also where the two widths differ;
where the sum is 0.1 pt or less there is no cap.

`FLIP_PROFILE_BUTTON` toggles `panel.profile_flipped`, mirroring
the profile along the path. Only asymmetric profiles
(`taper_start`, `taper_end`) render differently when flipped.

`RESET_PROFILE_BUTTON` sets `profile = uniform` and
`profile_flipped = false` in a single click.

## Panel state

All panel state mirrors the `state.stroke_*` surface and is
re-initialised from it on panel open (see `init:` in the yaml):

| Panel key                | Source state key                 |
|--------------------------|----------------------------------|
| `panel.weight`           | `state.stroke_width`             |
| `panel.cap`              | `state.stroke_cap`               |
| `panel.join`             | `state.stroke_join`              |
| `panel.miter_limit`      | `state.stroke_miter_limit`       |
| `panel.align_stroke`     | `state.stroke_align`             |
| `panel.dashed`           | `state.stroke_dashed`            |
| `panel.dash_1…gap_3`     | `state.stroke_dash_1…gap_3`      |
| `panel.start_arrowhead`  | `state.stroke_start_arrowhead`   |
| `panel.end_arrowhead`    | `state.stroke_end_arrowhead`     |
| `panel.start_arrowhead_scale` | `state.stroke_start_arrowhead_scale` |
| `panel.end_arrowhead_scale`   | `state.stroke_end_arrowhead_scale`   |
| `panel.link_arrowhead_scale`  | `state.stroke_link_arrowhead_scale`  |
| `panel.arrow_align`      | `state.stroke_arrow_align`       |
| `panel.profile`          | `state.stroke_profile`           |
| `panel.profile_flipped`  | `state.stroke_profile_flipped`   |

Every widget commit fires two effects: a `set_panel_state` for the
mirror key and a `set` for the corresponding `state.stroke_*` key.
This dual-write keeps the panel's immediate visual state and the
document's authoritative state in sync without round-tripping through
a re-init.

## SVG attribute mapping

Attributes are written onto the selected path element:

| Control                 | SVG / CSS |
|-------------------------|-----------|
| Weight                  | `stroke-width` |
| Cap (butt / round / square) | `stroke-linecap` |
| Join (miter / round / bevel) | `stroke-linejoin` |
| Miter limit             | `stroke-miterlimit`, always written, 10 too: another program takes 4 where nothing is said |
| Dashed + pattern        | `stroke-dasharray` = the non-null dash/gap pairs, flattened left-to-right; omit when dashed=false |
| Dash offset (SVG-only)  | `stroke-dashoffset` (omitted when 0; ignored when dashes are aligned to anchors) |
| Align stroke            | `jas:stroke-align="inside"` or `"outside"`, nothing for center. SVG has no inside or outside stroke, so another program draws it on the middle of the path |
| Start / End arrowhead   | `jas:start-arrow`, `jas:end-arrow` = the name of the head; no SVG markers |
| Arrowhead scale         | `jas:start-arrow-scale`, `jas:end-arrow-scale` = percent, a bare number |
| Arrow align             | `jas:arrow-align` = `center_at_end`, nothing for `tip_at_end` |
| Profile                 | its points, as `jas:width-points` (below); the name of the profile is not in the file |

**Arrowheads.** A line's arrowheads are written in the file as
attributes of jas on the shape itself: `jas:start-arrow` and
`jas:end-arrow` hold the name of the head (one of the names in the
list of arrowheads, such as `simple_arrow`), `jas:start-arrow-scale`
and `jas:end-arrow-scale` its size in percent as a bare number, and
`jas:arrow-align` is `center_at_end` or `tip_at_end`. What has its
default value is not written: no head, 100, `tip_at_end`. A name that
jas does not know is read as no head. SVG markers are not used for it:
a `marker-start` or `marker-end` on a shape gives it no arrowhead, and
the notice names it as "marker" when the file holds that marker.

**Width points.** The width points of a line or a path are saved as
`jas:width-points="0,1.5,2.25 0.5,0,4"`: one group for each point, the
groups parted by spaces, and in a group three numbers parted by commas
alone: the place along the path from 0 to 1, `width_left`,
`width_right`. The two widths are in points, not in the
file's pixels, and no scale of the page changes them. The numbers have
four decimals at most, the order is kept, and a group that has not
three numbers is passed over. The attribute is left out when there are
no width points.

**Identity-value rule.** When an attribute equals its default
(`none` arrowhead, scale 100, `uniform` profile, `center` alignment,
butt cap, miter join, etc.), the attribute is **omitted** from the
output rather than written, so defaults appear as absence. The weight
and the miter limit are always written: what SVG takes for them where
nothing is said (1 pixel, and 4) is not what we take.

**A miter limit that is not said.** A stroke that says no
`stroke-miterlimit` has the limit 10 when the file is one of this app,
and 4, the SVG default, when it is not. A file is one of this app if
anywhere in it stands the `urn:jas:1` namespace, a `jas:` name or an
attribute that begins with `data-jas-`; so is one with the Inkscape
namespace and a group marked as an Inkscape layer but with neither
`inkscape:version` nor `sodipodi:docname`. The rule holds for every
stroke of the file, not only for the marked element.

## Keyboard shortcuts

Shortcuts for Stroke panel actions are defined in
`workspace/shortcuts.yaml` rather than here.

## Panel-to-selection wiring status

The panel binds directly to the flat `state.stroke_*` surface via
the dual-write pattern above: every commit updates both the panel
mirror and the `state.*` key, and on each subsequent panel open the
mirrors are re-initialised from `state.*`. This means Stroke panel
writes propagate through each app's `apply_stroke_panel_to_selection`
pipeline (same shape as Character's `apply_character_panel_to_selection`).

### The field-scoped apply law

**A Stroke-panel edit names the field the user just committed, and
writes only what that field owns.** Every other stroke attribute is
preserved from the element being edited, per element. An edit to a
field that owns no element attribute writes nothing at all — not even
an undo step.

This is the law because the panel is not a picture of the selection.
Most of its controls display panel state that never syncs from the
selected element, so an apply that rebuilt the whole stroke would
impose values the user never chose and, in most cases, cannot see. The
weight field is the sharp case: it shows the selection's real width,
but the panel's other fields sit at their defaults, so rebuilding on
any edit reset a selected 5pt dashed arrowheaded line to a plain 1pt
line. Picking an arrowhead changed the weight. (JYH, 2026-07-24.)

**The display side has its own rule, and it is the mirror image of the
apply rule: a control that shows a RENDERED geometry of the selection
must show the SELECTION's value, not a panel default.** Weight and
cap / join do this, and the **arrowhead group** — start / end shape,
start / end scale, and arrow alignment — joins them. It has to: the head
size is `4 × weight × scale%` on the canvas, so a Scale field frozen at
its 100 % default while the selected element carries another value shows
a number the head never had. The head then renders at (say) half, and
committing the field's own displayed 100 % — which the field-scoped
apply writes straight onto the element — *jumps* the head to full, a
change the panel never showed. Draw a line whose new-element default
scale was 50 %, move the default back to 100 %, reselect: the old
display read 100 while the head was 50 (JYH, 2026-07-25, ARROWSCALE).
The fix is display-only and does not touch the apply: the panel now
mirrors the selection's arrowhead group, and because the field shows the
element's true scale, committing it is a no-op instead of a silent jump.
Syncing the display is safe precisely because the apply stays
field-scoped — a truthful display of one attribute cannot leak the
others onto the element.

The **miter limit**, the **alignment** and the **dash family** follow the
same rule. The dash family needs it most, because a dash edit writes the
whole pattern (the table below): with a rect dashed `3 1` selected and a
panel that showed its own unticked box, committing a gap of 5 took the
dashes away. So:

- With an element selected that has a stroke, `miter_limit`,
  `align_stroke`, `dashed` and `dash_align_anchors` show that stroke's.
- When the stroke is dashed, the six dash and gap fields show its
  pattern, and a pair it does not have is empty, but for a length that
  is typed and not painted yet (below). A pattern with an odd
  number of lengths is shown as it is painted, going round twice: `5` is
  `5 5`, and `5 3 1` is `5 3 1 5 3 1`. The panel has six fields, so of a
  pattern that goes on beyond them (`5 3 1 2 4` is ten lengths as painted)
  it shows the first six. The element keeps its own pattern until a dash
  edit, which writes those six: another rhythm.
- **A length typed and not painted yet stays shown.** A second pair is
  typed in two halves, and half a pair is not painted; nor is a third
  pair behind a blank second. While the panel's own painted lengths are
  the element's pattern, the panel shows its other lengths too. They are
  not shown for an element with another pattern.
- After a dash edit the fields as shown **are the panel's own**. So
  unticking the box and ticking it again gives the same dashes, and the
  lengths last edited are what ticking gives the next plain element.
- When the stroke is not dashed, the box is unticked and the six fields
  keep the panel's own lengths. Those are what ticking the box gives.
- **With no stroke to show, every field shows the default stroke**, the one
  that the next line takes, by the rules above: with nothing selected, for an
  element without a stroke, and for a text whose every range has none. So a
  default without dashes leaves the panel's own lengths in the six fields, and
  a dash edit made then starts from the default's dashes. Nothing of the last
  selection stays, a blank field neither. Only an app with no default stroke
  shows the panel's own value, in every field. The profile and its flip are no
  part of a stroke, so they are the panel's own always, and this list does not
  speak of them. (Until 2026-12-23 every field
  was to show the panel's own value, and no app did that. The two part after a
  reset, in a new document and in another tab, where the panel showed one
  stroke and the next line had another.) An edit gives an element without a stroke one, built on the first
  stroke in the selection or else on the default stroke; with neither, it
  changes the panel alone. The default stroke is the open document's: a stroke
  that another document has in hand is no default here (until 2026-12-23 the
  web app took it for one). A range that says it has no stroke keeps none.
- **Every commit counts**, one of the value that the panel's global holds
  already too: the element may have another.
- **The anchors are no part of the pattern.** A press of an anchors button
  writes the flag to every stroke selected and leaves each its own dashes:
  strokes dashed `3 1` and `5 2` stay so, and a plain one stays plain and
  keeps the flag for the dashes it may get. A dash edit leaves each stroke
  its own flag, and the panel its own.
- **Strokes that differ show what they share**, one field at a time, and a
  field in which they differ is blank: a 5 pt and a 1 pt line with round
  caps show Round Cap and no weight. (Until 2026-12-29 several elements
  showed the first one's stroke in every field.) The strokes are those of
  every selected element. A group's members count each for itself, so a
  group shows what its members show when they are selected; a group without
  members is none. So do the ranges of a text (`TSPAN.md`): a range without
  letters is none, and a text without letters shows its own stroke. Where
  one has a stroke and another has none, every field is blank.
- **A blank field changes nothing until it is used.** A weight typed into it
  goes to every stroke. A click on a blank box ticks it. The six lengths are
  compared one by one, and while the box is blank they are disabled, as they
  are when it is unticked. A dash edit gives every stroke the whole pattern:
  the lengths shown, the panel's own for a blank first dash or gap, and none
  for a blank further one.
- A dash edit takes the fields that the user did not touch **as the panel
  shows them**, never from what the panel had stored before. This holds
  for the Dashed Line box as well: it writes the opposite of what it
  shows, so the first click on a dashed selection takes the dashes away.

`test_fixtures/stroke_apply/panel_display.json` holds the cases, for the
display and for the edit after it. The reference and all three apps read it.

The link-scale chain button stays panel-state
(it is a UI-only flag, not an element attribute). The read seams are the
per-port live overrides: Rust `build_live_panel_overrides`
(`workspace/dock_panel.rs`), Swift `strokePanelLiveOverrides`
(`Sources/Interpreter/StrokePanelSync.swift`), reference
`sync_stroke_panel_from_selection` (`workspace_interpreter/effects.py`),
each gated by an element→panel test.

The attribute **groups** — a group is the set of attributes one field
owns, and is a single attribute except where that is impossible:

| Panel field | Writes |
| --- | --- |
| `weight` | the stroke width, taken from the weight input's committed value. This is the ONLY field that reads a panel-committed width, which is what makes it impossible for any other edit to disturb the element's weight. |
| `cap` | the line cap |
| `join` | the line join |
| `miter_limit` | the miter limit |
| `align_stroke` | the stroke alignment |
| `dashed`, `dash_1`, `gap_1`, `dash_2`, `gap_2`, `dash_3`, `gap_3` | the whole dash pattern. Necessarily wide: a dash array cannot be written a slot at a time, so an edit of any of them re-derives the pattern from the panel's dash fields (empty when the `dashed` toggle is off). |
| `dash_align_anchors` | the anchor-alignment flag, and **only** the flag |
| `start_arrowhead` | the start arrowhead shape |
| `end_arrowhead` | the end arrowhead shape |
| `start_arrowhead_scale` | the start arrowhead scale, and **only** the start scale |
| `end_arrowhead_scale` | the end arrowhead scale, and **only** the end scale |
| `arrow_align` | the arrowhead alignment |
| `profile`, `profile_flipped` | the element's width points **only**; the stroke itself is untouched. The width points are also re-derived on a `weight` edit, because the profile scales with the weight. |
| `link_arrowhead_scale` | nothing. The chain is a UI-only flag; toggling it must not push an undo step that changes nothing. |

The two arrowhead scales are deliberately **separate** groups. Grouping
them looks tempting because the link-scales chain moves them together,
but the chain does that by *committing the sibling field*, which applies
through that field's own group. Sharing one group bought nothing and cost
an unlinked scale edit stamping the panel's sibling scale over the
element's own.

Because the apply is field-scoped, every write into a stroke key must be
attributed to the key it actually wrote — including writes made by
another field's commit behaviour, like the chain mirror. A write blamed
on the wrong field applies the wrong group.

"Preserved" means **bit-for-bit**, and the colour is the attribute where
that bites. A stroke colour carries its colour *space* (RGB / HSB / CMYK)
and its own alpha, so a colour that makes a round trip through 6-char hex
comes back demoted to RGB, opaque, and quantised to 8 bits. A panel edit
owns no part of the colour, so it must hand the element's colour object
straight back — never re-derive it. The reference bridge did exactly that
round trip on every apply, which made the reference the one
implementation that broke its own preserve-the-rest clause; the corpus
now carries a CMYK vector and an alpha-bearing vector so no
implementation can silently demote a colour again.

**Colour is not part of this.** A colour pick changes the colour and
nothing else, through the same preserve-the-rest rule (`recolor_stroke` /
`recolorStroke`).

**The swap** (Shift+X, the widget arrow, the Color-panel button) is the
action `swap_fill_stroke` in every app, and `workspace/actions.yaml` states
it whole. Each selected element exchanges its OWN two paints (`swap_paint` /
`swapPaint`), so a second press gives a mixed selection back. Until
2026-12-23 (row 786) the two colours came from the new-element defaults and
were stamped over the whole selection, which lost every element's own
colours; the reason given was a Line, which holds no fill, so that its stroke
would be taken away. That case is ruled by itself now: an element with no
inside (`is_closed_shape` / `isClosedShape`) that has one paint is left
alone. What a second press does not give back is the width, caps and dashes
of a closed shape that had a stroke ALONE: the model has no stroke without a
colour, and the None button loses them too. A range
of a text has no arrowheads, so it wears its element's stroke without them.
Resetting
to defaults (`reset_fill_stroke`) is the one action that legitimately
replaces the whole set of stroke attributes, and `workspace/actions.yaml`
enumerates what it resets.

The law is stated executably in the reference interpreter
(`workspace_interpreter/stroke_law.py`, which holds the field → group
table the ports mirror) and pinned across all three live implementations
by `test_fixtures/stroke_apply/panel_edit.json`.

Per-app entry points (see the corresponding files for details —
the names and locations mirror the Character panel wiring):

- **Rust** (`jas_dioxus`): `apply_stroke_panel_to_selection` in
  `src/interpreter/stroke_host.rs`, the one Rust implementation. The web
  app reaches it through `AppState::apply_stroke_panel_to_selection`
  (`src/workspace/app_state.rs`), with widget dispatch via the generic
  `render_*` helpers in `src/interpreter/renderer.rs` keyed on the
  enclosing `panel_kind`. The native engine reaches it the reference's
  way: its effect host is told of every global write
  (`EffectHost::global_written`), and a write to one of
  `STROKE_RENDER_KEYS` applies that field, with the panel read out of the
  store by `StrokePanelState::from_store` (panel scope, then the flat
  global, then the declared default). The engine applies on EVERY such
  write, including one that leaves the stored value unchanged. That is
  Swift's rule and the web app's; the reference store skips a write of an
  equal value, so it does not re-apply a click after an undo.
- **Swift** (`JasSwift`): `applyStrokePanelToSelection` in
  `Sources/Interpreter/Effects.swift`, subscribed through the
  notify-panel-state-changed dispatcher.
- **Reference** (`workspace_interpreter`): `stroke_law.py` states the
  law; `apply_stroke_panel_to_selection` in `effects.py` applies it, with
  `subscribe_stroke_panel` threading the changed key as the edited field.
- **OCaml** (`jas_ocaml`): `subscribe_stroke_panel` in
  `lib/interpreter/effects.ml`. FROZEN at `five-port-parity` — it still
  holds the whole-rebuild law and is not being updated to match.
- **Python Qt app** (`jas`): the stroke-panel subscription in
  `jas/panels/`. FROZEN at `five-port-parity`; it reaches the law only
  through the shared reference helper it calls.

Open follow-ups:

- Inside / outside stroke alignment on closed paths requires a
  geometric offset at render time; canvases currently approximate it
  with center alignment.
- Variable-width profile rendering (`taper_*`, `bulge`, `pinch`) is
  data-model only for some canvases; the full width-varying renderer
  is a separate task.
- The 15 arrowhead shapes exist as marker references; the full
  per-shape SVG marker set needs to land before every shape renders
  on every canvas.

Banked by the STROKEWIDTH council (2026-07-24) — decided, deferred, and
written down here so the decision does not live only in a commit message:

- ~~**Per-element swap-colour sourcing.**~~ Built 2026-12-23 (row 786):
  *The swap*, above.
- **`reset_fill_stroke` still replaces whole attributes.** Reset
  is the one action that legitimately does; `workspace/actions.yaml`
  enumerates exactly what it resets. Left as intended semantics, not an
  oversight — if it ever grows a "reset colours only" mode, that is a new
  action, not a change to this one.
- **Display-vs-apply sync.** The panel shows the selection's real weight /
  cap / join through a per-render PULL (Rust `build_live_panel_overrides`,
  Swift `strokePanelLiveOverrides`) — but a push-style
  `sync_stroke_panel_from_selection` also survives in the reference
  (writing panel state) and in Swift (writing the flat globals, with no
  production caller). Rust deleted its copy, which additionally mutated
  the new-element default — a display path must never do that. Two shapes
  for one job: unifying on the pull is the intended direction and wants
  its own pass.
- ~~**The profile stamp on a multi-selection.**~~ **DONE** — Rust
  (`Controller::set_selection_width_profile` + `stroke_host.rs`) and the
  reference (`Controller.set_selection_width_profile` +
  `workspace_interpreter/effects.py`) now take a per-leaf callback and walk
  through containers via `map_paintable`: a `weight` edit scales every
  leaf's profile by the committed weight, and a `profile` / flip edit scales
  each paintable leaf's width points by that leaf's own stroke width.
  Pinned by `set_stroke_profile_scales_each_line_by_its_own_width` in
  `test_fixtures/actions/stroke_profile_actions.json` and the grouped-lines
  test in `workspace_interpreter/tests/test_stroke_apply.py`.
- **The profile picker on a mixed selection (OPEN).** What the panel's
  profile picker shows when the selected elements' profiles differ is still
  undecided. The note above closed the per-element edit only; this question
  was part of it and is kept here so it is not lost.
- ~~**The Character-panel clobber.**~~ **DONE** — CHARPANEL, 2026-07-25.
  Both applies now take the committed `edited` field and write only its
  attribute group, preserving the rest from the element per element, off a
  shared corpus (`test_fixtures/character_apply/panel_edit.json`) and a
  reference law + bridge (`workspace_interpreter/character_law.py`,
  `effects.apply_character_panel_to_selection`). It carried one lesson
  back for this list: with sixteen attributes over eighteen fields, three
  groups turn out to be fed by more than ONE panel field, and a
  field-scoped apply must read those groups' *sibling* fields from the
  ELEMENT — reading them from panel state destroyed the element's
  attribute (an Underline click erasing a `line-through`). The Stroke
  law's own multi-field family, the dash pattern, is safe from that only
  because every dash / gap slot round-trips through the panel's live
  pull; if that pull is ever narrowed, the same sibling rule applies.
  See `transcripts/CHARACTER.md` §The sibling rule.
- **Next panel in line: PARAGRAPH.** `apply_paragraph_panel_to_selection`
  / `applyParagraphPanelToSelection` still rebuild every paragraph
  attribute from panel state on any write — one match arm away from the
  Character apply in the same files — and both ports mitigate it with
  precisely the pattern CHARPANEL condemned: a view-layer
  `paragraphPanelLiveOverrides` push in Swift's `commitPanelWrite`, a
  `sync_paragraph_panel_from_selection` in Rust. The fix is the same
  field-scoped move plus the sibling rule for its own multi-field groups
  (the seven alignment radios collapsing to one `text_align` /
  `text_align_last` pair; `bullets` / `numbered_list` sharing
  `jas_list_style`). Banked in CHARACTER.md's follow-ups too.
- **Swift's `icon_button` effects: not every write notifies.** A YAML
  button's `effects:` reach the apply only through the effects that fire
  the `notify_panel_state_changed` hook — `set:` (per written key) and
  `set_panel_state:` (per key). The others that touch panel state,
  `select:` chief among them, write straight through `store.setPanel` and
  only bump the render version, so a panel-state write made that way
  lands without applying. No Stroke-panel control uses one today (its
  buttons all commit keyed values), which is why nothing is broken; the
  gap is in the generic widget layer and closing it means every
  panel-state-writing effect naming the field it wrote.
- **Rust `set_app_state_field` has no `stroke_dash_align_anchors` arm.** A
  YAML `set: { stroke_dash_align_anchors: ... }` reaches neither the panel
  field nor any apply in the Rust port, while Swift's `strokeRenderKeys`
  fires it. Same decision surface as the global-`set:` apply question in
  this list; fix the two together.
