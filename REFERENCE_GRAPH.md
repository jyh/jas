# Reference-Based Live Dependency Graph

> **History.** What jas does is now written in [specification/LIVE.md](specification/LIVE.md). Where the two disagree, that page is right.

**Status:** design locked (2026-06-15) · **Branch:** `live-reference-graph` · **Lead app:** jas_dioxus (Rust) · **Propagation:** Flask-spec → Rust → Swift → OCaml → Python

This is the keystone of the liveness architecture (VISION §6.2, §7): elements that
reference *other* elements by stable identity, so the document becomes a live
dependency graph rather than a pure tree — enabling cross-tree references,
mirrored/instanced geometry, connectors-follow-blocks, parametric relationships,
and Symbols.

It builds directly on the completed **stable-identity foundation** (additive
`common.id`, round-tripping in test_json / SVG / binary, duplication-clears-id;
merged to main 2026-06-15). See the memory note *Element identity is paths* and
ARCH.md.

---

## 1. The model

A reference is a **stable-id string**, never an embedded pointer. `Element` does
not grow — it already has `Live(LiveVariant)`. `LiveVariant` gains one additive
arm; `CompoundShape` is untouched.

```
ElementRef(String)            # transparent newtype over common.id; Ord (sorted iteration)

ReferenceElem {
    target:    ElementRef     # the single dependency edge
    transform: Option<affine> # optional affine instance transform (serialized from
                              # Phase 1, always None until Phase 3 — see Fork F2)
    fill:      Option<Fill>   # None = inherit the resolved target's paint (Fork F1)
    stroke:    Option<Stroke>
    common:    CommonProps    # the reference element's own id, name, opacity, transform…
}

LiveVariant =
  | CompoundShape(CompoundShape)   # unchanged
  | Reference(ReferenceElem)       # new; kind() = "reference", kind_schema_version = 1
```

**Trait surface — additive `dependencies()`, never break `children()`:**

```
LiveElement::dependencies(&self) -> Vec<ElementRef>   # default: empty
  CompoundShape  -> []            (its operands are owned via children(); zero blast radius)
  ReferenceElem  -> [self.target] (the only edge source the index reads)
```

`ReferenceElem` exposes no children (an always-empty `children()`), so the trait
signature is unchanged.

---

## 2. Identity, the index, and the resolver

### 2.1 The resolver interface (the stable seam)

The geometry layer depends only on a trait, never on `Model`/`Document`:

```
ElementResolver::resolve(&self, id: &ElementRef) -> Option<element>
```

`evaluate` and `element_to_polygon_set` take the resolver **plus an explicitly
threaded visited-set** (cycle safety; must be a parameter, never instance/thread
state — the subtlest cross-language trap):

```
evaluate(precision, resolver, visiting: &mut Set<ElementRef>) -> PolygonSet
```

This interface is identical for every backing strategy, so swapping the index
implementation (§2.3) touches one type per app and **no caller, no fixture**.

### 2.2 The index maps `id → element`, not `id → path` (Fork F-index-key)

Under copy-on-write, an edit at path P rebuilds only the ancestor spine (O(depth)
new nodes); unedited siblings stay pointer-identical. Therefore:

- the set of elements whose **value** changed per edit is O(depth);
- the set whose **path** changed is O(N) (every following sibling + descendants).

So the index keys on the **element** (`id → Rc<Element>`), which is incrementally
maintainable; `id → path` is not. Maintenance must **refresh the spine ancestors'
entries**, not just the edited node (an ancestor group gets a new value when its
children change, so a reference to it must resolve to the new value). That refresh
is O(depth) and free-rides the spine rebuild the mutation already performs.

`resolve()` returns the element (all `evaluate` needs). "Where in the tree is id
X?" is a separate, rare, human-speed **on-demand O(N) tree search** — never a
second `id → path` index (which would drag the O(N)-per-edit problem back).

