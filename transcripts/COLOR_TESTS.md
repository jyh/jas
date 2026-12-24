# Color Panel — Manual Test Suite

Follows the procedure in `MANUAL_TESTING.md`. Spec source:
`workspace/panels/color.yaml`, plus `workspace/dialogs/color_picker.yaml`.
Design doc: `transcripts/COLOR.md`.

Primary platform for manual runs: **Flask (jas_flask)** — most fully wired
panel surface today. Native apps (Rust / Swift / OCaml / Python) covered in
Session M parity sweep with the gaps noted per app.

---

## Known broken

_Last reviewed: 2026-04-19_

- CLR-181 — `invert_active_color` action: handler is a placeholder in the
  native apps. since 2026-04-19. COLOR.md §Pending actions.
- CLR-182 — `complement_active_color` action: handler is a placeholder in the
  native apps. since 2026-04-19. Same source.
- CLR-303 — Per-document `recent_colors` storage not yet persisted in
  Rust / Swift / OCaml / Python. since 2026-04-19. COLOR.md §Panel-to-
  selection wiring status.

---

## Automation coverage

_Last synced: 2026-04-19_

**Flask — `jas_flask/tests/test_renderer.py`** (~8 color-bar widget tests in
`TestColorBar`, plus a full `TestColorPanelSpec` block)
- Color-bar canvas rendering: dimensions, height, cursor placement, id binding.
- Full panel spec: yaml interpretation, mode buttons, swatch rendering.

**Python — `jas/workspace_interpreter/tests/test_state_store.py`** (~44 tests)
- Panel state initialization, mode switching, recent-colors list updates.

**Python — `jas/workspace_interpreter/tests/test_effects.py`** (~36 tests)
- Generic state writes; one color-specific test (`test_set_color`) for
  `fill_color` write.

**Rust — `jas_dioxus/src/panels/color_panel.rs`** (4 unit tests)
- Menu structure: all 5 modes present, Invert + Complement present, dispatch
  handler updates mode, `is_checked` predicate matches active mode. View
  rendering and widget wiring not covered.

**Swift — `JasSwift/Tests/Interpreter/ColorPanelSyncTests.swift`.**
The tier resolution, the channel write path, the commit-vs-live arm, the
HSB/RGB/CMYK/grayscale arms of `colorFromColorPanelScope` and the
mode-switch seed. (This entry read "no dedicated Color panel auto-tests"
until the COLORTIERS wave; the count is deliberately not restated, per the
counting rule at the head of the reader register in COLOR.md.)

**Cross-language — `test_fixtures/algorithms/color_convert.json`.**
rgb→hsb, hsb→rgb, rgb→cmyk and the Color panel's quantise-first channel
derivation, run against both active ports by
`scripts/cross_language_algorithms.py --algo color_convert` and against the
pinned goldens in-port by Rust's `algorithm_color_convert_vectors` and
Swift's `algorithmColorConvertVectors`. Added by COLORTIERS repair 4; before
it, no fixture family in the corpus touched colour at all.

**OCaml — no dedicated Color panel auto-tests.**
Color conversion utilities defined (`lib/interpreter/color_util.ml`/`.mli`)
without isolated test coverage; panel transitively exercised by workspace
layout tests.

The manual suite below covers what auto-tests don't: actual widget
rendering, slider drag / commit, hex field validation, color-bar
click/drag, mode-switch UI changes, fill/stroke widget interaction, recent-
colors behavior, modal dialog flow, theming, cross-panel regressions.

---

## Behaviour-liveness sweep — the `cp_` triage census

_CPTRIAGE, 2026-07-25. This is the durable record of the triage; the
sweep's own note in `scripts/gui_checks.py` only says `cp_` is untriaged._

`scripts/gui_checks.py`'s `dead_sweep` clicks every declared-clickable
widget in a scope on the stock scene and reports LIVE / DEAD / WEDGED by
counting meaningful DOM mutations. A `DEAD` verdict is **not**
self-interpreting: it means "this click changed nothing", which is a BUG
when the control was never wired and CORRECT when the control is an
identity operation in the state the stock scene happens to start in.
Separating the two is a judgement, once per widget. That judgement,
for all 21 declared-clickable `cp_` ids, is below.

