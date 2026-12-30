# Symbols — reusable masters with live instances

> **History.** What jas does is now written in [specification/LIVE.md](specification/LIVE.md) and [specification/PANELS.md](specification/PANELS.md). Where they disagree with this page, they are right.

**Status:** design proposed (2026-06-16) · **Branch:** `symbols` · **Lead app:** jas_dioxus (Rust) · **Propagation:** Rust → Swift → OCaml → Python

Symbols are the Phase-3 capstone of the reference graph (see `REFERENCE_GRAPH.md`
§8). The product requirement (REQUIREMENTS.md:97) is one sentence:

> **Symbols:** Reusable design elements. Dynamic Symbols allow editing a master
> symbol to update all instances or adjusting individual instances independently.

Two faculties: (a) a **master** whose edits propagate to every **instance**, and
(b) per-instance independent **overrides** ("Dynamic Symbols").

## 1. The big idea: Symbols are (almost) already built

A Symbol **instance is a `ReferenceElem`** that targets a master by stable id.
Nearly all of Symbols therefore falls out of the merged reference graph for free:

| Symbol faculty | provided by | status |
|---|---|---|
| instance "is an instance of" a master | `ReferenceElem { target: ElementRef }` | done |
| edit master → **all** instances update | instances hold no copy; they re-resolve the live master each paint (rebuild resolver) | done |
| "which instances use this master?" | dependency index `rdeps` | done |
| delete-a-master warns | `orphaned_references` / reference-aware delete | done |
| per-instance **paint** override | Fork F3 (unset fill/stroke inherits the master's; set overrides) | done |
| per-instance **transform** override | Fork F2 `ReferenceElem.transform` (serialized, currently dead) | **wire (P4)** |
| cycle / dangling safety | eval-time visited-set break → empty | done |

**The only genuinely new thing is a place for masters to live** — a definition
that is *resolvable but not painted in document order*. Today every reference
target is an ordinary element in the layer tree, drawn at its own location. A
master must be shared and **off-canvas**.

## 2. Where masters live (Fork S1 — locked: a `Document.symbols` store)

Add `symbols: Vec<Element>` to `Document`, a store of master elements keyed by
their `common.id`. Each master is a plain `Element` (group/shape/…) carrying a
`common.id` (its key) and a `common.name` (its panel label).

- **Off-canvas by construction.** `symbols` is not in `layers`, so render and
  hit-test never touch it — no "skip this layer" special-casing, and no
  path-shift fragility (the rejected alternative, a hidden defs *layer* inside
  `layers`, would shift every other layer's path index and leak into per-app
  layer-count assumptions — contrary to [[project_element_identity_paths]]).
- **Resolvable.** The render resolver (`register_ref_index`/`RebuildResolver`)
  and the dependency index's targetable walk are extended to **also** index
  `doc.symbols`, so a `ReferenceElem` can target a master. A master id is in the
  same flat id-space as document elements (the uniqueness invariant, §6, still
  holds across `layers` + `symbols`).
- **Deterministic order.** `symbols` is iterated in **sorted-by-id** order at
  every order-dependent site (codecs, index), never hash order — the §6.1
  equivalence rule from the reference graph applies verbatim.

A master is reached only through a reference; an orphaned master (no instances)
is harmless (it simply isn't drawn). Masters are not themselves selectable on
the canvas (they have no canvas presence) — they are managed via the Symbols
panel (P3).

## 3. Resolution & propagation

Unchanged from the reference graph. An instance evaluates by `resolve(target)` →
recurse, with the threaded visited-set breaking cycles to empty and a dangling
target (missing master) → empty `PolygonSet`, never a panic. Because the
resolver is rebuilt per paint from the live document, **editing a master is
immediately reflected in every instance** with zero propagation code (Fork S2 —
locked: *re-resolve-live*, no explicit "update instances" step). A
"redefine symbol" operation (P2) simply replaces the master element in
`doc.symbols`; the next paint re-resolves.

**A live copy is drawn as its original is drawn.** Every reader of an instance
reads, in its place, the original standing in the instance's own frame: the
painters, the box, the marquee, the click, the printed page, Detach. So a copy of
a group shows every member in its own paint, a copy of a text its letters, a copy
of an open line an open line, and a copy of a copy what that one shows. The
original keeps all that is about how it looks, its own transform and opacity too,
as `<use>` does. It is not locked or hidden there: those are about its own place
on the page. An original that draws itself stops at itself. A selected instance
is outlined by its box, as a group is, whatever its original is made of.

Until 2026-12-18 an instance was its original's evaluated rings in one flat paint.
That is right for a plain closed shape only, so Make Symbol on a group made it
vanish. Rings are still what a boolean operation takes from an instance. Pinned by
`test_fixtures/paint/live_copies.json`: each live copy beside the same drawing
written without one.

## 4. Per-instance overrides ("Dynamic Symbols")

An instance adjusts independently of its master via the `ReferenceElem`'s own
fields, composed onto the original as it is drawn (§3):

- **Paint** (done, Fork F3): unset `fill`/`stroke` inherit the master's; setting
  them overrides for that instance only. On a master with members it reaches each
  of them, as a paint given to a group does, and what stands under a scale of its
  own inside the master too.
- **Opacity, blending mode, mask**: the instance's own, over the original's. A
  mode blends what the instance draws once, as a whole (transcripts/OPACITY.md,
  Blending).
- **Transform**: the per-instance affine. Final
  geometry composes **`common.transform ∘ instance.transform ∘ (the original as it
  stands, its own transform included)`** (REFERENCE_GRAPH.md §4). `common.transform` is the element-level
  placement the move tool already mutates (and that Make Instance's offset rides
  on); `instance.transform` is the *parametric* override (mirror/scale a single
  instance while the master stays put). It is in use: `set_instance_transform`
  sets it, and the file keeps it (SVG_FILE.md).
- **Deeper overrides** (per-child property overrides) are out of scope for now;
  paint + transform satisfy the requirement's "adjusting individual instances
  independently."

## 5. Codecs (Fork S3 — locked: `<defs>` for SVG)

`doc.symbols` round-trips through all three codecs, masters emitted only when the
store is non-empty (mirroring `print_preferences`):

- **test_json:** a `symbols` key (sorted-by-id array of element JSON), emitted
  only when non-empty so existing fixtures stay byte-identical.
- **SVG:** masters serialize inside a single `<defs>` block (each with its `id`);
  instances are the native `<use href="#id">` already shipped. This is the
  standard SVG mechanism for non-rendered reusable definitions and composes with
  the existing F-svg-use decision (import any `<use>` as a live reference). On
  import, `<defs>` children with an `id` become `doc.symbols`.
  **A copy with a fill, stroke, or instance transform of its own is a group:** no
  `<use>` can say it in foreign viewers, so it is `<g data-jas-live="reference"
  data-jas-target="…" data-jas-own-fill="…" data-jas-own-stroke="…"
  data-jas-instance-transform="…">` (the paint in canonical JSON, the instance
  transform as a matrix) round the shapes it draws, which hold no ids and are for
  other programs only. So is a copy of a hidden original, which a `<use>` would
  not draw. Older files carrying `data-jas-instance-transform` on a `<use>` still
  open identically.
  **A foreign `<use>` is a live reference only where that draws what the file
  draws:** the document holds the target, and the target says all its own paint
  (this app's masters always do). What such a target does not say beside its paint
  (the width, the ends and the dashes of a stroke, an opacity, the weight of a text,
  a length in the size of the letters or in percent) it takes from where it stands,
  and a live copy takes nothing. So a `<use>` stays live only where all that is the
  same as in the target's own place, whether the use says it, something round the
  use, or something round the target; where it is not, it is opened. Said again in
  other words (`stroke-width="1"`), or of what the target does not have (a width
  where there is no stroke), it stays live. A `<use>` that says how large a `<svg>` is
  (its `width` or its `height`) is opened too: a live copy has the size of its target.
  So is every `<use>` in a `<clipPath>`: a clip is made of the outlines of its shapes
  alone, and a live copy would bring its target's paint into it.
  Pinned by
  `test_fixtures/svg_symbols/live_uses.json`. A target that takes its paint from each use, a
  `<symbol>`, or one in a `<defs>` below the root is opened at import as the
  shapes it draws, each wearing what its use wears; a definition only such uses
  name is not a master (a `<use>` that is left out for its language or extension is
  no such use), and nothing in it is held by the document, so a use of
  that is opened too. So is a use of a group at the top of the page, which
  becomes a layer: no copy resolves a layer's own id. `x` and `y` on a `<use>` are the innermost step of its
  transform, a percentage being one of the drawing it stands in. Copies stay live
  32 deep; deeper ones are opened, as far as 100 deep and 100,000 elements a
  file, and past that nothing is drawn. A `<use>` is opened too where the groups
  round it and the groups in its target, those of further copies in it counted
  with them, are more than 64 together: in 30 groups a copy of a target of 34
  stays live and one of 35 is opened.

  **What an opened `<use>` becomes.** A `<use>` that is opened is a group round
  what it draws, with the id and the transform of the use, its `x` and `y`
  innermost. Where that group holds one thing alone, the two are one element: it
  has the id of the use, the name of the thing and both transforms, that of the
  use first, and wears what either says; where the thing is again a group with
  one child the same goes on inward, and it ends at the first two that cannot be
  joined. They stay two where the thing has a transform in CSS or a
  `transform-origin` of its own; where both say an opacity, a blend mode, a
  clip, a mask or a `display`; where the outer one fades, clips or masks a thing
  that blends; where the outer one has a clip or a mask and the thing a
  transform; where the outer one says `isolation`; and where the thing is a
  child of a group that has a `<title>`, or of a link. A `<use>` that draws
  several things is one group, and a group with one child further in, beside
  other things, stays. A group that is left at the top of the page is a layer.
  An `isolation` on a single shape is dropped. Groups that no `<use>` opened are
  never joined so.

  **A `<use>` and the `<symbol>` it opens are ONE group, not two:** the group of
  the symbol is the one thing that the group of the use holds. That one group
  has the id of the use, the transform of the use with its `x` and `y`, and
  behind them the place and the scale of the symbol, and it wears the symbol's
  edge as its mask and the fade of the use. They stay two only by the rule
  above: where the use has a clip or a mask, or where both say an opacity. So a
  use of a symbol that has a `viewBox` and one shape in it is, at the top of the
  page, a layer with that shape in it, and no group between. (A symbol that
  opens as a plain `<g>` with one shape joins on inward: the shape itself has
  the id of the use.)

  **An inner `<svg>` is the last that joins.** The use and the groups round the
  `<svg>` become one with the group that the `<svg>` opens as: that group has
  the id of the use, their transforms and behind them the place and the scale of
  the `<svg>`, and wears its edge as a mask unless `overflow` leaves the edge
  out. There the joining ends: the group stays round what it holds, also round a
  single shape or a single group, which keeps only the transform it says itself,
  and also where the `<svg>` has no `viewBox` and no place and its group does
  nothing. An inner `<svg>` counts as a thing with a transform, so it does not
  join a use or a group that has a clip or a mask. At the top of the page the
  group is a layer, and the layer has the transform.

  **What an opened `<symbol>` becomes.** An opened `<symbol>` is a group (one
  with that of its `<use>`, see above), which carries the place and the scale (and
  the cut at its edge, if it cuts), when the symbol has a `viewBox`, an `x` or a `y`; when it or its
  `<use>` gives a width or a height and it either cuts (its `overflow` is not
  `visible` or `auto`) or holds something measured in percent; or when something
  in it crosses its edge and is cut. This group stays even round a single shape,
  which then has no transform but the one it says itself. At the top of the page
  it is a layer. Any other symbol is a plain `<g>`. **Its edge** is a mask, as
  that of an inner `<svg>` is (ARCH.md, *The laws of opening a file*). It is
  there, also when nothing crosses it, as soon as the symbol has a `viewBox`, an
  `x` or a `y`, or it or its `<use>` gives a width or a height; a `<symbol>`
  with none of these has it only where a shape crosses the edge, and an `x` or
  `y` on the `<use>` does not count. `overflow` `visible` or `auto` leaves it
  out.

  **An original that is not seen.** By `display`: a foreign `<use>` of an
  original with `display="none"` stays live if it would otherwise, and is itself
  invisible. `display="none"` on something round the original changes nothing:
  the `<use>` stays live if it would otherwise. By `visibility`: an original
  that says it itself, on it or on a shape in it, is opened: `hidden` or
  `collapse` gives the shape as an invisible one, `visible` gives it shown even
  where the use says hidden; `inherit` counts as not said. A use that is hidden
  itself, of an original that says nothing of it, stays live and is invisible. A
  `<use>` that is not hidden, of an original that is hidden by the `visibility`
  of something round it, is opened as the shapes it draws, and they are visible;
  where both are hidden so, it stays live.

  **A group that holds an opened `<use>`.** A group that holds a `<use>` which
  had to be opened is not an original for live copies: a `<use>` of that group,
  or of that `<use>`, is opened as well, even where both places give the same
  look. In a `<defs>` such a group is not kept as a master.
- **binary:** `doc.symbols` is added to the positional document array (after the
  existing fields), emitted as a (possibly empty) element array.

All three are cross-language **fixture-pinned** (a doc with a master + an
instance round-trips byte-identically in all four apps; Python is the binary
oracle as before).

## 6. Identity & the dependency index

Master ids obey the same **unique-within-document invariant** (Fork F-dup-id):
the id space spans `layers` + `symbols`; import normalization (first-pre-order-
wins) treats `symbols` as part of the pre-order walk. The dependency index's
**targetable set** gains the master ids; `rdeps[master]` is the master's instance
list (the Symbols-panel usage count and the safe-delete signal). Operands are
targets as well (REFERENCE_GRAPH.md §2.6), but a master may be a group and, for
now, not a bare compound operand (the compound-as-master case waits on §9).

## 7. Operations (value-in-op id minting, as always)

All ids are minted by the initiator and carried verbatim in the op payload
(never inside a Controller), via `generate_element_id`. P2:

- **Make Symbol** (promote): move the selected element into `doc.symbols` as a
  master (minting/keeping its id), and replace it in place with a
  `ReferenceElem` instance targeting it. The dual of Detach.
- **Place Instance:** insert a `ReferenceElem` targeting an existing master
  (offset like Make Instance). The Symbols panel's drag/click-to-place.
- **Detach** (break link / expand): replace an instance with an independent copy
  of what it draws (id-less, per `clear_ids`), so that nothing on the page looks
  different; the master and other instances are untouched. The copy wears what
  the instance wore: its transforms, its paint, its opacity over the original's,
  its mode, its mask, its name, its lock. Where the original cannot wear it (it
  has a mode, and the instance a mode or a fade, which shuts the original's mode
  off from the page; or the instance has a mask, and the original a mode, a mask
  or a turn of its own), a group round the original does.
- **Redefine:** replace a master's element in `doc.symbols` with the current
  selection; all instances re-resolve next paint.

**Copy and paste.** An instance alone names something another document does not
hold, and draws nothing there. So Copy writes the masters its instances need into
the payload's `<defs>`, each with the masters it draws in turn. A live copy of an
object on the canvas brings that object the same way, and where it lands the
object is a master. An original that is itself among the copied objects is not
written twice. With a master the payload also carries the document's pages: their
ids are how a paste knows the document it came from.

Paste adds the masters the pasted objects draw, and no others, to `doc.symbols`:

- **Pasted into the document it was copied from** (the two share a page), an
  instance follows the master that is there now. Change the master between the
  copy and the paste, and the pasted instance shows the change, as every instance
  does.
- **Pasted into another document,** an instance uses a master there of the same
  id if it is the same, down to all it draws in turn. Otherwise it keeps its own.
  Two files can give two different things one name, and an instance must draw what
  it drew where it was copied.
- **No paste gives two things one id** (ruled 2026-07-28). An id that is free
  where it lands stays, so an object that was cut comes back as itself and its
  instances draw again. One that is taken gets the next number that neither the
  document nor the payload has: `a` becomes `a-2`, and `a-2` becomes `a-3`. The
  instances that came with it follow, so what was copied together stays together.
- A layer of the payload that an instance draws arrives as a group. Plain Paste
  otherwise drops layers and keeps what they hold.

Pinned by `test_fixtures/operations/paste_live_copies.json` and
`test_fixtures/clipboard/copy_payload.json`.

**Move.** A live copy follows its original, whatever moves it. When several
things are moved at once, by a drag, an arrow key, a paste's offset, Align or the
artboard they stand on, each goes exactly as far as it is asked to, a copy and its
original among them: the pair keeps together. A copy whose original moves with it
gives back what the original brings it. With the original going by `d` and the
copy by `c`, each as its own parent sees it, the copy's transform `T` becomes
`c · T · I · d⁻¹ · I⁻¹`, where `I` is the copy's own instance transform; where it
has none, that is `c · T · d⁻¹`, and where the copy is only elsewhere, and both go
alike, that is `T` as it was. A copy that moves alone takes the move on its transform, and an original
that moves alone changes no copy's transform. Pinned by the `originals_and_copies`
cases of `test_fixtures/operations/move_transform_aware.json`.

Reference-aware delete of a master reuses the existing warn-then-orphan flow
(`orphaned_references` already sees masters once they're in the targetable set):
deleting a master warns "N live instance(s) …", and on confirm the instances
dangle (render empty), recoverable via undo.

## 8. The Symbols panel (P3, sketch)

A new `workspace/panels/symbols.yaml` rendered generically: a library grid of
master thumbnails with name + usage count (`rdeps`), and actions New Symbol
(promote selection), Place Instance, Redefine, Duplicate, Delete (warn via
`rdeps`). Masters need user-visible **names** → this resolves the deferred
live-element-naming decision (a master that is a group already has
`common.name`; if a master can be a compound, the compound-name gap (memory)
must be closed first).

## 9. Fork decisions

| # | fork | decision |
|---|---|---|
| S1 | where masters live | `Document.symbols: Vec<Element>` (off-canvas, sorted-by-id), not a hidden defs layer |
| S2 | propagation | re-resolve-live every paint (no explicit update step); Redefine just swaps the master |
| S3 | SVG form | masters → `<defs>`, instances → `<use href>` |
| S4 | instance type | reuse `ReferenceElem` (no new element kind/variant) |
| S5 | override scope | paint (done) + transform (P4); deeper per-child overrides deferred |
| S6 | master creation | promote-from-selection ("Make Symbol"); Detach is its inverse |
| S7 | delete-a-master | reuse reference-aware delete (warn-then-orphan via `rdeps`) |
| S8 | compound master | deferred — waits on operand-targetability + compound-name decisions |

## 10. Phased plan

Each phase ships fixtures green in all four apps before advancing.

- **P1 — foundation (this increment).** `Document.symbols` store + Default;
  resolver + dependency-index targetable walk extended to `doc.symbols`; all
  three codecs round-trip `symbols` (test_json `symbols` key, SVG `<defs>`,
  binary array); render verified to never paint masters. An instance
  (`ReferenceElem`) targeting a master resolves to the master's geometry.
  *Gate:* a shared `symbols_basic` fixture (a master + an instance) round-trips
  byte-identically through all three codecs in all four apps, and a resolve test
  shows the instance evaluates to the master geometry. **No UX.**
- **P2 — operations.** Make Symbol (promote), Place Instance, Detach, Redefine,
  as cross-language operation fixtures; delete-a-master warns (reuse
  `orphaned_references`).
- **P3 — Symbols panel.** `workspace/panels/symbols.yaml` + the library UX
  (thumbnails, usage via `rdeps`, the P2 ops wired to buttons).
- **P4 — instance transform overrides.** Wire the Fork-F2 `instance.transform`
  at the single eval/render seam (composition `common ∘ instance ∘ target`),
  fixture-pinned; enables mirror/scale of an individual instance.

## 11. Cross-language equivalence plan & risks

No new harness type: P1 rides the codec round-trip harnesses + the resolver
tests; P2 rides the operation-fixture harness. Risks: (1) **store iteration
order** — `symbols` must be sorted-by-id at every codec/index site (the §6.1
rule); (2) **codec round-trip** of the new field — guarded by "emit only when
non-empty" so existing fixtures stay byte-identical, plus a new `symbols_basic`
fixture; (3) **render must never paint masters** — automatic with the
off-canvas store (B), but assert it; (4) **P4 transform composition order** must
be pinned by fixture before propagating (eval is transform-free today for every
kind, so this is an additive, divergence-sensitive change).