### 2.3 Derived cache, paired with the snapshot (Fork F-index-home)

The index is a **pure function of the document** and carries no authoritative
state, so:

- **never serialized** (rebuilt on load; `serde(skip)` / absent from every codec);
- **never compared** (excluded from `Document` equality);
- lives **paired with the snapshot, not inside `Document`**: the undo stack holds
  `(Document, IdIndex)` (a thin `IndexedDocument`/`Model`-level companion), so
  `Document` keeps its derived `Clone`/`PartialEq`/codecs unchanged and remains
  the pure canonical spec.

**Trust mechanism:** `debug_assert!(index == rebuild(doc))` after mutations
(debug/test only; O(N)) — the analogue of the boolean `incremental ==
from-scratch` law (VISION §9). It makes incremental maintenance self-checking and
catches a missed ancestor-refresh immediately.

**Equivalence payoff:** because the index is derived, the five apps **need not use
the same index implementation** — equivalence is pinned on `resolve()` *results*,
not on the cache. Each app picks its own persistent map; one app may even use a
different *strategy* (rebuild vs incremental) and stay equivalent.

### 2.4 Staging: rebuild-first, persistent-incremental as a per-app upgrade (Fork F-staging)

| Phase | index strategy |
|---|---|
| 1–3 (feature build) | **rebuild-on-demand, all apps, presence-gated** — built only when the document contains a live element with `dependencies()`. No persistent-map dependency, no mutation-threading. |
| 4 (scale) | **persistent-incremental** in Rust (`rpds::RedBlackTreeMap` or `im::OrdMap`), Swift (`swift-collections` `TreeDictionary`), OCaml (stdlib `Map`). **Python stays on rebuild as the oracle.** |

Persistent-map complexities (all give O(log n) updates + O(1) snapshot, the
property the undo stack needs):

| app | persistent map | lookup | update | snapshot | ordered? |
|---|---|---|---|---|---|
| Rust | `rpds::RedBlackTreeMap` / `im::OrdMap` | O(log n) | O(log n) | O(1) | sorted |
| OCaml | stdlib `Map` / `lm_map` | O(log n) | O(log n) | O(1) | sorted |
| Swift | `TreeDictionary` (CHAMP) | O(1)~ | O(log n) | O(1) | hash |
| Python | `immutables.Map` / `pyrsistent` / rebuild | O(1)~ | O(log n) | O(1) | hash |

> Swift's plain `Dictionary` is a **trap**: it copies O(N) on the first mutation
> after a snapshot (CoW), defeating persistence during editing. Use a true
> persistent map (`TreeDictionary`). Hash-ordered maps (Swift/Python) require an
> explicit `keys.sorted()` wherever order matters (e.g. Phase-3 recompute order);
> sorted maps (Rust/OCaml) get it free.

**Why this is the right end-state (and safe to defer):** at the 1M-element target,
viewport culling makes paint O(visible) — but the index must cover *all* elements
(a visible reference can target an off-screen one), so a *rebuild* is the one
residual O(N)-per-frame cost culling cannot remove, and during editing
`generation` bumps every frame. The persistent-incremental index turns that into
O(1) per paint. It is deferrable because the presence-gate (no refs → no index),
sparse-ref resolve-on-demand, and small-doc cases keep rebuild cheap until a
document is large *and* reference-dense *and* being edited — exactly the corner
the persistent index is for.

### 2.5 Uniqueness invariant (Fork F-dup-id)

**Element ids are unique within a document — an enforced internal invariant.**
Authoring preserves it (`clear_ids` on duplicate; `assign_id`/`create_reference` mint
fresh; a paste numbers an id that is taken, SYMBOLS.md §7). The only entry point for duplicates is **import of ill-formed input**, so
the SVG/JSON/binary readers enforce uniqueness: during the parse walk, the **first
occurrence in canonical pre-order keeps its id; every later occurrence is cleared
to `None`.** Pre-order is identical across apps, so all five normalize identically.