**Stock scene, as the sweep finds it** (proved from
`workspace/state.yaml` + `color.yaml`'s panel `state`): `fill_color`
`#ffffff`, `stroke_color` `#000000`, `fill_on_top` `true`, `mode` `hsb`,
`recent_colors` `[]`, stroke 1pt butt/miter/undashed.

**The sweep reported 16 DEAD of 21. That resolves as 13 + 3:** thirteen
correct identity operations and three real defects. (Eighteen of the 21
were clicked at all: `cp_eyedropper` is not present in the stock scene and
the two overlapping swatches are skipped as occluded. Sixteen of those
eighteen came back DEAD, leaving two LIVE.)

### The 3 real defects (all fixed)

| Widget | Defect | Fix |
| --- | --- | --- |
| `cp_none_btn` | `set_fill_none` cleared the fill and NOTHING a user could see moved. The write was fine; the panel-render READER could not say "none" — it published a colour or omitted the key, and an omitted key leaves the workspace default `#ffffff` standing. So the swatch kept painting white and all fifteen `state.fill_color == null` guards read a colour. | Rust: `live_fill_stroke_values` gained a third outcome, a PUBLISHED Null. Swift: `buildLiveStateMap` / `liveFillStrokeValues` — the panel scope was the static defaults alone. |
| `cp_none_swatch` | Same defect, reached through `set_active_color_none`. | Same fix — one reader, both controls. |
| `cp_gradient_btn` | Genuinely dead, not an identity op: `set_fill_type_gradient` declares `effects: []`, so no state exists in which the click does anything, yet it rendered with a pointer cursor and full contrast. | `bind: { disabled: "true" }` in `fill_stroke_widget.yaml`. The click behavior stays declared, so the wiring is in place when the action grows effects. |

Writing the shared corpus case for the first two then turned up three
further Swift divergences on the same fact — the generic action
dispatcher's missing `apply_active_color` hook, its missing `state`
namespace, and the hook applying `fill_on_top`'s attribute instead of the
key the effect wrote. All fixed; see the CPTRIAGE commits.

### CLOSED by COLORTIERS: the render halves agree too

Banked by this census as "the SCOPE halves agree, the RENDER halves do
not". They now agree.

Rust decides none-vs-placeholder from the BIND DECLARATION:
`null_color_means_none` asks the `state.yaml` schema whether the bound
key is a NULLABLE COLOUR, so a null from `state.fill_color` draws the
red-diagonal "no paint" indicator while a null from
`panel.recent_colors.3` draws a hollow placeholder — the value alone
cannot tell those apart. Swift's `renderColorSwatch` sent every
non-colour result to `.clear`, so an explicit None and an empty
recent-colour slot rendered IDENTICALLY, and a CLEARED hex field (the
empty-string encoding Rust also reads as none) rendered as BLACK.

Swift now carries the same `nullColorMeansNone` — reading the same
schema table — plus the empty-string arm, the white face and the red
diagonal.

That claim was made while only the PREDICATE had a test
(`nullMeansNoneOnlyForNullableStateColours` and Rust's
`cptriage_null_means_none_only_for_nullable_state_colours`). The white
face, the diagonal and the empty-string arm had no vector in either port:
`color_panel_content` is Path-B-excluded so no widget_tree golden sees the
widget, and gui_drive had no none-indicator check — reverting the whole
`explicit_none` plumbing left every unit test, every golden and 8/8
gui_drive checks GREEN. The adversarial lens proved exactly that.

The render half is now pinned by vectors of its own, in both ports, over
pure functions lifted out of the views (`swatch_color_bind` /
`swatch_face_color` / `swatch_border` / `swatch_style` / `NONE_DIAG_SVG`;
`swatchColorBind` / `swatchFaceColor` / `swatchBorder` /
`swatchNoneDiagonalPath`):

* Rust `colortiers_*` in `jas_dioxus/src/interpreter/renderer.rs` (10),
  including the style STRING a tile carries and the diagonal's geometry.
* Swift `JasSwift/Tests/Interpreter/ColorSwatchFaceTests.swift` (8),
  ending in `swatchFaceTableMatchesRust`, which states the whole table.
* The user-level fact: `none_indicator_visible` in `scripts/gui_checks.py`
  — paint the fill black, click None, assert the red diagonal, its
  corner-to-corner geometry, the white face, and a >= 10 pixel-mean move.
  Fault mode `none_indicator_flat` owns it (`TEETH ok` verified live).

Each was verified RED by reverting the plumbing, the same way the lens
found the gap.

### Banked, NOT fixed: the hollow ring's width

The two ports draw the same no-paint indicator over the same white face
with the same border now, but the HOLLOW ("stroke") swatch's ring is
**6px in Rust and 3px in Swift**. Pre-existing, cosmetic, and not part of
the none contract: the ring width is how each port renders a hollow
swatch at all, painted or not, so converging it is a swatch-geometry
question rather than a colour one. Rust insets its 6px with
`box-sizing: border-box`; SwiftUI's `.stroke` centres on the path edge,
so the same number is not the same drawing and a change needs an eye on
it. Whoever converges swatch geometry owns this.

### CLOSED by COLORTIERS: the two architectural asymmetries

The census banked two items as design questions rather than defects,
because each port was self-consistent and they disagreed. JYH ruled
2026-07-26: **each port was right about one thing, adopt both.**

1. **Where do default colours live?** Fill/stroke defaults are WORKSPACE
   state, not document state — they belong with brush size and the
   active tool. Set a red, hit File > New, and you are mid-flow and
   expect red. Rust's app-global tier was right; Swift's tier moved off
   `Model` (one per canvas) onto `WorkspaceState`, above the canvases,
   which installs it into every canvas it adopts. Cold launch is
   unchanged: white fill, black stroke. Gated by
   `appDefaultsSurviveFileNew` / `appDefaultsAreOneTierNotACopyPerCanvas`
   / `coldLaunchStillOpensBlackAndWhite`, mirrored by Rust's
   `colortiers_app_default_survives_a_new_document`.
2. **Should the ACTION-dispatch scope be selection-aware?** Yes —
   clicking Solid with a shape selected asks "is THE SELECTION's fill
   none?". Swift's ctx already was; Rust's `build_appstate_ctx` read
   `st.app_default_fill` alone, so clicking Solid on a stroke-only shape
   was a silent no-op there and painted here. Rust now sources both
   colour keys from `action_fill_stroke_values` — the panel reader's
   `live_fill_stroke_values` composed with the workspace defaults — so
   all three outcomes (colour / explicit null / the default standing for
   Mixed) agree across the two scopes and the two ports. Gated
   cross-language by `test_fixtures/actions/fill_stroke_action_scope.json`.

The readers below were each hand-rolling the same fact from
`model.defaultFill` and were routed through the one reader. They are listed,
not counted: the count in this file and the one in COLOR.md disagreed with
each other and with the wave report through four rounds. COLOR.md now
carries the classified list of every three-tier reader, every deliberate
two-tier reader and every remaining single-tier one, along with the grep
that re-derives the candidate set — read that as the register and this as
the case history. The first four landed in the wave and its first repair;
the rest in repair 2 and repair 3, after the lens found that the first
repair had converged the panel's DISPLAY and left its WRITE path behind —
which for one scenario was worse than before it, because the two halves of
one panel then disagreed with each other instead of agreeing on the same
wrong answer:

* the two Swift dialog-seeding sites (`openToolbarColorPicker`,
  `openYamlDialogFromMenu` → `dialogStateScope`), which opened the picker
  on WHITE where Rust opened it on the selection's colour;
* the native `FillStrokeWidget` squares, which skipped the app tier
  entirely and so drew the NO-PAINT indicator on a cold launch while the
  Color panel one reader away showed white;
* the `fill_stroke_widget` double-click → `open_color_picker` path — the
  THIRD dialog site, missed by the first sweep. It overlaid its own
  `selection ?? defaultFill` answer onto the widget's (already correct)
  panel ctx, so a MIXED selection with a non-empty tab default opened the
  picker on the tab colour where Rust opens it on the declared default —
  the one Mixed rule the corpus case pins. Now
  `colorPickerSeedContext`, pinned by four tests in
  `LiveStateMapTests.swift`;
* the Color panel's own SLIDERS (`colorPanelLiveOverrides`), which had NO
  app tier. Unreachable until the tier moved above the canvases, and
  reachable the moment it did: set a red with nothing selected, File >
  New, and Rust's sliders / hex read `#ff0000` while Swift's fell back to
  `color.yaml`'s stored 255/255/255 — beside the same panel's fill swatch
  painting red. A divergence the COLORTIERS wave created. Pinned by six
  tests in `JasSwift/Tests/Interpreter/ColorPanelSyncTests.swift` and
  Rust's
  `colortiers_panel_sliders_read_the_app_tier_after_a_new_document`;
* the Color panel's channel WRITE path, a reader distinct from the sliders
  that display it. Swift seeded the sibling channels from
  `selection ?? model.defaultFill` and computed from the raw panel store
  with `?? 0` fallbacks; Rust passes `ctx.get("panel")` — the panel
  defaults ALREADY overlaid by `build_live_panel_overrides` — into
  `compute_color_from_panel`. Observed in the very scenario the previous
  repair's own test builds: red set with nothing selected, File > New,
  drag Brightness to 50, and Swift committed **808080** (mid grey, the
  drag mixed with `color.yaml`'s stored white) where Rust commits
  **800000**. The mode-switch seed (`ColorPanel.dispatch`) had the same
  gap and mixed with white too. Now `colorPanelWriteScope` +
  `colorFromColorPanelScope` (a mirror of `compute_color_from_panel`),
  applied in one place — `notifyPanelStateChanged`'s Color branch, whose
  `terminal` flag picks commit over live. The store-only
  `ColorPanel.colorFromPanelState` is deleted rather than left standing as
  a second answer. Pinned by four tests in `ColorPanelSyncTests.swift`
  and Rust's
  `colortiers_channel_drag_reads_the_app_tier_after_a_new_document`.

  Repair 3 said of this that the HSB arm goes "through `hsbToRgb` so both
  ports store the same 8-bit RGB". The arm did; the sentence did not
  follow, and was false as shipped. Wiring the write path onto the panel's
  display OVERLAY made that overlay a write, and the overlay derived
  hue / saturation / brightness from the FLOAT colour where Rust derives
  them from the quantised 8-bit triple — so the same drag committed
  `664040` here against `664141` there, and a colour-bar click then
  Brightness→40 committed `665959` against `665a5a`. Converged in repair 4
  (`panelChannels`, the twin of `color_util::panel_channels`) and gated
  where it should have been from the start: `test_fixtures/algorithms/`
  had 25 families and none for colour, so nothing held either port's
  conversions to anything. `color_convert.json` now does, with a
  `panel_channels` family whose whole subject is the ORDER — quantise
  first, convert second — and six of whose sixteen vectors are chosen so a
  float-first reader answers differently.

  The `.hsb`-represented colour is the one case that family cannot reach
  (a fixture vector is a float RGB triple; `toHsba()` on a `.hsb`
  short-circuits and never touches RGB), so the two reachable `.hsb`
  producers are pinned in-port instead:
  `panelChannelsQuantisesBeforeConvertingAnHsbColor` for Complement, which
  is `.hsb` in both ports, and
  `colorBarProducesTheQuantisedRgbBothPortsStore` for the colour bar,
  which Rust always stored as quantised RGB and this port now does too;
* the app-tier WRITE on a channel commit. Rust's `set_active_color`
  updates the app tier first and the tab tier second; Swift's
  `ColorPanel.setActiveColor` wrote only the tab tier, so a colour dragged
  on a slider was lost at the next File > New while the same colour
  clicked on a swatch (which goes through `applyActiveColorWrite`)
  survived. The LIVE arm still writes only the document tier in both
  ports, matching `set_active_color_live`, so a mid-drag tick cannot leak
  forward. Pinned by
  `colorPanelCommitWritesBothTiersAndLiveWritesOnlyTheDocumentTier`;
* the panel menu's **Invert** / **Complement** and their enabled state.
  Rust's `active_color()` reached the app tier only in its no-document
  branch and Swift's reader did not reach it at all, so after File > New
  both items greyed out in BOTH ports while the panel beside them
  displayed the colour. Symmetric and pre-existing, so it was fixed in
  the two ports together rather than banked again:
  `activeDefaultPaintColor` and the `.or_else` in `active_color()`, pinned
  by `colorPanelInvertStaysAvailableAfterFileNew` /
  `colortiers_invert_stays_available_after_a_new_document`, with the
  explicit-none arm held by
  `colorPanelInvertStaysDisabledForAnExplicitNone` /
  `colortiers_invert_is_still_disabled_for_an_explicit_none`.

### ANSWERED (row 399, 2026-12-03): Invert / Complement read the selection

The action corpus answered this on 2026-10-11: `color_actions.json` selects
the muted rectangle and expects ITS fill (or stroke) inverted or
complemented, through the actions' YAML, which reads `state.fill_color` /
`state.stroke_color` (the selection's colour first). The corpus runs every
action by its YAML, so it never saw the menus' native copies, which kept
operating on the default paint. Row 399 moved the Mac menu to the YAML
(`ColorMenuSelectionTests`, red first: with a shape selected the menu
recoloured it from the default paint) and made the YAML push the result to
the recent strip, as its description always said. Row 400 (2026-12-04)
moved the web menu (`color_panel.rs`) to the YAML the same way, its two tests
in that file red first on a chromatic default decoy. The text below is the
banked record as it stood.

#### (as banked 2026-07-26) Invert / Complement do not read the selection

`activeDefaultPaintColor` and Rust's `active_color()` resolve the document
default then the app default and stop — the SELECTION is not consulted. So
with a blue rectangle selected, the panel's sliders and swatch show blue
while Invert operates on the default paint instead. Both ports do this
identically, and repair 2 kept it that way rather than widen a reader while
converging one; whoever answers "what should Invert inverting a selection
mean" owns it. The two readers are deliberately separate functions
(`resolveActivePaintColor` for the three-tier readers,
`activeDefaultPaintColor` for these two menu items) with the difference
stated in both docstrings, so the split is visible rather than accidental.

### CLOSED: the native None buttons cleared only the document tier

No app draws a native None button any more. The Mac toolbar's runs the
template's actions since 2026-11-30, and the web's toolbar and panels draw the
`fill_stroke_widget` template. Asked of the built web app on 2026-12-23: after
the toolbar's None, no press and no edit in the Stroke panel gives the next
rectangle a stroke. The Rust sources still hold the two native views
(`fill_stroke_widget.rs`, `color_panel_view.rs`) and `set_active_to_none`;
nothing draws the views. What the entry said until then:

`set_active_to_none` (Rust: the `fill_stroke_widget` and
`color_panel_view` None buttons) and the Swift toolbar's "/" button clear
the document tier and leave the app tier standing. Every three-tier reader
then falls through to the app tier, so the click produces a HALF none: no
`state.fill_color == null`, no red diagonal on the panel swatch, sliders
still live. Pre-existing and symmetric across the ports. Repair 2 makes
one more reader agree with the rest in that state — Invert / Complement now
read the app tier there too, where they used to read `None` and grey out —
so the state has one answer instead of two, but it is still the WRONG
answer for a button labelled None. The fix belongs with the
native-widget retirement, alongside the "C" / "/" mode buttons below; the
YAML None route (`set_active_color_none` / the `fill_color` null arm)
already clears both tiers and is gated.

### Banked, NOT fixed: the empty-slot border's colour and dash period

`swatchBorderOverlay` converged the STRUCTURE of the three swatch borders
across the ports — selected (2px accent), empty placeholder (1px dashed),
painted or explicit-none (1px solid) — and that structure is what
COLOR.md rules. Two properties of the placeholder are NOT converged and
were not verified by eye:

* the colour: Swift draws BOTH the placeholder and the solid arm in
  SwiftUI `Color.gray`, while Rust distinguishes them —
  `var(--jas-border,#555)` for the placeholder and
  `var(--jas-border,#666)` for the solid one (`SwatchBorder::css`);
* the dash period: Swift declares `dash: [2, 2]`; Rust declares `1px
  dashed` and the period is whatever the browser picks for it.

Swift's empty recent-colour slots therefore changed from a solid gray
border to a dashed one in the COLORTIERS repair — the right direction per
the ruling above (an empty slot keeps the dashed placeholder border, an
explicit none takes the solid one), but a new drawing all the same. No eye
was put on it here: the Swift lane of the GUI harness has no read-back
(GUI_EYES.md §Swift), so no widget id can be resolved to a screen rect and
a recent-swatch slot cannot be located for a pixel measurement, and the
capture path additionally needs an unlocked, awake display. Whoever
converges swatch geometry — the same owner as the hollow ring's width
above — should read these two properties off both apps at once and pick
one pair of numbers. Until then the shared function is border STRUCTURE
parity, not border parity.

### CLOSED 2026-11-30: the toolbar's native mode buttons contradicted the ruling

The Mac toolbar's Color, Gradient and None buttons run the template's actions
since then. What the entry said until then:

`JasSwift/Sources/Canvas/ContentView.swift`'s toolbar "C" (Color) and "/"
(None) buttons are NATIVE AppKit-era code that writes the tab tier by
hand, and they do not follow ruling 2 above:

* "C" restores **white** where the spec and Rust restore `#000000` via
  `set_fill_type_solid`;
* neither button consults the SELECTION, so clicking Solid on a
  stroke-only shape paints nothing in Swift while Rust now paints it
  black.

Scope-not-defect: it is pre-existing, justified in-code, and the ACTION
SEAM the ruling is about (`set_fill_type_solid` through dispatch) agrees
in both ports and is gated by
`test_fixtures/actions/fill_stroke_action_scope.json`. It is recorded here
because it is WHY no user-level check can confirm ruling 2 in Swift: the
widget a user would click to test it does not go through the seam. The
fix is to route these buttons through the YAML actions — the same
native-widget retirement `fill_stroke_widget` is waiting on — not to
patch their hand-rolled tiers.

### Banked, NOT fixed (repair 4): the overlay merges where Rust guards

Swift's `colorPanelWriteScope` merges every override key unconditionally;
Rust's write path is handed `ctx.get("panel")`, whose overlay only
overwrites keys the panel map already declares (`panel_map.contains_key`).
Benign today because `color.yaml` declares all eleven channels plus `hex`,
so the two maps have identical key sets — but the guard is exactly what
keeps them identical, and there is nothing on either side that would notice
a twelfth channel added to one port. **Ruling needed:** mirror the guard in
Swift, or pin the key-set equality with a test that fails when either
port's channel list moves.

Beside it: `"mode"` has two homes across the ports (the layout in Swift,
`AppState::color_panel_mode` in Rust) and `ColorPanel.dispatch` hand-syncs
them into panel state. **Ruling needed:** whether that hand-sync should
become one owner, as the other panel-state facts are.

### Banked, NOT fixed (repair 4): the mode-switch seed is a fourth derivation

`ColorPanel.seedSliders` computes the same channels a fourth time, in
floats, with its own CMYK arm and no rounding — and Rust has no
mode-switch seed at all, because its overlay recomputes every channel on
every render. It cannot be observed today: the overlay overwrites all
eleven channels on render and all but the `edited` one on write, and the
`edited` one is by definition the value the user just typed. **Ruling
needed:** delete the seed and let the overlay carry it (matching Rust), or
route it through `panelChannels` so the fourth copy is at least the same
arithmetic. Repair 4 did neither, on the charter's fix-only-what-is-listed
rule.

### FIXED 2026-12-24 (row 787): new elements take the paint in hand

Repair 4 banked this as a question: a newly drawn element read the document's
defaults alone, so after File > New the Color panel showed the colour held above
the canvases while a new rect was drawn with NO fill, in both ports alike. The
ruling of 2026-07-26 answers it ("set a red, hit File > New, and you expect
red"): the paint in hand governs what is drawn next. The tools still read the
document, and the document in front holds the paint in hand (COLOR.md, "Where
the DEFAULT colours live"). A first launch draws a closed shape with the white
fill its panels show; it drew none before. Two readers were wrong once the
document's fill was no longer empty, and are cured with it: a tick of a colour
slider moved the panel of the engine and not the document, and a line of the
Pencil took the fill in hand. A third was wrong before too: the engine's Color
panel showed its own old colour where None was in hand, once a selected shape's
colour had been typed again.

### FIXED 2026-12-23 (row 786): two swap paths, two tiers, inside Rust

The X key, the arrows and the YAML are one path now, the action
`swap_fill_stroke`: with a selection each element's own two paints, with none
the two defaults in both tiers.

### Banked, NOT fixed (repair 4): the reference rounds halves the other way

Found while choosing the corpus's grid, and it is not a Rust-vs-Swift
matter: the LIVE reference interpreter rounds halves to EVEN (Python's
builtin `round`) where both active ports round halves AWAY FROM ZERO
(`f64::round`, `Double.rounded()`). So for any colour whose derived channel
lands exactly on x.5 the spec's executable meaning and the two apps
disagree by one:

    workspace_interpreter.color_util.rgb_to_hsb(7, 7, 8) -> (240, 12, 3)
    both active ports                                    -> (240, 13, 3)

(`(8/255 - 7/255) / (8/255) * 100` is exactly 12.5.) The same fault line
runs through `hsb_to_rgb` and `rgb_to_cmyk`, and through every other
reference conversion that rounds.

`color_convert.json` does NOT encode this: the derivation script reports
every golden that lands on a half boundary, and the vector that would have
carried it was moved to (7, 7, 9). So the corpus is honest about the
convention it pins rather than picking a side silently — but the
disagreement is still there, one `round()` away from any colour a user
happens to land on. **Ruling needed:** does the reference adopt
half-away-from-zero (it is the spec's executable meaning, so the ports
would be conforming to it rather than the reverse), or is the reference's
convention the correct one and both active ports need a rounding helper? The
answer decides whether `color_convert.json` can ever be run with
`--lang python` as a third comparison, which today it cannot.

### CORRECTION (repair 4): `active_color()` is no longer single-tier

Round 4's brief listed `AppState::active_color()` as reaching the app tier
only when there is no tab, with Invert / Complement greying out after
File > New in both ports. That is stale. `active_color()` carries
`.or_else(app_default_*)`, `ColorPanel.activeDefaultPaintColor` mirrors it
(deleted in row 399, when the Mac menu moved to the actions' YAML),
and both are green under
`colortiers_invert_stays_available_after_a_new_document` and
`colorPanelInvertStaysAvailableAfterFileNew`. Nothing to rule on; recorded
so the item is not banked a second time.

### The 13 proven identity operations (correct DEAD)

Each is a no-op **because of its own declared guard**, in the stock
scene's state. None is a bug.

| Widget(s) | Guard that makes it a no-op |
| --- | --- |
| `cp_recent_0` … `cp_recent_9` (10) | `condition: "panel.recent_colors.N != null"` — `recent_colors` is `[]`, so every slot's click condition is false. Empty slots are also drawn as hollow placeholders, which is the correct rendering. |
| `cp_white_swatch` | `set_active_color` with `#ffffff`; the active fill already IS `#ffffff`. |
| `cp_solid_btn` | `set_fill_type_solid` is guarded by `state.fill_color == null` — false, because the fill is a solid colour already. Its whole job is un-noneing. |
| `cp_reset_btn` | `reset_fill_stroke` writes `#ffffff` / `#000000` / width 1.0 / butt / miter / no dash / `fill_on_top: true` — byte-for-byte the stock state. |

### Verified `SWEEP_PRECONDITION` recipes

Prefer a precondition over a `SWEEP_SKIP`: it turns an untestable skip
into real coverage. These four are checked against the declarations and
are what `cp_` needs to be gated honestly.

| Widget | Precondition | Why it un-no-ops |
| --- | --- | --- |
| `cp_solid_btn` | `["cp_none_btn"]` | None first, so `state.fill_color == null` is TRUE and the restore-to-black arm runs. |
| `cp_reset_btn` | `["cp_black_swatch"]` | Any real colour change first, so reset has something to undo. `cp_none_btn` works too. |
| `cp_recent_0` | `["cp_black_swatch"]` | Committing a colour pushes it onto `recent_colors`, so slot 0 becomes non-null and its click condition passes. |
| `cp_recent_1` | `["cp_black_swatch", "cp_white_swatch"]` | Two DISTINCT commits are needed — `list_push` is `unique: true`, so the same colour twice moves-to-front rather than filling slot 1. |

`cp_recent_2` … `cp_recent_9` follow the same shape (N distinct commits)
and are not worth eight recipes; slots 0 and 1 prove the mechanism and
the `unique: true` semantics.

### Missing probe capability: click a widget at a named corner

`cp_fill_swatch` and `cp_stroke_swatch` cannot be gated by the current
probe, and their sweep verdicts are not trustworthy. The two squares
**overlap by design** — the widget's whole affordance is the offset pair,
`fill` at 9%/9% and `stroke` at 33%/33%, each 55% of `size`, with
`z_index` bound to `state.fill_on_top`. At `size: 48` the fill spans
4.3–30.7 and the stroke 15.8–42.2, so each square's CENTRE lies inside
the other's bounds and the one on top occludes it. A centre-click on
`cp_stroke_swatch` therefore lands on the fill square whenever the fill
is on top, which it is in the stock scene.

They are also mutually blocked: `cp_fill_swatch`'s click is
`set: { fill_on_top: true }`, already true, so making it non-trivial
requires `fill_on_top: false` first — which means clicking
`cp_stroke_swatch`, whose centre is the occluded one. No ordering of
centre-clicks unwedges the pair.

What is needed is a probe verb for **"click widget at named corner"**
(e.g. `top_left` for the fill square, `bottom_right` for the stroke), so
each square is struck where only it is present. That is a `gui_probe.py`
capability, not a Color-panel fix. Until it exists both ids belong in
`SWEEP_SKIP` with occlusion as the stated reason — a documented hole, not
a silent one.

### The remaining 3 of 21

That closes the population exactly: 3 defects + 13 identity + 2 occluded
+ these 3 = 21.

- `cp_swap_btn` and `cp_black_swatch` are genuinely LIVE in the stock
  scene (white↔black swap; white→black commit) and need no triage.
- `cp_eyedropper` is never REACHED. It lives in the `color_picker`
  DIALOG (`workspace/dialogs/color_picker.yaml`), which the stock scene
  does not open, so the sweep's present-filter (`ctx.p.exists`) drops it
  before any click. Its verdict is UNMEASURED, not DEAD; gating it needs a
  precondition that opens the dialog first, which no `SWEEP_PRECONDITION`
  recipe can express today (they are click sequences on present widgets).

**`cp_hex` is not one of the 21.** It is a `text_input`
(`color.yaml:462`) and declares no `event: click`, so
`declared_clickable_ids()` never yields it and the sweep never clicks it.
Its `SWEEP_SKIP` entry ("text field, not a button") is defensive — kept in
case the field ever gains a click handler, harmless while it has none.
Typing is what the field is for (Session E).

### Transfer note — the same widget family, twice more

`fill_stroke_widget.yaml` is instantiated three times, and the `cp_`
verdicts above transfer to the other two almost verbatim, because the
template is the same declaration with a different `id_prefix`:

- the **toolbar** instance (`workspace/layout.yaml`, `params: { size: 56 }`,
  empty prefix) — bare ids `fill_swatch`, `stroke_swatch`, `swap_btn`,
  `reset_btn`, `solid_btn`, `gradient_btn`, `none_btn`;
- the **Swatches panel** instance (`workspace/panels/swatches.yaml:207`,
  `params: { id_prefix: "sp_", size: 50 }`) — ids `sp_fill_swatch`,
  `sp_stroke_swatch`, and so on.

So triaging the bare-prefix and Swatches-panel instances is mostly
transcription, not fresh judgement — the occlusion geometry, the
already-true `fill_on_top` identity, and the disabled gradient button are
properties of the template. `gradient.yaml`'s `grad_fill_stroke_widget`
was the one exception: it was `type: fill_stroke_widget`, a native widget
render, not the template expansion. (Since 2026-10-20 it is the template too,
`id_prefix: "grad_"`, so there is no exception.)

### Promoting `cp_` into the gate is a HANDOFF

`SWEEP_DEFAULT_SCOPES` in `scripts/gui_checks.py` is `("align_", "stk_")`.
Adding `"cp_"` — together with the four `SWEEP_PRECONDITION` entries and
the two occlusion `SWEEP_SKIP` entries above — is the remaining step, and
it belongs to the **`gui_checks.py` owner**, not to this wave. That file
is owned by another wave and was deliberately left untouched here, which
is why this census lives in the Color transcript instead of in the note
beside the sweep. The note there still reads "UNTRIAGED: cp_ (21 …)"; it
should be updated to point here when the promotion lands.

---

## Default setup

Unless a session or test says otherwise:

1. Launch the primary app (`jas_flask` for sessions A–L; per-app for L).
2. Open a default workspace with no document loaded.
3. Open the Color panel via Window → Color (or the default layout's docked
   location).
4. Appearance: **Dark** (`workspace/appearances/`).

Tests that require a non-empty selection use the default setup unless
overridden: Rectangle tool → drag a 200×120 rect → fill default
(`#ff6600`), stroke default (`#000000`).

---

## Tier definitions

- **P0 — existential.** If this fails, the panel is broken. Crash, layout
  collapse, complete non-function. 5-minute smoke confidence.
- **P1 — core.** Control does its primary job (click / drag / enter / select
  / toggle).
- **P2 — edge & polish.** Bounds, keyboard-only paths, focus / tab order,
  appearance variants, mutual-exclusion display, icon states.

---

## Session table of contents

| Session | Topic                               | Est.  | IDs        |
|---------|-------------------------------------|-------|------------|
| A       | Smoke & lifecycle                   | ~5m   | 001–009    |
| B       | Fixed swatches (None/Black/White)   | ~5m   | 010–019    |
| C       | Mode switching                      | ~10m  | 020–049    |
| D       | Sliders per mode                    | ~12m  | 050–099    |
| E       | Hex field                           | ~5m   | 100–119    |
| F       | Color bar                           | ~8m   | 120–139    |
| G       | Fill/Stroke widget                  | ~5m   | 140–159    |
| H       | Recent colors                       | ~8m   | 160–179    |
| I       | Menu — Invert / Complement          | ~5m   | 180–199    |
| J       | Color picker dialog                 | ~12m  | 200–239    |
| K       | None-state gating                   | ~5m   | 240–259    |
| L       | Appearance theming                  | ~5m   | 260–279    |
| M       | Cross-app parity                    | ~15m  | 300–329    |

Full pass: ~100 min. A gates the rest; otherwise sessions stand alone.

---

## Session A — Smoke & lifecycle (~5 min)

If any P0 here fails, stop and flag.

- [x] **CLR-001** [wired] Panel opens via Window menu.
      Do: Select Window → Color.
      Expect: Color panel appears in dock or floating; no console error.
      — last: 2026-05-11 rust pass; 2026-05-12 swift pass; 2026-05-15 ocaml pass (ocaml: Window menu items converted from add_item to add_check_item; sync_panel_checks fires from canvas's dock_refresh so external visibility changes (close, drag-out, layout restore) flip the checkmark); 2026-05-20 python pass

- [x] **CLR-002** [wired] All panel rows render without layout collapse.
      Do: Visually scan the open Color panel.
      Expect: Row 1: None + Black + White + 10 recent slots. Row 2:
              fill/stroke widget + 3–4 mode-specific sliders. Row 3: Hex
              input (6 chars). Row 4: 64px color bar. No overlapping
              controls, no truncated labels.
      — last: 2026-05-11 rust pass; 2026-05-12 swift pass; 2026-05-15 ocaml pass (ocaml: librsvg installed + loaders.cache patched so GdkPixbuf renders SVG icons; render_button honours style.size on icon_button + CSS-overrides padding; render_slider sizes 100×12 with channel-gradient trough + transparent highlight; render_number_input + render_text_input slimmed to 16px min-height; render_fill_stroke_widget sorts children by bind.z_index so fill_on_top swaps render order; hex field width 64; hamburger and chevron swapped in dock title bar); 2026-05-20 python pass (python: extensive layout work — _PanelFillStrokeWidget scaled to YAML dimensions; min-height cascade in _render_container; QScrollArea wrapping panel groups with styled scrollbar; theme-aware input boxes)

- [x] **CLR-003** [wired] Panel collapses and re-expands.
      Do: Click the panel header to collapse; click again to expand.
      Expect: Content hides / reveals; header stays visible; no crash.
      — last: 2026-05-11 rust pass; 2026-05-12 swift pass; 2026-05-15 ocaml pass; 2026-05-20 python pass

- [x] **CLR-004** [wired] Panel closes via context menu / X button.
      Do: Right-click header → Close, or click the close affordance.
      Expect: Panel disappears; Window → Color reopens it.
      — last: 2026-05-11 rust pass; 2026-05-12 swift pass; 2026-05-15 ocaml pass (ocaml: is_panel_visible rewritten to check actual dock placement; previously a panel absent from the layout but also absent from hidden_panels stayed permanently "checked" in the Window menu); 2026-05-20 python pass

- [x] **CLR-005** [wired] Panel floats out of the dock.
      Do: Drag the panel header out of the dock.
      Expect: Panel becomes a floating window at cursor; controls remain
              interactive; returns to dock on drag back.
      — last: 2026-05-11 rust pass; 2026-05-12 swift pass; 2026-05-15 ocaml pass (rust: peek() in build_dock_groups stops mid-drag re-renders; ondragend on app-level container. swift: canvas-level DropDelegate (DockDetachDropDelegate) catches drops outside any dock and detaches into a floating dock.); 2026-05-20 python pass

---

## Session B — Fixed swatches (~5 min)

- [x] **CLR-010** [wired] None swatch sets active attribute to none.
      Setup: Rectangle selected with fill = `#ff6600`.
      Do: Click `cp_none_swatch`.
      Expect: Rectangle fill renders as none (transparent / outline only);
              SVG attribute reads `fill="none"`.
      — last: 2026-05-11 rust pass; 2026-05-12 swift pass; 2026-05-16 ocaml pass (ocaml: render_button (icon_button branch in panel context) now dispatches via dispatch_click_behaviors; set_active_color_none has a direct route in dispatch_click_behaviors that clears default_fill / default_stroke + the selection's fill / stroke per fill_on_top (Panel_menu.dispatch_yaml_action's effects pipeline doesn't reach panel-targets cleanly). rust: live state map exposes selection summaries; render_color_swatch distinguishes explicit-none from missing-bind. swift: set_active_color_none now also writes to the selection via Controller.setSelectionFill(nil) — was only updating defaultFill before); 2026-05-20 python pass

- [x] **CLR-011** [wired] None swatch is a no-op when already none.
      Setup: Fill already none.
      Do: Click `cp_none_swatch`.
      Expect: No change; recent-colors list unchanged.
      — last: 2026-05-11 rust pass; 2026-05-12 swift pass; 2026-05-16 ocaml pass; 2026-05-20 python pass

- [x] **CLR-012** [wired] Black swatch commits #000000.
      Setup: Fill = anything other than black.
      Do: Click `cp_black_swatch`.
      Expect: Fill becomes black; sliders / hex update; black added to recent.
      — last: 2026-05-11 rust pass; 2026-05-12 swift pass; 2026-05-16 ocaml pass (ocaml: render_color_swatch click dispatch via dispatch_click_behaviors; set_active_color action routes through Panel_menu.set_active_color which pushes the color into model.recent_colors; recent-colors bridge listener writes panel.recent_colors AND calls update_recent_color_widgets to repaint the registered slot DrawingAreas in-place. cp_recent_0..9 register themselves into _color_panel_slots.recent_swatches keyed by their id suffix); 2026-05-20 python pass (python: _create_panel_body wraps dispatch_fn to set active_panel before dispatching so list_push for recent_colors writes to the right panel)

- [x] **CLR-013** [wired] White swatch commits #ffffff.
      Setup: Fill = anything other than white.
      Do: Click `cp_white_swatch`.
      Expect: Fill becomes white; sliders / hex update; white added to recent.
      — last: 2026-05-11 rust pass; 2026-05-12 swift pass; 2026-05-16 ocaml pass; 2026-05-20 python pass

- [x] **CLR-014** [wired] Vertical rule renders between fixed and recent.
      Do: Visually inspect.
      Expect: 1px vertical separator between cp_white_swatch and cp_recent_0.
      — last: 2026-05-11 rust pass; 2026-05-12 swift pass; 2026-05-16 ocaml pass; 2026-05-20 python pass

---

## Session C — Mode switching (~10 min)

**P0**

- [x] **CLR-020** [wired] Default mode is HSB on first panel open.
      Setup: Fresh workspace, panel never opened.
      Do: Open the Color panel.
      Expect: Sliders shown are H / S / B (Hue / Saturation / Brightness).
      — last: 2026-05-11 rust pass; 2026-05-12 swift pass; 2026-05-20 python pass

- [x] **CLR-021** [wired] Mode menu shows all 5 modes with checkmark on active.
      Do: Open the panel menu.
      Expect: Items Grayscale, RGB, HSB, CMYK, Web Safe RGB; checkmark on
              the currently active mode (HSB by default).
      — last: 2026-05-11 rust pass; 2026-05-12 swift pass; 2026-05-20 python pass

**P1**

- [x] **CLR-022** [wired] Switching to Grayscale shows K slider only.
      Do: Menu → Grayscale.
      Expect: Slider row collapses to a single K slider 0–100%.
      — last: 2026-05-11 rust pass; 2026-05-12 swift pass; 2026-05-20 python pass (python: _dispatch_yaml_cmd's set_color_panel_mode writes both layout.color_panel_mode and panel.mode so per-mode slider visibility re-evaluates; YamlPanelView only init_panel on first mount)

- [x] **CLR-023** [wired] Switching to RGB shows R / G / B sliders.
      Do: Menu → RGB.
      Expect: Three sliders R / G / B 0–255.
      — last: 2026-05-11 rust pass; 2026-05-12 swift pass; 2026-05-20 python pass

- [x] **CLR-024** [wired] Switching to HSB shows H / S / B sliders.
      Do: Menu → HSB.
      Expect: Three sliders H 0–359, S 0–100, B 0–100.
      — last: 2026-05-11 rust pass; 2026-05-12 swift pass; 2026-05-20 python pass

- [x] **CLR-025** [wired] Switching to CMYK shows C / M / Y / K sliders.
      Do: Menu → CMYK.
      Expect: Four sliders C / M / Y / K 0–100.
      — last: 2026-05-11 rust pass; 2026-05-12 swift pass (rust: pinned number_input flex-shrink:0 + box-sizing:border-box so the slider-row value boxes hold their declared width); 2026-05-20 python pass

- [x] **CLR-026** [wired] Switching to Web Safe RGB shows stepped R / G / B.
      Do: Menu → Web Safe RGB.
      Expect: Three sliders snap to 0 / 51 / 102 / 153 / 204 / 255.
      — last: 2026-05-11 rust pass; 2026-05-12 swift pass (swift: SliderView now reads element.step and snaps via SwiftUI Slider step + applies snap on the way out so onChange / onCommit see the snapped value); 2026-05-20 python pass

- [x] **CLR-027** [wired] Mode switch preserves the underlying color.
      Setup: Fill = `#ff6600` in HSB mode (H=24, S=100, B=100).
      Do: Switch to RGB.
      Expect: Sliders show R=255, G=102, B=0; canvas fill unchanged.
      — last: 2026-05-11 rust pass; 2026-05-12 swift pass (rust: text_input panel writes route through set_active_color, revision bump inside spawn, slider keyed remount. swift: added colorPanelLiveOverrides → build_live_overrides for color_panel_content so sliders/hex reflect selection's actual color instead of stale init values); 2026-05-20 python pass (python: hex commits via _render_text_input panel.X writeback, bridge special-cases hex with snap on web-safe)

**P2**

- [x] **CLR-028** [wired] Mode is panel-local; not persisted across reopens.
      Setup: Active mode = CMYK.
      Do: Close the Color panel; reopen it.
      Expect: Mode resets to default (HSB) or re-derives from active color
              per the §Panel initialization rule. Document state unchanged.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass (rust: color_panel_mode reset to Hsb on every show — both menu_bar toggle_panel_color and toolbar_grid double-click panel-show paths); 2026-05-20 python accepted-as-is

- [x] **CLR-029** [wired] Switching modes does not write the document.
      Setup: Fill = `#ff6600`.
      Do: Cycle through every mode.
      Expect: Document fill attribute remains `#ff6600` throughout.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

---

## Session D — Sliders per mode (~12 min)

**P1**

- [x] **CLR-050** [wired] Drag H slider updates hue continuously.
      Setup: HSB mode, fill = `#ff0000` (H=0, S=100, B=100).
      Do: Drag H slider to 120.
      Expect: Fill animates from red to green; final fill = `#00ff00`;
              recent-colors gets `#00ff00` on pointer-up.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass (rust: slider controlled value tracks external state; text_input keyed remount. swift: setActiveColorLive now also writes to selection — without snapshotting — so canvas + sliders animate live during drag without bloating undo); 2026-05-20 python pass

- [x] **CLR-051** [wired] H slider bounds are 0–359.
      Do: Drag H past either end.
      Expect: Clamps to 0 / 359; no wraparound.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-052** [wired] S slider 0 → 100 desaturates / saturates.
      Setup: HSB mode, H=120, S=100, B=100.
      Do: Drag S to 0.
      Expect: Fill becomes white-ish (B=100, S=0 → white); back to green at
              S=100.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-053** [wired] B slider 0 → 100 darkens / lightens.
      Setup: HSB mode, H=120, S=100, B=100.
      Do: Drag B to 0.
      Expect: Fill becomes black; back to bright green at B=100.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-054** [wired] R slider in RGB mode.
      Setup: RGB mode, fill = `#000000`.
      Do: Drag R to 255.
      Expect: Fill becomes red `#ff0000`.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-055** [wired] G slider in RGB mode.
      Do: Drag G to 255.
      Expect: Channel updates; fill turns green / yellow per other channels.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-056** [wired] B slider in RGB mode.
      Do: Drag B to 255.
      Expect: Channel updates; fill turns blue / cyan / etc.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-057** [wired] CMYK K slider darkens.
      Setup: CMYK mode, C=0, M=0, Y=0, K=0 (white).
      Do: Drag K to 100.
      Expect: Fill becomes black `#000000`.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-058** [wired] CMYK C / M / Y sliders mix subtractive primaries.
      Setup: CMYK mode, K=0.
      Do: Drag C=100.
      Expect: Fill becomes cyan-ish; combine with M=100 → blue, Y=100 →
              green, etc.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-059** [wired] Grayscale K slider produces gray ramp.
      Setup: Grayscale mode, K=0.
      Do: Drag K to 50.
      Expect: Fill becomes mid-gray `#808080` (within 1 unit).
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-060** [wired] Web Safe R/G/B sliders snap to nearest step of 51.
      Setup: Web Safe RGB mode, fill = `#7f7f7f` (mid-gray, not a web step).
      Do: Drag R slightly.
      Expect: R snaps to nearest of 0/51/102/153/204/255; visible as a jump.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass (python: slider snap moved out of valueChanged loop into write-back so drag truly jumps to multiples of 51; hidden sibling slider doesn't snap back via _set_widget_value blockSignals)

**P2**

- [x] **CLR-070** [wired] Slider commit is on pointer-up, not on every drag tick.
      Setup: Fill = arbitrary color.
      Do: Drag a slider continuously without releasing.
      Expect: Recent-colors list does NOT add an entry on every tick; only
              on pointer-up.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass (rust: slider oninput uses set_active_color_live, onchange fires on pointer-up with full set_active_color → recent push; render_color_swatch treats bare hex strings as valid colors); 2026-05-20 python pass

- [x] **CLR-071** [wired] Sliders disabled when active attribute is none.
      Setup: Fill = none.
      Expect: All slider row controls render dimmed / non-interactive.
      — last: 2026-05-11 rust accepted-as-is; 2026-05-13 swift accepted-as-is (sliders stay interactive when active is none; user OK with current behavior); 2026-05-20 python pass

- [x] **CLR-072** [wired] Numeric value box edits commit on Enter / Tab.
      Setup: HSB mode, focus on H value box.
      Do: Type "180" + Enter.
      Expect: H slider jumps to 180; fill turns cyan; recent-colors entry
              added.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass (rust: number_input panel handler routes Color edits through compute_color_from_panel + set_active_color so the typed channel mixes with the rest of panel state. swift: commitWidgetWrite now also calls setActiveColor for h/s/b/r/g/bl/c/m/y/k/hex channels — was only doing it for hex); 2026-05-20 python pass

- [x] **CLR-073** [wired] Out-of-range numeric input is clamped.
      Do: Type "500" into a 0–255 channel.
      Expect: Clamps to 255 (or rejects); no crash.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass (swift: renderNumberInput now clamps committed value to declared min/max — without this, typing 500 into an R-channel field stored 500 verbatim and produced an invalid 7-char hex like #1f4ff3b); 2026-05-20 python accepted-as-is

---

## Session E — Hex field (~5 min)

- [x] **CLR-100** [wired] Hex shows current fill on selection.
      Setup: Fill = `#ff6600`.
      Expect: `cp_hex` shows `ff6600` (no `#` per yaml description).
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass (swift: hex via BufferedTextField that commits on Enter/blur — direct binding fired every keystroke and the re-render snapped the field back, "rejecting" typed input. Live overrides also write back to panel store so dragging one channel doesn't snap siblings to defaults. renderNumberInput now clamps to declared max so 500 in an R-channel becomes 255 instead of breaking the hex.); 2026-05-20 python pass

- [x] **CLR-101** [wired] Typing valid 6-char hex commits on Enter.
      Setup: Selection with fill.
      Do: Click into hex field, type "00ff00", press Enter.
      Expect: Fill becomes `#00ff00`; sliders update; recent-colors gets
              `#00ff00`.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-102** [wired] Tab away from hex field commits.
      Do: Type "0000ff", press Tab.
      Expect: Same behavior as Enter — commit and recent-colors update.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-103** [wired] Non-hex characters rejected.
      Do: Type "ZZZZZZ" into the hex field.
      Expect: Field rejects input or commit fails silently; fill unchanged.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass (python: Color.from_hex accepts 3-char shorthand)

- [x] **CLR-104** [wired] Short hex (< 6 chars) on commit reverts or pads.
      Do: Type "ff", press Enter.
      Expect: Either reverts to previous value or pads with zeros to
              `ff0000`. Either is acceptable; document the actual behavior.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-105** [wired] Web Safe mode snaps hex to nearest web-safe.
      Setup: Web Safe RGB mode, fill = anything.
      Do: Type "abcdef", Enter.
      Expect: Fill snaps to nearest web-safe color (multiples of 51 per
              channel), e.g. `99ccff`.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass (rust: hex commit branch snaps each channel to nearest multiple of 51 when color_panel_mode == WebSafeRgb. swift: hex commit snaps RGB channels in web_safe_rgb mode; BufferedTextField now syncs text from externalValue regardless of focus so the snapped hex displays after commit — Enter doesn't unfocus the field on macOS); 2026-05-20 python pass

- [x] **CLR-106** [wired] Hex disabled when fill is none.
      Setup: Fill = none.
      Expect: Hex input dimmed / non-interactive.
      — last: 2026-05-11 rust accepted-as-is; 2026-05-13 swift accepted-as-is (hex stays interactive when active is none, matching slider behavior); 2026-05-20 python pass

---

## Session F — Color bar (~8 min)

- [x] **CLR-120** [wired] Color bar renders 64px tall.
      Do: Visually inspect.
      Expect: 2D gradient fills the row at 64px height; hue runs left → right
              (red → yellow → green → cyan → blue → magenta → red).
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-121** [wired] Top half ramps S 0 → 100, B 100 → 80.
      Do: Click center-top of bar.
      Expect: Resulting color is mid-light, mid-saturation hue at click x.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-122** [wired] Bottom half ramps B 80 → 0 at full saturation.
      Do: Click center-bottom of bar.
      Expect: Resulting color is dark, fully saturated hue at click x.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-123** [wired] Click commits on pointer-up.
      Do: Click+release a single point on the color bar.
      Expect: Fill updates; recent-colors gets an entry.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-124** [wired] Drag updates fill in real time.
      Do: Press and drag horizontally across the color bar.
      Expect: Fill cycles through hues live; one recent-colors entry on
              pointer-up.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-125** [wired] Click outside bar bounds doesn't crash.
      Do: Press inside, drag outside the bar's vertical range, release.
      Expect: Behavior clamps to bar bounds; no crash; one or zero recent
              entries (define expected).
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-126** [wired] Color bar disabled when fill is none.
      Setup: Fill = none.
      Expect: Bar renders dimmed; click is a no-op (or auto-un-nones — pick
              actual behavior).
      — last: 2026-05-11 rust accepted-as-is; 2026-05-13 swift accepted-as-is (bar stays interactive when fill is none; user OK); 2026-05-20 python accepted-as-is (python: stays interactive — accepted-as-is)

---

## Session G — Fill/Stroke widget (~5 min)

- [x] **CLR-140** [wired] Fill/Stroke widget renders 48px with both swatches.
      Do: Visually inspect.
      Expect: Two overlapping color swatches (fill on top by default), plus
              a swap affordance and a reset (default-colors) affordance.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-141** [wired] Clicking the fill swatch makes fill the active target.
      Setup: Stroke target active.
      Do: Click the fill swatch in the widget.
      Expect: Sliders / hex / color bar now reflect the fill color; future
              edits write to fill.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-142** [wired] Clicking the stroke swatch makes stroke the active target.
      Setup: Fill target active.
      Do: Click the stroke swatch.
      Expect: Sliders / hex / color bar now reflect stroke; edits write to
              stroke.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass (rust: added/reverted bind.hollow — stroke stays hollow, z-index 2 indicates active. swift: FillStrokeWidget now keeps fill at upper-left and stroke at lower-right always, swapping z-order via ZStack render order; stroke center is hollow (clear fill) with contentShape so the transparent center still hit-tests); 2026-05-20 python pass

- [x] **CLR-143** [wired] Swap exchanges fill and stroke.
      Setup: Fill = `#ff0000`, stroke = `#000000`.
      Do: Click swap.
      Expect: Fill = `#000000`, stroke = `#ff0000`.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass (swift: swap reads colors from the SELECTION first (uniform summary) rather than defaults — which had drifted; also propagates the swap to the selection so the canvas updates); 2026-05-20 python pass (python: subscribe_active_color ungated on fill_on_top so reset_fill_stroke applies both sides in one click)

- [x] **CLR-144** [wired] Reset returns to default fill / stroke (`#000000` / `none` or workspace defaults).
      Setup: Fill / stroke set to non-defaults.
      Do: Click reset.
      Expect: Fill returns to default black, stroke to default none (or
              workspace-defined defaults; document).
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass (swift: reset now also propagates to selection); 2026-05-20 python pass (python: picker opens; gradient/hue_bar/radio_group widgets deferred — same status as Session J test deferral)

- [x] **CLR-145** [wired] Single click only — no double-click picker launch.
      Do: Double-click the fill swatch quickly.
      Expect: Two single-click events register (target switch + target
              switch); no modal color picker dialog opens.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

---

## Session H — Recent colors (~8 min)

- [x] **CLR-160** [wired] Recent slots render as 10 squares left-to-right.
      Do: Open a fresh workspace; observe `cp_recent_0` … `cp_recent_9`.
      Expect: 10 16px squares; empty ones render as hollow with solid borders.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-161** [wired] Empty recent slots are non-interactive.
      Setup: Fresh workspace, no recent colors yet.
      Do: Click an empty `cp_recent_N`.
      Expect: No-op; cursor doesn't change to a click affordance.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-162** [wired] First commit lands in `cp_recent_0`.
      Setup: Empty recent list.
      Do: Type `00ff00` + Enter into hex.
      Expect: `cp_recent_0` now shows green; rest still empty.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-163** [wired] Newest entries push older ones rightward.
      Setup: Recent slot 0 = green.
      Do: Type `0000ff` + Enter.
      Expect: Slot 0 = blue, slot 1 = green; rest empty.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-164** [wired] Clicking a recent swatch commits it as the active color.
      Setup: Slot 0 = `#0000ff`.
      Do: Click `cp_recent_0`.
      Expect: Active fill becomes `#0000ff`; sliders / hex update; slot 0
              stays where it is (already at front).
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass (python: _wire_click captures widget_panel_id at wire time and rebuilds eval_ctx with that panel's state at click time)

- [x] **CLR-165** [wired] Duplicate color moves to front, doesn't duplicate.
      Setup: Recent list = [red, blue, green].
      Do: Type `00ff00` + Enter (re-commit green).
      Expect: List becomes [green, red, blue] — only one green entry.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-166** [wired] Recent list caps at 10 entries.
      Setup: Recent list at 10 distinct colors.
      Do: Commit an 11th distinct color.
      Expect: New color enters at slot 0; oldest (slot 9) falls off.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [x] **CLR-167** [wired] None / Black / White swatch commits also enter recent.
      Setup: Empty recent list.
      Do: Click Black.
      Expect: `cp_recent_0` = black.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass (python: YamlPanelView._run_init only fires on first mount so a None click doesn't cascade through stale init colors)

- [x] **CLR-168** [wired] Recent list is per-document.
      Setup: Document A with recent [red, green]; create new document B.
      Expect: In document B the recent slots are empty.
      Switch back to document A: recents return.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python accepted-as-is
      Note: CLR-303 — native apps may not yet persist recents per document;
            document divergence here.

---

## Session I — Menu — Invert / Complement (~5 min)

- [x] **CLR-180** [wired] Menu shows Invert + Complement entries.
      Do: Open the panel menu.
      Expect: After the modes block (separator), Invert and Complement.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass; 2026-05-20 python pass

- [ ] **CLR-181** [known-broken: native handler placeholder] Invert flips
      every channel.
      Setup: Fill = `#ff0000` (255, 0, 0).
      Do: Menu → Invert.
      Expect: Fill becomes `#00ffff` (cyan, channel-wise 255−R/G/B); recent
              gets cyan. (Currently a no-op in the native apps — documented
              as known-broken.)
      — last: 2026-05-11 rust skipped; 2026-05-13 swift skipped (known-broken); 2026-05-20 python pass

- [ ] **CLR-182** [known-broken: native handler placeholder] Complement
      rotates hue 180°.
      Setup: Fill = `#ff0000` (H=0, S=100, B=100).
      Do: Menu → Complement.
      Expect: Fill becomes `#00ffff` (H=180); recent gets cyan.
      — last: 2026-05-11 rust skipped; 2026-05-13 swift skipped (known-broken); 2026-05-20 python pass

- [x] **CLR-183** [wired] Invert / Complement disabled when fill is none.
      Setup: Fill = none.
      Expect: Menu items dimmed.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass (rust + swift: added panel_is_enabled query + dimmed rendering. swift: HamburgerMenuButton sets autoenablesItems=false so the explicit NSMenuItem.isEnabled wins); 2026-05-20 python pass

- [x] **CLR-184** [wired] Complement on grayscale (S=0) is a no-op.
      Setup: Fill = `#808080` (S=0).
      Do: Menu → Complement.
      Expect: No change; complement of zero-sat is itself.
      — last: 2026-05-11 rust pass; 2026-05-13 swift pass (rust: also fixed menu-item bug — switched panel-menu actions from onmousedown to onclick so the click event doesn't bubble to swatches under the menu); 2026-05-20 python pass

---

## Session J — Color picker dialog (~12 min)

**P0**

- [x] **CLR-200** [wired] Dialog opens (when wired) and shows the full layout.
      Do: Wherever the picker is launched (per spec — placeholder action in
          panel, may be triggered via swatch double-click on some platforms).
      Expect: Modal dialog with eyedropper, large 2D gradient, vertical hue
              bar, "Only Web Colors" toggle, 50×50 preview swatch,
              HSB / RGB radio + numeric rows, Hex field, read-only CMYK
              display, OK + Cancel + Color Swatches buttons.
      — last: 2026-05-12 rust pass; 2026-05-13 swift pass (swift: wired FillStrokeWidget onDoubleClick to dispatchYamlAction("open_color_picker"); added renderRadioGroup, renderColorGradient, renderColorHueBar — these YAML element types weren't dispatched by YamlElementView before); 2026-05-20 ocaml pass (ocaml: dispatch_double_click_behaviors + open_yaml_dialog_hook + TWO_BUTTON_PRESS detection; only swap fill_stroke when fill_on_top actually flips so GTK double-click tracking survives; render_radio_group / render_color_gradient / render_color_hue_bar implemented); 2026-05-20 python pass (python: _ColorGradientWidget + _ColorHueBarWidget + _RadioOptionWidget renderers; store.eval_context evaluates dialog get-lambdas; OK applies via Python-side set_active_color fallback when run_effects no-ops)

- [x] **CLR-201** [wired] Cancel closes without committing.
      Setup: Dialog open, fields edited.
      Do: Click Cancel.
      Expect: Dialog closes; target attribute unchanged.
      — last: 2026-05-12 rust pass; 2026-05-14 swift pass (swift: open_dialog effect now passes get/set props to store.initDialog so YAML setters fire on widget commits; buildDialogEvalContextWithGetters merges computed getter values into the dialog ctx; renderNumberInput / renderTextInput / renderSlider all accept bare-string `bind:` form (was object-only) — without that the color picker fields silently dropped commits because the radio_field_row template uses bind: "${bind}"); 2026-05-20 ocaml pass (ocaml: Dialog_global extended with prop_def + setter-eval + state_change_listeners; render_number_input / render_text_input accept bare-string bind form; show_dialog parses YAML state get/set into Dialog_global.current_props; current_build_ctx uses read_state() so getter-derived keys reflect canonical color); 2026-05-20 python pass

**P1**

- [x] **CLR-210** [wired] Click in the 2D gradient updates two channel values.
      Setup: HSB H selected as the colorbar axis (default radio).
      Do: Click in the gradient.
      Expect: S + B move to the click position; preview swatch updates;
              numeric H/S/B fields and Hex update.
      — last: 2026-05-12 rust pass; 2026-05-14 swift pass; 2026-05-20 ocaml pass; 2026-05-20 python pass

- [x] **CLR-211** [wired] Drag in the gradient tracks live.
      Do: Press and drag inside the gradient.
      Expect: Preview swatch follows pointer; circle indicator follows; no
              commit until OK.
      — last: 2026-05-12 rust pass; 2026-05-14 swift pass; 2026-05-20 ocaml pass; 2026-05-20 python pass

- [x] **CLR-212** [wired] Drag the hue bar updates hue.
      Do: Drag the vertical hue bar.
      Expect: Gradient body re-tints to new hue; preview updates; numeric H
              updates.
      — last: 2026-05-12 rust pass; 2026-05-14 swift pass (swift: also wired OK/Cancel close-bridge from click-behavior chain to overlay binding; picker init now augments ctx.state with live selection fill/stroke so the dialog opens on the canvas color); 2026-05-20 ocaml pass; 2026-05-20 python pass

- [x] **CLR-213** [wired] Radio button selects which channel maps to the bar.
      Setup: Default is H.
      Do: Click the R radio.
      Expect: Vertical bar becomes a red ramp 0–255; gradient axes rebind
              to G (x) and B (y); preview unchanged.
      — last: 2026-05-12 rust pass; 2026-05-14 swift pass (vertical bar re-ramps per channel; 2D gradient axis rebinding still H/S/B-only — accepted); 2026-05-20 ocaml pass (ocaml: render_color_hue_bar reads dialog.radio_channel + per-channel ramp+bind spec; 2D gradient axis rebinding still H/S/B-only — accepted); 2026-05-20 python pass (python: hue bar inverted so high values render at top — matches the 2D gradient's brightness-up convention)

- [x] **CLR-214** [wired] Hex field commits on Enter inside the dialog.
      Do: Type `ff00ff` into the dialog Hex field; press Enter.
      Expect: Preview becomes magenta; numeric H/S/B and R/G/B update;
              CMYK readout updates.
      — last: 2026-05-12 rust pass; 2026-05-14 swift pass; 2026-05-20 ocaml pass; 2026-05-20 python pass (python: number_input commit dedups against current dialog state AND tracks user_edited via textEdited so focus loss doesn't re-run the YAML setter with stale value)

- [x] **CLR-215** [wired] Only Web Colors toggle snaps current value.
      Setup: Picker showing color `#abcdef`.
      Do: Toggle "Only Web Colors" on.
      Expect: Color snaps to nearest web-safe value (e.g. `99ccff`); fields
              update accordingly.
      — last: 2026-05-12 rust pass (toggle now snaps each RGB channel to multiples of 51; eval_with_store rewritten to use the proper AST so let-bindings in setters work — the bl setter relies on it); 2026-05-20 ocaml pass (ocaml: render_toggle now accepts bare-string bind form; _write_back_bind dialog branch snaps r/g/bl on toggle-on AND on subsequent color-affecting edits via _dialog_snap_in_flight guard — continuous snapping, divergence from Rust/Swift which only snap on toggle); 2026-05-20 python pass (python: Only-Web-Colors toggle snaps r/g/bl to multiples of 51 on toggle-on)

- [ ] **CLR-216** [wired — yaml now dismisses dialog + activates Eyedropper tool; full in-dialog sample-into-color loop deferred] Eyedropper button activates canvas sampling.
      Do: Click the eyedropper.
      Expect: Cursor changes to crosshair / eyedropper; clicking a point on
              the canvas adopts that pixel's color into the picker.
      — last: 2026-05-12 rust deferred (replaced placeholder `log:` with `set active_tool + dismiss_dialog`; sample loop back into open dialog not yet implemented); 2026-05-20 ocaml deferred (matches Rust — added set_active_tool_hook + behavior-level action: dismiss_dialog dispatch; sample-into-dialog round-trip still unimplemented); 2026-05-20 python deferred (python: deferred matching Rust — eyedropper dismisses dialog + activates tool but sample-into-dialog loop not implemented)

- [x] **CLR-217** [wired — behavior changed: CMYK fields are now editable] CMYK fields are read-only.
      Do: Try to type into a CMYK field.
      Expect: Field rejects edits; values change only when the underlying
              color changes.
      — last: 2026-05-12 rust pass with spec change — added setters to c/m/y/k so typing into CMYK rebuilds color via cmyk(); update spec / propagate to other ports; 2026-05-20 ocaml pass; 2026-05-20 python pass

- [x] **CLR-218** [wired] OK applies to the target (fill or stroke).
      Setup: Picker opened with `target=fill`.
      Do: Pick a color; click OK.
      Expect: Selection's fill becomes the picked color; stroke unchanged;
              dialog closes; recent-colors gets the entry.
      — last: 2026-05-12 rust pass (added `if` effect support to run_effects_with_ctx so the OK branch's set fill_color / stroke_color fires); 2026-05-20 ocaml pass (ocaml: dialog inline branch calls Panel_menu.push_recent_color after Effects.run_effects when current_id == "color_picker" — subscribe_active_color updates default+selection but doesn't push to recent); 2026-05-20 python pass (python: _wire_click adds set_active_color fallback so the model+selection update even when run_effects no-ops; subscribe_active_color ungated on fill_on_top)

**P2**

- [x] **CLR-230** [wired] OK with `target=stroke` writes stroke.
      Setup: Picker opened with `target=stroke`.
      Do: Pick a color; click OK.
      Expect: Selection's stroke becomes the picked color; fill unchanged.
      — last: 2026-05-12 rust pass (reverted earlier `bind.hollow="state.fill_on_top"` — stroke stays hollow ring; z-index alone indicates active); 2026-05-20 ocaml pass; 2026-05-20 python pass

- [x] **CLR-231** [wired] Color Swatches button is disabled (placeholder).
      Do: Inspect the Color Swatches button.
      Expect: Renders dimmed / non-interactive (per yaml placeholder).
      — last: 2026-05-12 rust pass; 2026-05-20 ocaml pass (ocaml: render_button reads style.opacity and applies dim via CSS provider on button's style context + set_sensitive false — lablgtk3 misc_ops doesn't expose set_opacity directly); 2026-05-20 python pass (python: style.opacity applied via QGraphicsOpacityEffect + setEnabled(False))

---

## Session K — None-state gating (~5 min)

- [x] **CLR-240** [wired] Sliders dim when active attribute is none.
      Setup: Fill = none.
      Expect: All slider controls in the current mode render dimmed / non-
              interactive.
      — last: 2026-05-12 rust accepted-as-is (sliders stay interactive when fill is none; user OK with current behavior); 2026-05-20 ocaml accepted-as-is; 2026-05-20 python pass

- [x] **CLR-241** [wired] Hex dims when none.
      Setup: Fill = none.
      Expect: Hex input dimmed.
      — last: 2026-05-12 rust accepted-as-is (hex stays interactive when fill is none; user OK with current behavior); 2026-05-20 ocaml accepted-as-is; 2026-05-20 python pass

- [x] **CLR-242** [wired] Color bar dims when none.
      Setup: Fill = none.
      Expect: Color bar dimmed; click does not commit (or auto-un-nones —
              document the actual behavior).
      — last: 2026-05-12 rust accepted-as-is (color bar stays interactive when fill is none; user OK); 2026-05-20 ocaml accepted-as-is; 2026-05-20 python pass

- [x] **CLR-243** [wired] Fixed swatches stay clickable when none.
      Setup: Fill = none.
      Expect: None / Black / White / recent swatches all clickable.
      — last: 2026-05-12 rust pass; 2026-05-20 ocaml pass; 2026-05-20 python pass

- [x] **CLR-244** [wired] Clicking Black / White / recent un-nones the attribute.
      Setup: Fill = none.
      Do: Click White.
      Expect: Fill becomes `#ffffff`; sliders / hex / bar re-enable.
      — last: 2026-05-20 ocaml pass; 2026-05-20 python pass

---

## Session L — Appearance theming (~5 min)

- [x] **CLR-260** [wired] Dark appearance: readable contrast on all controls.
      Setup: Dark appearance active.
      Expect: Slider tracks visible; swatch borders distinguishable from
              panel bg; hex text legible; menu glyphs visible.
      — last: 2026-05-20 ocaml pass; 2026-05-20 python pass

- [x] **CLR-261** [wired] Medium Gray appearance mirrors Dark.
      Do: Switch appearance → Medium Gray.
      Expect: Panel re-skins with Medium-Gray tokens; everything readable;
              no Dark hardcoded colors leak through.
      — last: 2026-05-20 ocaml pass; 2026-05-20 python pass

- [x] **CLR-262** [wired] Light Gray appearance mirrors Dark.
      Do: Switch to Light Gray.
      Expect: Same as above; black / white swatches readable against the
              new bg.
      — last: 2026-05-20 ocaml pass (ocaml: render_text now defaults to !Dock_panel.theme_text via theme_text_hook ref — direct reference would cycle Yaml_panel_view ↔ Dock_panel); 2026-05-20 python pass (python: _input_css() reads theme tokens per render so value boxes follow appearance switch)

- [x] **CLR-263** [wired] Active mode menu checkmark visible in every appearance.
      Do: In each appearance, open the panel menu.
      Expect: Checkmark on the active mode is visually distinct from the
              other modes.
      — last: 2026-05-20 ocaml pass; 2026-05-20 python pass

---

## Session M — Cross-app parity (~15 min)

~5–8 load-bearing `[wired]` tests for behaviors where cross-language drift
produces user-visible bugs. Batch by app: run a full column at a time.

- **CLR-300** [wired] Hex `00ff00` Enter commits green to the active selection.
      Do: Active selection's fill = anything. Type `00ff00` + Enter.
      Expect: Fill becomes `#00ff00`.
      - [ ] Rust       last: —
      - [ ] Swift      last: —
      - [ ] OCaml      last: —
      - [ ] Python     last: —
      - [x] Flask      last: 2026-04-27  · note: surfaced + fixed: the generic panel-input listener parseFloat'd every keystroke into the hex field, immediately overwriting it via updateBindings — text inputs now skip that path and commit only via the dedicated keydown-Enter handler.

- **CLR-301** [wired] Mode switch from HSB → RGB preserves the underlying color.
      Do: HSB → set fill `#ff6600` → menu RGB.
      Expect: Sliders show R=255, G=102, B=0; canvas fill unchanged.
      - [ ] Rust       last: —
      - [ ] Swift      last: —
      - [ ] OCaml      last: —
      - [ ] Python     last: —
      - [x] Flask      last: 2026-04-27

- **CLR-302** [wired] None swatch sets `fill="none"` on selection.
      Do: Selection with explicit fill → click `cp_none_swatch`.
      Expect: Document SVG attribute reads `fill="none"`.
      - [ ] Rust       last: —
      - [ ] Swift      last: —
      - [ ] OCaml      last: —
      - [ ] Python     last: —
      - [x] Flask      last: 2026-04-27

- **CLR-303** [wired] Recent-colors list grows on commit, dedupes to front.
      Do: Commit `#ff0000`, `#00ff00`, `#ff0000` in that order.
      Expect: Recent list = [red, green]; red moved to front (no
              duplicate).
      - [ ] Rust       last: — (per CLR-303 known-broken: per-doc storage
              not yet wired)
      - [ ] Swift      last: — (same)
      - [ ] OCaml      last: — (same)
      - [ ] Python     last: — (same)
      - [x] Flask      last: 2026-04-27  · note: passes on Flask while natives are still known-broken (per-doc storage not yet wired there).

- **CLR-304** [wired] Color bar click commits a color from the gradient.
      Do: Click the rightmost-top of the color bar.
      Expect: Fill becomes a magenta-ish color (high hue, top-half S/B
              ramp).
      - [ ] Rust       last: —
      - [ ] Swift      last: —
      - [ ] OCaml      last: —
      - [ ] Python     last: —
      - [x] Flask      last: 2026-04-27

- **CLR-305** [wired] Web Safe RGB mode snaps a non-web hex on commit.
      Do: Web Safe RGB mode → type `abcdef` + Enter into hex.
      Expect: Fill snaps to nearest web-safe color (channels in
              0/51/102/153/204/255).
      - [ ] Rust       last: —
      - [ ] Swift      last: —
      - [ ] OCaml      last: —
      - [ ] Python     last: —
      - [x] Flask      last: 2026-04-27  · note: surfaced + fixed: hex-Enter handler always took the typed value verbatim — now snaps when panelState.mode is web_safe_rgb. Also added a Flask-specific QoL: switching mode to web_safe_rgb snaps the current fill/stroke colors so off-grid leftovers don't survive the view change.

- **CLR-306** [wired] Fill/Stroke widget swap exchanges values.
      Setup: Fill = `#ff0000`, stroke = `#000000`.
      Do: Click swap.
      Expect: Fill = `#000000`, stroke = `#ff0000`.
      - [ ] Rust       last: —
      - [ ] Swift      last: —
      - [ ] OCaml      last: —
      - [ ] Python     last: —
      - [x] Flask      last: 2026-04-27

---

## Graveyard

_No retired or won't-fix tests yet._

---

## Enhancements

- **ENH-001** Re-use the YAML `fill_stroke_widget` template in the native
  toolbars. Today the OCaml toolbar (`jas_ocaml/lib/tools/toolbar.ml`
  `fs_area`, ~250 lines) and the Swift toolbar (`JasSwift/Sources/Canvas/
  ContentView.swift` `FillStrokeWidget`, ~300 lines) hand-roll their own
  fill/stroke indicators with custom Cairo / SwiftUI Canvas paint and
  manual hit-testing — separate from the YAML-driven widget the color
  panel uses. Refactor in three steps: (1) expose a
  `render_fill_stroke_widget_standalone` helper that accepts an explicit
  `ctx` instead of reading from the active panel store, (2) thread
  `swap_fill_stroke` / `reset_fill_stroke` / `set_fill_type_*` through
  the dispatch layer so YAML click handlers work outside a panel,
  (3) replace the hand-rolled widgets in OCaml + Swift toolbars with the
  shared template. Bonus: Rust's `FillStrokeWidgetView` is already a
  shared component — slotting it into the Rust toolbar is just a
  `rsx!` insertion. Tradeoff: requires moving `fill_on_top` out of the
  toolbar's local state into the same store the color panel writes,
  which is cleaner long-term but is a meaningful refactor.
  _Raised during CLR-002 OCaml on 2026-05-15._

_Manual testing surfaces ideas here with `ENH-NNN` prefix and italicized
trailer noting the test + date._