Consequences: the index never collides → `id→element` stays a plain map (no
multimap, no promote-on-delete) → incremental maintenance is trivial → the
`index == rebuild` invariant holds. A well-formed document round-trips exactly; an
ill-formed dup-id import is normalized (later duplicates come back id-less), pinned
by a dup-id import fixture.

### 2.6 The dependency index (Phase 3)

A derived structure, a **pure function of the document** (`dependency_index(doc)`),
exposing the by-id reference graph:

- `deps`: `id → sorted target ids it references` (from `dependencies()`).
- `rdeps`: reverse of `deps` (`target id → sorted referencing ids`).
- `dangling`: sorted referencing ids whose target is not in the **targetable set**.
- `cycles`: sorted ids on a cycle (DFS over `deps`, sorted neighbours; self-target counts).

**Operands are opaque to the by-id graph (Fork F-operand-opaque).** The walk (and
the resolver's `id→element` index) recurses into **Group/Layer children only, never
a CompoundShape's operands** — a compound's operands are *owned* (`children()`),
`CompoundShape.dependencies() == []`, "zero blast radius". So the targetable set =
ids reachable via layers + group/layer children; an id that exists *only* inside a
compound operand is **not targetable**, and a reference to it is `dangling`. This was
a 3-vs-1 divergence (Rust/Swift/Python already stop at compounds; OCaml recursed into
operands) — resolved by making OCaml stop too, so render targetability and the index
agree in all apps. Pinned by the index's `dangling` field on a reference-to-operand-id.

**An ID-LESS referrer is keyed by its path (row 325).** Authoring always mints a
reference's id (`create_reference`), but import keeps an id-less `<use href="#a"/>`
as a live reference, and the dup-id normalization above can clear a later
duplicate's id. Such a referrer still points at its target, so the walk records
its out-edges under its **path key**: the element's path joined by `/` with a
leading `/` (`/0/8` is layer 0, child 8; inside a master it is
`/symbols/<index in doc.symbols>/…`). A path key is never targetable (nothing can
name the element), sorts before every letter, and takes a form no minted id
takes. So it appears in `deps`, in its target's `rdeps`, in `dangling` when its
target is absent, and in `topo_order`. Every consumer of `rdeps` counts it: the
orphan predicate (a cut or delete of `a` warns about the id-less `<use>`; before
this key it read 0 and orphaned it silently, measured on Windows, STATUS-flask
1109) and a master's usage count. `orphaned_references` returns it by its key,
and a referrer inside a deletion subtree is matched by its path. Pinned by the
id-less reference at `[0,8]` in `dependency_index_input.json` and its four
orphan cases.

Like the `id→element` index (§2.3) it is **never serialized** in the document codecs;
it has its **own canonical JSON serializer** (sorted keys, sorted arrays — mirroring
the test-json / menu-structure serializers) used only for cross-language fixtures.
Rebuild-on-demand in Phase 3 (no Model storage; no consumer caches it yet).

`topo_order` (Phase 4a): a deterministic dependency-first ordering (a reference's
target precedes the reference), Kahn's algorithm with **sorted-id tie-breaking,
emitted level-by-level** (each pass emits the whole current ready set in sorted
order, then applies that level's decrements — so a node freed by an emission waits
for the next level; this is the pinned ordering). **Remnants** (nodes never reaching
in-degree 0) are appended in sorted-id order — note this is a **superset** of
`cycles` (a node that *depends on* a cycle without being on it is also a remnant), so
the earlier "remnants == cycles" claim is wrong. `topo_order` has **no production
consumer today** — it is computed and cross-language-pinned now (the determinism it
encodes is expensive to retrofit) and is the dependency-first ordering a future
incremental-subgraph recompute (§8 of VISION.md) would walk; the P4c recompute cache
does **not** use it (see below). Pinned by the `topo_order` key in
`dependency_index.json` + a chain/diamond fixture `dependency_index_chain`.

**Still deferred:** **write-time cycle rejection** (Fork F4 nicety: no authoring op
can *form* a cycle — `create_reference` only makes brand-new references with no
incoming edges — so eval-time cycle-break + the `cycles` report suffice).

---

## 3. Resolution semantics

- **`evaluate` of a `Reference`:** if `target ∈ visiting` → empty `PolygonSet`
  (cycle break); else insert target, `resolve`, recurse, remove.
- **Dangling** (`resolve` → `None`) → empty `PolygonSet` (matches the existing
  "unsupported → empty set" convention). Never panic.
- **Cycles** → broken at the re-entry edge by the threaded visited-set → empty. A
  depth cap (e.g. 64) is defense-in-depth. (Fork F-cycle: **eval-time break only**;
  write-time cycle rejection is deferred to Phase 3.)
- **Paint inheritance** (Fork F-paint): a `Reference` with `fill == None` /
  `stroke == None` renders with the **resolved target's paint** ("instance of"
  semantics — a mirrored eye looks like the eye); setting fill/stroke repaints the
  instance.
- **`CompoundShape::evaluate`** threads `resolver` + `visiting` unchanged; a
  `Reference` used as an operand composes for free.

---

## 4. Operations (minting & creation)

Identity is **lazy-minted by the initiator and carried verbatim in the op
payload** — never minted inside a Controller (entropy-based minting would desync
the four cross-language operation harnesses). `generate_artboard_id`'s injected-rng
seam generalizes to `generate_element_id`.

- **`assign_id`** (Phase 0): stamp a minted id onto an element that has none.
  Payload `{ path, id }`. Enables identity before any reference exists
  (comments-on-objects, AI tagging, pre-reference identity).
- **`create_reference`** (Phase 1): payload `{ target_path, target_id, ref_id }`.
  Assign-on-create stamps `target_id` onto the target **iff** its id is currently
  `None` (the lazy-mint trigger named in the `clear_ids` doc-comment); the target
  stays in the tree (shared, not moved); a new `ReferenceElem` with `common.id =
  ref_id` and `target = <resolved target id>` is inserted.
- **Make Instance** (Phase 3 — the first user-facing trigger). Object-menu command
  "Make Instance", enabled only when **exactly one** whole element (`SelectionKind::All`)
  is selected. It is *not* a new operation — it is native UI glue that composes two
  existing, already-pinned ops under **one** snapshot: `create_reference` (the UI mints
  `target_id`/`ref_id` via `generate_element_id`, value-in-op, with a collision-retry
  loop over existing ids — never minted in a Controller), then a move of the now-selected
  reference by `(PASTE_OFFSET, PASTE_OFFSET)` = `(24, 24)`.
  - **The offset rides on the new reference's `common.transform`, not the instance
    `transform` field.** Decided after an investigation: `common.transform` is already
    applied to a reference at both render seams (the element-level `apply_transform`
    above the per-kind match) — zero new render wiring — and the move tool mutates the
    same field, so "create offset, then drag to reposition" is split-brain-free. Eval
    answers in an element's OWN coordinates for *all* kinds: whoever reads the
    answer places it. A boolean operand, a group's member and a recording's
    output are placed through their own transforms (2026-12-16); a reference is
    no exception, and shows its target through the target's own transform
    (2026-12-18, as `<use>` and Detach do). The instance `transform` field (Fork F2) stays reserved for the genuine
    parametric role (mirror/scale instance overrides); when wired, the two compose
    `common.transform ∘ instance.transform ∘ (the target, as it is drawn)`.
  - **Moving a reference** required teaching `move_control_points` and `translate_element`
    a `Reference` arm (whole-element move only) that composes the translate onto
    `common.transform` — references have no geometry of their own. Pinned by the
    `move_reference` operation fixture across all 4 apps. `generate_element_id` mirrors
    `generate_artboard_id` exactly (8-char base36, injected-rng seam, UI-layer only,
    never in a Controller); pinned per-app by determinism tests, not a shared fixture
    (minting is non-deterministic).

---

## 5. Codecs — and closing the Live round-trip gap

Live currently survives **no** document codec (test_json reader panics on
`"live"`; SVG demotes to a plain `<g data-jas-live>` with no reader; binary
*panics* on write). Implementing references forces fixing all three, and a
reference's tiny payload is the easiest first exercise of each new arm — the fix
generalizes to make `CompoundShape` round-trip too (a pre-existing bug fixed as a
byproduct).

- **test_json** (Phase 1, first — the canonical cross-language codec the fixtures
  need): writer emits `{type:"live", kind, operation|target, fill, stroke,
  common}` (adds the currently-missing `operation` for compound, `target` for
  reference); reader gains a `"live"` arm dispatching on `kind` (removes the
  panic).
- **SVG** (Phase 2): a `Reference` round-trips as native `<use href="#id">` (it
  *is* `<use>`); compound keeps `<g data-jas-live="compound_shape">` and gains a
  reader branch.
- **binary** (Phase 2): add `TAG_LIVE` + a `kind`-discriminated payload, replacing
  the write panic.

Because `common.id` already round-trips (pinned by `element_ids`), the target's
identity persists for free; only the reference element itself needs new arms.

---

## 6. Cross-language equivalence plan

No new harness type is needed — every piece maps onto the existing
operation-fixture harness (`apply_op` + `test_fixtures/operations/*.json`) or the
codec round-trip harnesses. Each phase ships its fixtures green in all five apps
before propagating.

| design piece | harness | fixture(s) |
|---|---|---|
| `assign_id` stamps an id | operations | `assign_id_basic` |
| `create_reference` mints target id + builds reference | operations | `create_reference_assigns_id` (on `two_rects.svg`) |
| assign-on-create does not re-mint an existing id | operations | `create_reference_existing_id` (on `rect_with_id.svg`) |
| dangling → empty geometry, reference survives serialize | operations | `create_reference_dangling` |
| cycle → empty, no recursion | operations | `create_reference_cycle` |
| duplicate-id import normalization | codec round-trip | `dup_id_import` |
| reference round-trips | test_json / SVG / binary | `live_reference_roundtrip` |
| compound round-trips (bug fix rides along) | test_json / SVG / binary | `live_compound_roundtrip` |
| `incremental == from-scratch` (Phase 4) | operations (property) | `reference_incremental_equals_fresh` |

**Determinism review gates** (the cross-language traps):

1. Order-dependent consumers iterate in **sorted-by-id** order, never native map
   order (BTreeMap/sorted in Rust/OCaml; explicit `sorted()` in Swift/Python).
2. The cycle visited-set is **membership-only** and **parameter-threaded**,
   identical in all five apps.
3. Id minting is **value-in-op**; the replay consuming literal ids enforces it.
4. Duplicate-id normalization is **first-pre-order-wins**, identical across apps.

---

## 7. Fork decisions (locked)

| # | fork | decision | runner-up / why |
|---|---|---|---|
| F1 | reference representation | new `LiveVariant::Reference` arm; `CompoundShape` untouched | reject migrating compound operands to refs *first* (highest blast radius); get it free later since a `Reference` composes as an operand |
| F2 | `transform` field timing | serialized from Phase 1, always `None` until Phase 3 | avoids a later `kind_schema_version` bump + 5-app fixture regen |
| F3 | paint when unset | inherit the resolved target's paint | vs render paintless — "instance of" is the natural default |
| F4 | cycle prevention | eval-time visited-set break (→ empty); write-time guard deferred to Phase 3 | eval-time is load-bearing (handles imported cycles); write-time is an additive nicety |
| F5 | `assign_id` op | exposed in Phase 0 | identity can exist before a reference (comments, AI tags, pre-reference) |
| F-index-key | index key | `id → element` (not `id → path`) | paths shift O(N)/edit; element values don't |
| F-index-home | index home | derived, serde-skipped, paired with snapshot (not in `Document`) | keeps `Document` pure canonical; equivalence on outputs |
| F-staging | index strategy | rebuild-first (Phases 1–3, presence-gated); persistent-incremental per-app in Phase 4; Python = rebuild oracle | start-small + no synchronized retrofit |
| F-dup-id | duplicate ids | unique-id invariant; normalize at import (first-pre-order-wins, later cleared) | keeps the index a plain map; invariant-safe |
| F-svg-use | importing foreign `<use>` | **a live reference where it draws the same, else the shapes it draws** (2026-12-18; SYMBOLS.md §5) | from Phase 2 until then every `<use>` was a reference, and one of a `<symbol>`, or of a target painted by its use, drew nothing or the wrong paint |

---

## 8. Phased plan

Propagation each phase: Flask-spec → Rust → Swift → OCaml → Python, fixtures green
in all five before advancing.

- **Phase 0 — prerequisite.** `generate_artboard_id` → `generate_element_id`
  (keep rng seam). `assign_id` op + `assign_id_basic` fixture. Import dup-id
  normalization + `dup_id_import` fixture. *Gate: `element_ids`, `copy_clears_id`
  stay green.*
- **Phase 1 — FIRST INCREMENT (vertical slice).** `ElementRef`, `ReferenceElem`,
  `LiveVariant::Reference`, `dependencies()`; `ElementResolver` + threaded
  `evaluate`/`element_to_polygon_set`/render/bounds/hit-test; presence-gated
  `RebuildResolver`; `create_reference` + assign-on-create; test_json `"live"`
  reader/writer arm; dangling/cycle → empty. `CompoundShape` touched only to
  thread the resolver params (behavior-identical). Fixtures:
  `create_reference_assigns_id`, `create_reference_existing_id`,
  `create_reference_dangling`.
- **Phase 2 — full codec round-trip.** SVG `<use>` + binary `TAG_LIVE`; reference
  and compound round-trip fixtures. Live survives every codec for the first time.
- **Phase 3 — graph structure + UI.** Promote the `id→element` map into a
  dependency index (`deps`, `rdeps`, `topo_order`, `cycles`, `dangling`); add
  write-time cycle rejection; wire the `transform` field + a "link to selection"
  gesture (VISION §7: mirrored eyes, connectors-follow-blocks); Symbols.
- **Phase 4 — scale (SHIPPED across all 4 native apps; Python = rebuild oracle).**
  Persistent-incremental id→element index (per §2.4) + a reference-geometry
  recompute cache. The cache is keyed on **`(target_id, precision)`** (NOT a topo
  walk) and caches only pure-geometry targets; its invalidation signal is per-app
  (Rust adds the target's `Rc::as_ptr`; Swift/OCaml use the Model generation epoch
  alone — §2.3 permits the strategy to differ since equivalence is pinned on
  resolve() results). Gated by `index == rebuild` and `cached == fresh`
  debug-asserts running across each suite. `topo_order` (Phase 4a) is pinned but
  not yet consumed.
- **Phase 5 — optional.** Migrate `CompoundShape` operands to references (may need
  no struct change, since a `Reference` already composes as an operand).

---

## 9. Risks

1. **Hash/Btree iteration desync** — mitigated by sorted-by-id at every
   order-dependent site (gate §6.1).
2. **In-Controller minting desyncs harnesses** — hard rule: id is a value in the
   op payload (gate §6.3).
3. **Trait signature churn** — `evaluate`/`element_to_polygon_set`/`bounds` gain
   resolver + visiting params in all five apps; mechanical but must be identical.
4. **Missed ancestor-refresh** in the Phase-4 incremental index — caught by the
   `index == rebuild` invariant and the resolve() fixtures (Python oracle).
